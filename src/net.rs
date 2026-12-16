//! Network through NetworkManager. Reading and simple actions with nmcli; a new
//! WiFi network with a password is added over D-Bus, so the password never
//! appears on a command line (visible to every user in /proc).

use gtk::gio;
use gtk::glib::prelude::ToVariant;
use gtk::glib::{self, Variant};
use std::collections::HashMap;

use crate::command;

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub name: String,
    pub kind: String,
    pub state: String,
    pub connection: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Wifi {
    pub ssid: String,
    pub signal: u32,
    pub security: String,
    pub in_use: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Connection {
    pub name: String,
    pub uuid: String,
    pub kind: String,
    pub active: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Net {
    pub devices: Vec<Device>,
    pub wifi_enabled: bool,
    pub networks: Vec<Wifi>,
    pub connections: Vec<Connection>,
}

impl Net {
    pub fn wifi_device(&self) -> Option<&Device> {
        self.devices.iter().find(|d| d.kind == "wifi")
    }

    pub fn saved(&self, ssid: &str) -> Option<&Connection> {
        self.connections
            .iter()
            .find(|c| c.kind == "802-11-wireless" && c.name == ssid)
    }

    pub fn vpns(&self) -> impl Iterator<Item = &Connection> {
        self.connections.iter().filter(|c| c.kind == "vpn" || c.kind == "wireguard")
    }
}

/// One line of `nmcli -t` output: fields split on ':', "\:" and "\\" unescaped.
pub fn split_terse(line: &str) -> Vec<String> {
    let mut fields = vec![String::new()];
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(n) = chars.next() {
                    fields.last_mut().unwrap().push(n);
                }
            }
            ':' => fields.push(String::new()),
            c => fields.last_mut().unwrap().push(c),
        }
    }
    fields
}

fn terse(args: &[&str]) -> Result<Vec<Vec<String>>, String> {
    let mut a = vec!["-t"];
    a.extend_from_slice(args);
    Ok(command::run("nmcli", &a)?.lines().filter(|l| !l.is_empty()).map(split_terse).collect())
}

pub fn query() -> Result<Net, String> {
    let devices = terse(&["-f", "DEVICE,TYPE,STATE,CONNECTION", "device"])?
        .into_iter()
        .filter(|f| f.len() >= 4 && f[1] != "loopback" && f[1] != "bridge" && !f[0].starts_with("veth"))
        .map(|f| Device { name: f[0].clone(), kind: f[1].clone(), state: f[2].clone(), connection: f[3].clone() })
        .collect::<Vec<_>>();
    let wifi_enabled = command::run("nmcli", &["-t", "radio", "wifi"]).is_ok_and(|s| s.trim() == "enabled");
    let mut networks: Vec<Wifi> = Vec::new();
    if devices.iter().any(|d| d.kind == "wifi") && wifi_enabled {
        for f in terse(&["-f", "IN-USE,SSID,SIGNAL,SECURITY", "device", "wifi", "list", "--rescan", "no"])? {
            if f.len() < 4 || f[1].is_empty() {
                continue; // hidden network
            }
            let w = Wifi {
                in_use: f[0] == "*",
                ssid: f[1].clone(),
                signal: f[2].parse().unwrap_or(0),
                security: f[3].clone(),
            };
            // one row per name: the access point in use, else the strongest
            match networks.iter_mut().find(|n| n.ssid == w.ssid) {
                Some(n) if w.in_use || (!n.in_use && w.signal > n.signal) => *n = w,
                Some(_) => {}
                None => networks.push(w),
            }
        }
        networks.sort_by(|a, b| b.in_use.cmp(&a.in_use).then(b.signal.cmp(&a.signal)));
    }
    let connections = terse(&["-f", "NAME,UUID,TYPE,ACTIVE", "connection", "show"])?
        .into_iter()
        .filter(|f| f.len() >= 4)
        .map(|f| Connection { name: f[0].clone(), uuid: f[1].clone(), kind: f[2].clone(), active: f[3] == "yes" })
        .collect();
    Ok(Net { devices, wifi_enabled, networks, connections })
}

pub fn set_wifi(on: bool) -> Result<(), String> {
    command::run("nmcli", &["radio", "wifi", if on { "on" } else { "off" }]).map(|_| ())
}

pub fn rescan() -> Result<(), String> {
    command::run("nmcli", &["device", "wifi", "rescan"]).map(|_| ())
}

pub fn up(uuid: &str) -> Result<(), String> {
    command::run("nmcli", &["-w", "45", "connection", "up", "uuid", uuid]).map(|_| ())
}

pub fn down(uuid: &str) -> Result<(), String> {
    command::run("nmcli", &["connection", "down", "uuid", uuid]).map(|_| ())
}

pub fn forget(uuid: &str) -> Result<(), String> {
    command::run("nmcli", &["connection", "delete", "uuid", uuid]).map(|_| ())
}

pub fn disconnect(device: &str) -> Result<(), String> {
    command::run("nmcli", &["device", "disconnect", device]).map(|_| ())
}

/// Kinds of WiFi security this page can join; others go to nmtui.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Security {
    Open,
    Personal, // WPA/WPA2 (and WPA2/WPA3 transition)
    Wpa3,     // WPA3 only (SAE)
    Unsupported,
}

pub fn security(s: &str) -> Security {
    if s.is_empty() || s == "--" {
        Security::Open
    } else if s.contains("802.1X") || s.contains("WEP") {
        Security::Unsupported
    } else if s.contains("WPA3") && !s.contains("WPA2") && !s.contains("WPA1") {
        Security::Wpa3
    } else {
        Security::Personal
    }
}

/// Joins a WiFi network: a new connection for this user (needs no admin rights),
/// then activates it and waits. A failed new connection is removed again.
pub fn join(ssid: &str, sec: Security, password: &str, hidden: bool) -> Result<(), String> {
    let user = std::env::var("USER").unwrap_or_default();
    let mut connection: HashMap<String, Variant> = HashMap::new();
    connection.insert("id".into(), ssid.to_variant());
    connection.insert("type".into(), "802-11-wireless".to_variant());
    if !user.is_empty() {
        connection.insert("permissions".into(), vec![format!("user:{user}")].to_variant());
    }
    let mut wifi: HashMap<String, Variant> = HashMap::new();
    wifi.insert("ssid".into(), ssid.as_bytes().to_vec().to_variant());
    wifi.insert("mode".into(), "infrastructure".to_variant());
    if hidden {
        wifi.insert("hidden".into(), true.to_variant());
    }
    let mut settings: HashMap<String, HashMap<String, Variant>> = HashMap::new();
    match sec {
        Security::Open => {}
        Security::Personal | Security::Wpa3 => {
            let mut s: HashMap<String, Variant> = HashMap::new();
            let km = if sec == Security::Wpa3 { "sae" } else { "wpa-psk" };
            s.insert("key-mgmt".into(), km.to_variant());
            s.insert("psk".into(), password.to_variant());
            // 0 = NetworkManager stores the password (no keyring agent in PivOS)
            s.insert("psk-flags".into(), 0u32.to_variant());
            settings.insert("802-11-wireless-security".into(), s);
        }
        Security::Unsupported => {
            return Err("this network needs enterprise login (802.1X) or WEP: use Advanced (nmtui)".into())
        }
    }
    settings.insert("connection".into(), connection);
    settings.insert("802-11-wireless".into(), wifi);

    let bus = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE).map_err(|e| e.to_string())?;
    let reply = bus
        .call_sync(
            Some("org.freedesktop.NetworkManager"),
            "/org/freedesktop/NetworkManager/Settings",
            "org.freedesktop.NetworkManager.Settings",
            "AddConnection",
            Some(&(settings,).to_variant()),
            glib::VariantTy::new("(o)").ok(),
            gio::DBusCallFlags::NONE,
            30_000,
            gio::Cancellable::NONE,
        )
        .map_err(|e| dbus_message(&e))?;
    let path = reply.child_value(0).str().unwrap_or_default().to_string();
    match command::run("nmcli", &["-w", "45", "connection", "up", "path", &path]) {
        Ok(_) => Ok(()),
        Err(e) => {
            let _ = command::run("nmcli", &["connection", "delete", "path", &path]);
            if e.contains("Secrets were required") || e.contains("secrets") {
                Err("wrong password?".into())
            } else {
                Err(e)
            }
        }
    }
}

fn dbus_message(e: &glib::Error) -> String {
    let m = e.to_string();
    // "GDBus.Error:org.freedesktop.NetworkManager.PermissionDenied: Insufficient privileges"
    m.rsplit_once(": ").map(|(_, msg)| msg.to_string()).unwrap_or(m)
}

/// Joins an open network or one NetworkManager already knows.
pub fn join_open(ssid: &str) -> Result<(), String> {
    command::run("nmcli", &["-w", "45", "device", "wifi", "connect", ssid]).map(|_| ())
}

/// Imports a WireGuard (.conf) or OpenVPN (.ovpn) configuration file.
pub fn import_vpn(path: &str) -> Result<String, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let kind = if text.contains("[Interface]") && text.contains("PrivateKey") {
        "wireguard"
    } else if text.contains("remote ") || path.ends_with(".ovpn") {
        if !std::path::Path::new("/usr/lib/NetworkManager/VPN/nm-openvpn-service.name").exists() {
            return Err("OpenVPN support is missing: install networkmanager-vpn-plugin-openvpn".into());
        }
        "openvpn"
    } else {
        return Err("not a WireGuard (.conf) or OpenVPN (.ovpn) configuration".into());
    };
    command::run("nmcli", &["connection", "import", "type", kind, "file", path])
        .map(|out| out.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terse_escapes() {
        assert_eq!(split_terse(r"*:My\:Net:80:WPA2"), vec!["*", "My:Net", "80", "WPA2"]);
        assert_eq!(split_terse(r"a\\b::c"), vec![r"a\b", "", "c"]);
    }

    #[test]
    fn security_kinds() {
        assert_eq!(security(""), Security::Open);
        assert_eq!(security("WPA1 WPA2"), Security::Personal);
        assert_eq!(security("WPA2 WPA3"), Security::Personal);
        assert_eq!(security("WPA3"), Security::Wpa3);
        assert_eq!(security("WPA2 802.1X"), Security::Unsupported);
    }

    #[test]
    fn settings_variant_type() {
        let mut inner: HashMap<String, Variant> = HashMap::new();
        inner.insert("ssid".into(), b"x".to_vec().to_variant());
        let mut outer: HashMap<String, HashMap<String, Variant>> = HashMap::new();
        outer.insert("802-11-wireless".into(), inner);
        assert_eq!((outer,).to_variant().type_().as_str(), "(a{sa{sv}})");
    }
}
