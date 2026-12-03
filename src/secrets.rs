//! Passwords: the Secret Service (org.freedesktop.secrets) that apps such as browsers,
//! VS Code and git keep their passwords and tokens in. PivOS uses oo7, an optional
//! package: it encrypts the keyring with the login password and PAM unlocks it at login.
//!
//! Reading and changing go over the session bus with the standard Secret Service API.
//! Secrets travel in a "plain" session: the session bus is private to this user, and
//! the daemon decrypts them for any client of the bus anyway.
//! Installing and removing need root: scripts for ui::open_terminal (sudo, pacman asks).

use gtk::gio;
use gtk::glib::{self, prelude::*, Variant, VariantTy};
use std::collections::HashMap;

/// Installed by the oo7 package; the Passwords page exists only when it is there.
pub const DAEMON: &str = "/usr/lib/oo7-daemon";
const BUS_NAME: &str = "org.freedesktop.secrets";
const ROOT: &str = "/org/freedesktop/secrets";
const SERVICE: &str = "org.freedesktop.Secret.Service";
const COLLECTION: &str = "org.freedesktop.Secret.Collection";
const ITEM: &str = "org.freedesktop.Secret.Item";
/// gnome-keyring's interface for a password typed in the client; oo7 has it too
const MASTER: &str = "org.gnome.keyring.InternalUnsupportedGuiltRiddenInterface";
/// other programs that can own org.freedesktop.secrets; two at once fight over it
pub const OTHERS: &[(&str, &str)] = &[("gnome-keyring", "gnome-keyring-daemon"), ("kwallet", "ksecretd")];

pub fn installed() -> bool {
    std::path::Path::new(DAEMON).exists()
}

#[derive(Clone, Debug, PartialEq)]
pub enum Provider {
    /// nothing owns the bus name (not started: log out and back in after installing)
    None,
    Oo7,
    /// another program answers instead of oo7 (process name)
    Other(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub path: String,
    pub label: String,
    pub attributes: Vec<(String, String)>,
    /// seconds since the epoch, 0 when unknown
    pub modified: u64,
}

impl Item {
    /// Which app stored it, from the attributes apps commonly set.
    pub fn app(&self) -> String {
        let get = |k: &str| self.attributes.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone());
        if let Some(a) = get("application").or_else(|| get("xdg:schema")) {
            // org.chromium.Chromium / chrome_libsecret_os_crypt_password_v2 / org.freedesktop.Secret.Generic
            return match a.as_str() {
                "org.freedesktop.Secret.Generic" => get("service").unwrap_or(a),
                s if s.starts_with("chrome") => "Chromium".into(),
                _ => a,
            };
        }
        get("service").or_else(|| get("server")).unwrap_or_default()
    }

    /// Text the filter matches: label, app and attribute values.
    pub fn haystack(&self) -> String {
        let mut s = format!("{} {}", self.label, self.app());
        for (_, v) in &self.attributes {
            s.push(' ');
            s.push_str(v);
        }
        s.to_lowercase()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub provider: Provider,
    /// the default collection ("Login"), None when there is none yet
    pub collection: Option<String>,
    pub label: String,
    pub locked: bool,
    /// empty while locked: the daemon does not list item details of a locked keyring
    pub items: Vec<Item>,
    /// other secret services installed next to oo7 (package names)
    pub conflicts: Vec<String>,
    /// the keyring files, readable only by the user
    pub private_files: bool,
}

fn bus() -> Result<gio::DBusConnection, String> {
    gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).map_err(|e| e.to_string())
}

fn message(e: &glib::Error) -> String {
    let m = e.to_string();
    m.rsplit_once(": ").map(|(_, msg)| msg.to_string()).unwrap_or(m)
}

fn call(
    bus: &gio::DBusConnection,
    dest: &str,
    path: &str,
    iface: &str,
    method: &str,
    args: Option<&Variant>,
    reply: &str,
) -> Result<Variant, String> {
    // GDBus aborts on a malformed path (items come from the command line too)
    object(path)?;
    bus.call_sync(
        Some(dest),
        path,
        iface,
        method,
        args,
        VariantTy::new(reply).ok(),
        gio::DBusCallFlags::NO_AUTO_START,
        20_000,
        gio::Cancellable::NONE,
    )
    .map_err(|e| message(&e))
}

fn prop(bus: &gio::DBusConnection, path: &str, iface: &str, name: &str) -> Result<Variant, String> {
    let r = call(bus, BUS_NAME, path, "org.freedesktop.DBus.Properties", "Get", Some(&(iface, name).to_variant()), "(v)")?;
    Ok(r.child_value(0).as_variant().unwrap_or(r))
}

fn provider(bus: &gio::DBusConnection) -> Provider {
    let dbus = |m: &str| {
        call(bus, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", m, Some(&(BUS_NAME,).to_variant()), if m == "GetNameOwner" { "(s)" } else { "(u)" })
    };
    if dbus("GetNameOwner").is_err() {
        return Provider::None;
    }
    let Some(pid) = dbus("GetConnectionUnixProcessID").ok().and_then(|v| v.child_value(0).get::<u32>()) else {
        return Provider::Other("unknown".into());
    };
    let comm = std::fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default().trim().to_string();
    if comm.starts_with("oo7-daemon") {
        Provider::Oo7
    } else {
        Provider::Other(if comm.is_empty() { "unknown".into() } else { comm })
    }
}

fn conflicts() -> Vec<String> {
    OTHERS
        .iter()
        .filter(|(pkg, _)| {
            std::process::Command::new("pacman")
                .args(["-Q", pkg])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        })
        .map(|(pkg, _)| pkg.to_string())
        .collect()
}

/// ~/.local/share/keyrings and its files: no access for other users.
fn private_files() -> bool {
    use std::os::unix::fs::PermissionsExt;
    let dir = glib::user_data_dir().join("keyrings");
    let Ok(walk) = std::fs::read_dir(dir.join("v1")).map(|d| d.flatten().collect::<Vec<_>>()) else {
        return true; // nothing stored yet
    };
    let private = |p: &std::path::Path| std::fs::metadata(p).is_ok_and(|m| m.permissions().mode() & 0o077 == 0);
    private(&dir) && walk.iter().all(|e| private(&e.path()))
}

pub fn query() -> Result<State, String> {
    let conflicts = conflicts();
    let private_files = private_files();
    let empty = |provider| State {
        provider,
        collection: None,
        label: String::new(),
        locked: true,
        items: Vec::new(),
        conflicts: conflicts.clone(),
        private_files,
    };
    let bus = bus()?;
    let provider = provider(&bus);
    if provider == Provider::None {
        return Ok(empty(Provider::None));
    }
    let alias = call(&bus, BUS_NAME, ROOT, SERVICE, "ReadAlias", Some(&("default",).to_variant()), "(o)")?;
    let path = alias.child_value(0).str().unwrap_or("/").to_string();
    if path == "/" {
        return Ok(empty(provider));
    }
    let label = prop(&bus, &path, COLLECTION, "Label")?.str().unwrap_or_default().to_string();
    let locked = prop(&bus, &path, COLLECTION, "Locked")?.get::<bool>().unwrap_or(true);
    let mut items = Vec::new();
    if !locked {
        let paths: Vec<String> = prop(&bus, &path, COLLECTION, "Items")?
            .iter()
            .filter_map(|v| v.str().map(str::to_string))
            .collect();
        for p in paths {
            let label = prop(&bus, &p, ITEM, "Label").ok().and_then(|v| v.str().map(str::to_string)).unwrap_or_default();
            let attributes: HashMap<String, String> =
                prop(&bus, &p, ITEM, "Attributes").ok().and_then(|v| v.get()).unwrap_or_default();
            let mut attributes: Vec<(String, String)> = attributes.into_iter().collect();
            attributes.sort();
            let modified = prop(&bus, &p, ITEM, "Modified").ok().and_then(|v| v.get::<u64>()).unwrap_or(0);
            items.push(Item { path: p, label, attributes, modified });
        }
        items.sort_by_key(|i| (i.app().to_lowercase(), i.label.to_lowercase()));
    }
    Ok(State { provider, collection: Some(path), label, locked, items, conflicts, private_files })
}

/// A plain session for reading or sending secrets; closed when dropped.
struct Session<'a> {
    bus: &'a gio::DBusConnection,
    path: String,
}

impl<'a> Session<'a> {
    fn open(bus: &'a gio::DBusConnection) -> Result<Self, String> {
        let r = call(bus, BUS_NAME, ROOT, SERVICE, "OpenSession", Some(&("plain", Variant::from_variant(&"".to_variant())).to_variant()), "(vo)")?;
        Ok(Session { bus, path: r.child_value(1).str().unwrap_or_default().to_string() })
    }

    /// The (oayays) secret struct with this session.
    fn secret(&self, value: &[u8]) -> Variant {
        let path = glib::variant::ObjectPath::try_from(self.path.as_str()).expect("object path from the daemon");
        (path, Vec::<u8>::new(), value.to_vec(), "text/plain").to_variant()
    }
}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        let _ = call(self.bus, BUS_NAME, &self.path, "org.freedesktop.Secret.Session", "Close", None, "()");
    }
}

fn object(path: &str) -> Result<glib::variant::ObjectPath, String> {
    glib::variant::ObjectPath::try_from(path).map_err(|_| format!("not a D-Bus object path: {path}"))
}

/// The stored secret of one item, as text (lossy when it is not UTF-8).
pub fn secret(item: &str) -> Result<String, String> {
    let bus = bus()?;
    let session = Session::open(&bus)?;
    let r = call(&bus, BUS_NAME, item, ITEM, "GetSecret", Some(&(object(&session.path)?,).to_variant()), "((oayays))")?;
    let value: Vec<u8> = r.child_value(0).child_value(2).get().unwrap_or_default();
    let text = String::from_utf8_lossy(&value).into_owned();
    wipe_bytes(value);
    Ok(text)
}

pub fn delete(item: &str) -> Result<(), String> {
    let bus = bus()?;
    let r = call(&bus, BUS_NAME, item, ITEM, "Delete", None, "(o)")?;
    match r.child_value(0).str() {
        Some("/") => Ok(()),
        _ => Err("the password service wants to ask in its own window, which PivOS does not have".into()),
    }
}

pub fn lock(collection: &str) -> Result<(), String> {
    let bus = bus()?;
    call(&bus, BUS_NAME, ROOT, SERVICE, "Lock", Some(&(vec![object(collection)?],).to_variant()), "(aoo)").map(|_| ())
}

/// Unlocks with the keyring password (the login password, unless it was changed).
pub fn unlock(collection: &str, password: String) -> Result<(), String> {
    let bus = bus()?;
    let session = Session::open(&bus)?;
    let args = Variant::tuple_from_iter([object(collection)?.to_variant(), session.secret(password.as_bytes())]);
    wipe(password);
    call(&bus, BUS_NAME, ROOT, MASTER, "UnlockWithMasterPassword", Some(&args), "()").map_err(|e| wrong_password(&e))?;
    // a wrong password may also just leave it locked
    if prop(&bus, collection, COLLECTION, "Locked")?.get::<bool>().unwrap_or(true) {
        return Err("Wrong password".into());
    }
    Ok(())
}

/// Encrypts the keyring with a new password. Changing the login password with passwd
/// does this by itself (pam_oo7 in /etc/pam.d/passwd).
pub fn change_password(collection: &str, old: String, new: String) -> Result<(), String> {
    let bus = bus()?;
    let session = Session::open(&bus)?;
    let args = Variant::tuple_from_iter([
        object(collection)?.to_variant(),
        session.secret(old.as_bytes()),
        session.secret(new.as_bytes()),
    ]);
    wipe(old);
    wipe(new);
    call(&bus, BUS_NAME, ROOT, MASTER, "ChangeWithMasterPassword", Some(&args), "()").map(|_| ()).map_err(|e| wrong_password(&e))
}

fn wrong_password(e: &str) -> String {
    let l = e.to_lowercase();
    if l.contains("password") || l.contains("secret") || l.contains("decrypt") || l.contains("mac") {
        "Wrong password".to_string()
    } else {
        e.to_string()
    }
}

/// Overwrites a password before its memory is freed. Copies made by GTK and D-Bus are
/// out of reach; this only keeps our own copies from lingering.
pub fn wipe(s: String) {
    wipe_bytes(s.into_bytes());
}

fn wipe_bytes(mut b: Vec<u8>) {
    for x in b.iter_mut() {
        // volatile, so the compiler does not drop the writes to memory that is freed next
        unsafe { std::ptr::write_volatile(x, 0) };
    }
}

// ---- install and remove (terminal scripts) ----

/// Lines in /etc/pam.d: "-" makes PAM skip them when pam_oo7.so is missing, so a
/// removed package never breaks the login.
const PAM: &[(&str, &str)] = &[
    ("/etc/pam.d/greetd", "-auth       optional     pam_oo7.so"),
    ("/etc/pam.d/greetd", "-session    optional     pam_oo7.so auto_start"),
    ("/etc/pam.d/passwd", "-password   optional     pam_oo7.so"),
];

/// Installs oo7, starts it for every user at login and lets PAM unlock it with the
/// login password; then starts it now. The keyring itself is made at the next login,
/// when PAM has the password.
pub fn install_script() -> String {
    let mut s = String::from("sudo pacman -S --needed oo7\nsudo systemctl --global enable oo7-daemon.service\n");
    for (file, line) in PAM {
        s += &format!("grep -qxF -- '{line}' {file} || echo '{line}' | sudo tee -a {file} >/dev/null\n");
    }
    s += "systemctl --user start oo7-daemon.service || true\n";
    s += "echo\necho 'Passwords are set up. Log out and back in: the login unlocks them from now on.'";
    stop_on_error(&s)
}

/// Undoes install_script; pacman asks first, nothing else changes when it is refused.
/// The keyring files stay in ~/.local/share/keyrings.
pub fn remove_script() -> String {
    // the unit file goes with the package, so its enable link is removed by hand
    let mut s = String::from("sudo pacman -Rs oo7\nsudo rm -f /etc/systemd/user/default.target.wants/oo7-daemon.service\n");
    for (file, line) in PAM {
        s += &format!("sudo sed -i '\\|^{}$|d' {file}\n", line.replace('|', "\\|"));
    }
    s += "systemctl --user stop oo7-daemon.service 2>/dev/null || true\n";
    s += "echo\necho 'Removed. The stored passwords stay encrypted in ~/.local/share/keyrings.'";
    stop_on_error(&s)
}

/// Stops at the first failed step (pacman refused, wrong sudo password) and says so,
/// without closing the terminal before it can be read (open_terminal waits after it).
fn stop_on_error(script: &str) -> String {
    format!("(\nset -e\n{script}\n) || {{ echo; echo 'Stopped: a step failed or was refused.'; }}")
}

/// Text for `pivos-settings passwords`.
pub fn as_text(s: &State) -> String {
    let provider = match &s.provider {
        Provider::None => "not running".to_string(),
        Provider::Oo7 => "oo7".to_string(),
        Provider::Other(p) => format!("{p} (not oo7)"),
    };
    let mut t = format!("service    {provider}\n");
    match &s.collection {
        None => t += "keyring    none yet\n",
        Some(_) => t += &format!("keyring    {} ({})\n", s.label, if s.locked { "locked" } else { "unlocked" }),
    }
    t += &format!("files      {}\n", if s.private_files { "private" } else { "readable by others" });
    if !s.conflicts.is_empty() {
        t += &format!("conflicts  {}\n", s.conflicts.join(", "));
    }
    for i in &s.items {
        t += &format!("item       {:<24} {}\n", i.app(), i.label);
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(attrs: &[(&str, &str)]) -> Item {
        Item {
            path: "/x".into(),
            label: "Label".into(),
            attributes: attrs.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
            modified: 0,
        }
    }

    #[test]
    fn app_names() {
        assert_eq!(item(&[("xdg:schema", "chrome_libsecret_os_crypt_password_v2"), ("application", "chromium")]).app(), "chromium");
        assert_eq!(item(&[("xdg:schema", "chrome_libsecret_os_crypt_password_v2")]).app(), "Chromium");
        assert_eq!(item(&[("xdg:schema", "org.freedesktop.Secret.Generic"), ("service", "git")]).app(), "git");
        assert_eq!(item(&[("service", "pivos-test")]).app(), "pivos-test");
        assert_eq!(item(&[]).app(), "");
    }

    #[test]
    fn pam_lines_are_optional_and_removable() {
        let install = install_script();
        let remove = remove_script();
        for (file, line) in PAM {
            assert!(line.starts_with('-'), "{line} must be skipped without the module");
            assert!(install.contains(line) && install.contains(file));
            assert!(remove.contains(file));
        }
        assert!(!install.contains("--noconfirm") && !remove.contains("--noconfirm"));
    }

    #[test]
    fn wipe_does_not_panic() {
        wipe("secret".to_string());
        wipe(String::new());
    }
}
