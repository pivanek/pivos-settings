//! Network page: connection status, WiFi (on/off, networks, join with a
//! password, hidden networks, forget), VPN (WireGuard / OpenVPN import, on/off)
//! and nmtui for everything else. Follows NetworkManager through `nmcli monitor`.

use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::Page;
use crate::net::{self, Net, Security};
use crate::ui;

pub const PAGE: Page = Page {
    id: "network",
    title: "Network",
    section: super::Section::Network,
    icon: "network-wireless-symbolic",
    keywords: &[
        "WiFi", "Wireless", "WLAN", "Ethernet", "Wired", "Internet", "Password", "Hidden network",
        "VPN", "WireGuard", "OpenVPN", "IP address", "NetworkManager", "nmtui",
        "Síť", "Bezdrátová", "Kabel", "Heslo", "Skrytá síť", "Připojit",
    ],
    available: super::always,
    build,
};

/// The widgets and the state that functions other than `build` use, shared through `Rc`.
struct Ui {
    /// For the dialogs over it.
    win: gtk::ApplicationWindow,
    /// The state shown last: when nothing changed, nothing is built again.
    last: RefCell<Option<Net>>,
    /// True while the page sets the WiFi switch itself: its handler then does nothing.
    updating: Cell<bool>,
    /// Wired, WiFi and VPN devices with their state (`show`).
    devices: gtk::Box,
    /// The WiFi group, hidden when there is no WiFi device.
    wifi_group: gtk::Box,
    wifi_switch: gtk::Switch,
    /// The WiFi networks in range (`network_row`).
    networks: gtk::Box,
    /// Search again: asks NetworkManager to scan.
    rescan: gtk::Button,
    /// Opens the dialog for a network that does not show its name (`join_dialog`).
    hidden: gtk::Button,
    /// The VPN connections, each with a switch.
    vpns: gtk::Box,
    /// Imports a WireGuard or OpenVPN file (`import_vpn`).
    import: gtk::Button,
    /// Opens nmtui in a terminal for everything else.
    advanced: gtk::Button,
    status: ui::Status,
}

/// Builds the page: connections, WiFi, VPN, the nmtui button.
fn build(win: &gtk::ApplicationWindow) -> gtk::Widget {
    let (scroll, page, _) = ui::page("Network", "Wired, WiFi and VPN connections.");
    let ui = Rc::new(Ui {
        win: win.clone(),
        last: RefCell::new(None),
        updating: Cell::new(false),
        devices: gtk::Box::new(gtk::Orientation::Vertical, 6),
        wifi_group: gtk::Box::new(gtk::Orientation::Vertical, 0),
        wifi_switch: gtk::Switch::new(),
        networks: gtk::Box::new(gtk::Orientation::Vertical, 4),
        rescan: gtk::Button::with_label("Search again"),
        hidden: gtk::Button::with_label("Hidden network…"),
        vpns: gtk::Box::new(gtk::Orientation::Vertical, 6),
        import: gtk::Button::builder().label("Import WireGuard or OpenVPN file…").halign(gtk::Align::Start).build(),
        advanced: gtk::Button::builder()
            .label("Advanced settings (nmtui)…")
            .halign(gtk::Align::Start)
            .tooltip_text("IP addresses, DNS, enterprise WiFi, other VPN types")
            .build(),
        status: ui::Status::new(),
    });
    page.append(ui.status.widget());

    let (g, inner) = ui::group("Connections");
    inner.append(&ui.devices);
    page.append(&g);

    let (g, inner) = ui::group("WiFi");
    inner.append(&ui::row("WiFi", &ui.wifi_switch));
    inner.append(&ui.networks);
    let wifi_buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    wifi_buttons.append(&ui.rescan);
    wifi_buttons.append(&ui.hidden);
    inner.append(&wifi_buttons);
    ui.wifi_group.append(&g);
    page.append(&ui.wifi_group);

    let (g, inner) = ui::group("VPN");
    inner.append(&ui.vpns);
    inner.append(&ui.import);
    page.append(&g);
    page.append(&ui.advanced);

    connect(&ui, &page);
    scroll.upcast()
}

/// What the page does: reads the state when shown and after every change NetworkManager
/// reports while it is shown; the WiFi switch and the buttons.
fn connect(ui: &Rc<Ui>, page: &gtk::Box) {
    let u = ui.clone();
    ui::watch(page, "nmcli", &["monitor"], move || refresh(&u));
    let u = ui.clone();
    ui.wifi_switch.connect_active_notify(move |s| {
        if u.updating.get() {
            return;
        }
        let on = s.is_active();
        action(&u, if on { "Turning WiFi on…" } else { "Turning WiFi off…" }, move || net::set_wifi(on));
    });
    let u = ui.clone();
    ui.rescan.connect_clicked(move |_| action(&u, "Searching for networks…", net::rescan));
    let u = ui.clone();
    ui.hidden.connect_clicked(move |_| join_dialog(&u, None));
    let u = ui.clone();
    ui.import.connect_clicked(move |_| import_vpn(&u));
    let u = ui.clone();
    ui.advanced.connect_clicked(move |_| {
        u.status.terminal("nmtui", "change the network settings (nmtui)");
    });
}

/// Reads the state from NetworkManager (off the GUI thread) and shows it.
fn refresh(ui: &Rc<Ui>) {
    let ui = ui.clone();
    ui::bg(net::query, move |r| match r {
        Ok(n) => show(&ui, n),
        Err(e) => ui.status.error(&format!("{e} (is NetworkManager running?)")),
    });
}

/// Runs a NetworkManager action off the GUI thread ("Turning WiFi on…"), then refreshes.
fn action(ui: &Rc<Ui>, doing: &str, f: impl FnOnce() -> Result<(), String> + Send + 'static) {
    let done = format!("{}: done", doing.trim_end_matches('…'));
    let u = ui.clone();
    ui.status.run(doing, &done, f, move || refresh(&u));
}

/// Shows `n`: devices, WiFi networks and VPNs, built again when they changed.
fn show(ui: &Rc<Ui>, n: Net) {
    if ui.last.borrow().as_ref() == Some(&n) {
        return;
    }
    ui.updating.set(true);

    ui::clear(&ui.devices);
    if n.devices.is_empty() {
        ui.devices.append(&ui::dim("No network device found."));
    }
    for d in &n.devices {
        let kind = match d.kind.as_str() {
            "ethernet" => "Wired",
            "wifi" => "WiFi",
            "wireguard" | "tun" => "VPN",
            other => other,
        };
        // status sheet row: device | state (coloured, mono) | connection | action
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        row.append(&gtk::Label::builder().label(format!("{kind} ({})", d.name)).xalign(0.0).build());
        let connected = d.state.starts_with("connected");
        row.append(&ui::dot(if connected {
            ui::Event::Ok
        } else if d.state.contains("unavailable") {
            ui::Event::Error
        } else {
            ui::Event::Warn
        }));
        let state = gtk::Label::builder().label(&d.state).xalign(0.0).build();
        state.add_css_class("mono");
        state.add_css_class(if connected { "ok-text" } else { "warning-text" });
        row.append(&state);
        let conn = gtk::Label::builder()
            .label(&d.connection)
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        conn.add_css_class("dim-label");
        row.append(&conn);
        if d.state.starts_with("connected") && d.kind != "wireguard" && d.kind != "tun" {
            let b = ui::styled_button("Disconnect", ui::ButtonKind::Destructive);
            let u = ui.clone();
            let dev = d.name.clone();
            b.connect_clicked(move |_| {
                let dev = dev.clone();
                action(&u, "Disconnecting…", move || net::disconnect(&dev));
            });
            row.append(&b);
        }
        ui.devices.append(&row);
    }

    let has_wifi = n.wifi_device().is_some();
    ui.wifi_group.set_visible(has_wifi);
    ui.wifi_switch.set_active(n.wifi_enabled);
    ui::clear(&ui.networks);
    if has_wifi && !n.wifi_enabled {
        ui.networks.append(&ui::dim("WiFi is off."));
    } else if has_wifi && n.networks.is_empty() {
        ui.networks.append(&ui::dim("No networks found yet."));
    }
    for w in &n.networks {
        ui.networks.append(&network_row(ui, &n, w));
    }

    ui::clear(&ui.vpns);
    let mut any = false;
    for c in n.vpns() {
        any = true;
        let sw = gtk::Switch::builder().active(c.active).build();
        let u = ui.clone();
        let uuid = c.uuid.clone();
        sw.connect_active_notify(move |s| {
            if u.updating.get() {
                return;
            }
            let uuid = uuid.clone();
            if s.is_active() {
                action(&u, "Connecting the VPN…", move || net::up(&uuid));
            } else {
                action(&u, "Disconnecting the VPN…", move || net::down(&uuid));
            }
        });
        let kind = if c.kind == "wireguard" { "WireGuard" } else { "VPN" };
        let row = ui::row(&format!("{} ({kind})", c.name), &sw);
        let forget = ui::styled_button("Remove", ui::ButtonKind::Destructive);
        let u = ui.clone();
        let uuid = c.uuid.clone();
        forget.connect_clicked(move |_| {
            let uuid = uuid.clone();
            action(&u, "Removing…", move || net::forget(&uuid));
        });
        row.append(&forget);
        ui.vpns.append(&row);
    }
    if !any {
        ui.vpns.append(&ui::dim("No VPN yet. Import the configuration file from your VPN provider."));
    }

    ui.updating.set(false);
    *ui.last.borrow_mut() = Some(n);
}

/// The WiFi icon for a signal strength in %.
fn signal_icon(signal: u32) -> &'static str {
    match signal {
        75.. => "network-wireless-signal-excellent-symbolic",
        50..=74 => "network-wireless-signal-good-symbolic",
        25..=49 => "network-wireless-signal-ok-symbolic",
        _ => "network-wireless-signal-weak-symbolic",
    }
}

/// A WiFi network: signal, name, Connect or Disconnect, and Forget when it is saved.
fn network_row(ui: &Rc<Ui>, n: &Net, w: &net::Wifi) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let sig = gtk::Image::from_icon_name(signal_icon(w.signal));
    sig.set_tooltip_text(Some(&format!("Signal {} %", w.signal)));
    row.append(&sig);
    let sec = net::security(&w.security);
    let mut name = w.ssid.clone();
    if sec != Security::Open {
        name += &format!("  ({})", w.security);
    }
    let l = gtk::Label::builder()
        .label(name)
        .xalign(0.0)
        .hexpand(true)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();
    if w.in_use {
        l.add_css_class("heading");
    }
    row.append(&l);

    let saved = n.saved(&w.ssid).cloned();
    if let Some(c) = &saved {
        let forget = ui::styled_button("Forget", ui::ButtonKind::Destructive);
        let u = ui.clone();
        let uuid = c.uuid.clone();
        forget.connect_clicked(move |_| {
            let uuid = uuid.clone();
            action(&u, "Forgetting the network…", move || net::forget(&uuid));
        });
        row.append(&forget);
    }
    let btn = gtk::Button::with_label(if w.in_use { "Disconnect" } else { "Connect" });
    let u = ui.clone();
    let wifi = w.clone();
    let device = n.wifi_device().map(|d| d.name.clone()).unwrap_or_default();
    btn.connect_clicked(move |_| {
        if wifi.in_use {
            let device = device.clone();
            action(&u, "Disconnecting…", move || net::disconnect(&device));
        } else if let Some(c) = &saved {
            let uuid = c.uuid.clone();
            action(&u, &format!("Connecting to {}…", wifi.ssid), move || net::up(&uuid));
        } else {
            match net::security(&wifi.security) {
                Security::Open => {
                    let ssid = wifi.ssid.clone();
                    action(&u, &format!("Connecting to {ssid}…"), move || net::join_open(&ssid));
                }
                Security::Unsupported => u.status.error(
                    "This network needs enterprise login (802.1X) or WEP: use Advanced settings (nmtui).",
                ),
                _ => join_dialog(&u, Some(wifi.clone())),
            }
        }
    });
    row.append(&btn);
    row
}

/// Password dialog for a listed network, or SSID + security + password for a hidden one.
fn join_dialog(ui: &Rc<Ui>, network: Option<net::Wifi>) {
    let title = match &network {
        Some(w) => format!("Connect to {}", w.ssid),
        None => "Connect to a hidden network".into(),
    };
    let dialog = ui::Dialog::new(&ui.win, &title, 380);
    let ssid = gtk::Entry::builder().placeholder_text("Network name (SSID)").build();
    let kinds = gtk::DropDown::from_strings(&["WPA/WPA2 Personal", "WPA3 Personal", "None (open)"]);
    if network.is_none() {
        dialog.append(&ssid);
        dialog.append(&ui::row("Security", &kinds));
    }
    let password = gtk::PasswordEntry::builder()
        .show_peek_icon(true)
        .placeholder_text("Password")
        .activates_default(true)
        .build();
    dialog.append(&password);
    let connect = dialog.buttons("Cancel", "Connect", ui::ButtonKind::Suggested);
    {
        let password = password.clone();
        kinds.connect_selected_notify(move |k| password.set_sensitive(k.selected() != 2));
    }
    let focus: gtk::Widget = if network.is_none() { ssid.clone().upcast() } else { password.clone().upcast() };
    {
        let u = ui.clone();
        let dialog = dialog.clone();
        connect.connect_clicked(move |_| {
            let (name, sec, hidden) = match &network {
                Some(w) => (w.ssid.clone(), net::security(&w.security), false),
                None => {
                    let sec = match kinds.selected() {
                        0 => Security::Personal,
                        1 => Security::Wpa3,
                        _ => Security::Open,
                    };
                    (ssid.text().trim().to_string(), sec, true)
                }
            };
            let pw = password.text().to_string();
            if name.is_empty() {
                return;
            }
            if sec != Security::Open && pw.len() < 8 {
                dialog.error("A WPA password has at least 8 characters.");
                return;
            }
            dialog.close();
            action(&u, &format!("Connecting to {name}…"), move || net::join(&name, sec, &pw, hidden));
        });
    }
    dialog.present();
    focus.grab_focus();
}

const VPN_FILES: ui::FileKind = ui::FileKind { name: "VPN configuration (*.conf, *.ovpn)", patterns: &["*.conf", "*.ovpn"] };

/// Import…: adds a WireGuard or OpenVPN connection from a file.
fn import_vpn(ui: &Rc<Ui>) {
    let u = ui.clone();
    ui::open_file(&ui.win, "Import a VPN configuration", &VPN_FILES, move |path| {
        let path = path.to_string_lossy().into_owned();
        u.status.info("Importing…");
        let uu = u.clone();
        ui::bg(move || net::import_vpn(&path), move |r| {
            match r {
                Ok(msg) => uu.status.info(&msg),
                Err(e) => uu.status.error(&e),
            }
            refresh(&uu);
        });
    });
}
