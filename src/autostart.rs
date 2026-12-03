//! Apps started after login: the freedesktop autostart standard. Entries are .desktop
//! files in ~/.config/autostart (the user's, they win) and /etc/xdg/autostart (from
//! packages). Steam, Discord and others write there when you tick "start with the
//! computer". labwc does not read them itself: its autostart runs
//! `pivos-settings autostart run`, which starts the enabled ones and exits.
//!
//! Turning off a package's entry writes a copy with Hidden=true to the user's folder
//! (what the standard says); the package's file is never touched.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The line that starts them from labwc's autostart.
pub const RUN_LINE: &str = "pivos-settings autostart run >/dev/null 2>&1 &";

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// file name, e.g. "steam.desktop"
    pub id: String,
    pub name: String,
    pub comment: String,
    pub icon: String,
    /// the file that counts (the user's when there is one)
    pub path: PathBuf,
    /// there is a file in the user's folder
    pub user: bool,
    /// a package installed one in /etc/xdg/autostart
    pub system: bool,
    pub enabled: bool,
}

fn config_home() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"))
}

pub fn user_dir() -> PathBuf {
    config_home().join("autostart")
}

fn system_dirs() -> Vec<PathBuf> {
    let dirs = std::env::var("XDG_CONFIG_DIRS").ok().filter(|d| !d.is_empty()).unwrap_or_else(|| "/etc/xdg".into());
    dirs.split(':').filter(|d| d.starts_with('/')).map(|d| Path::new(d).join("autostart")).collect()
}

/// Keys of the [Desktop Entry] group (localised keys like Name[cs] are skipped).
fn keys(text: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let mut inside = false;
    for line in text.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            inside = l == "[Desktop Entry]";
            continue;
        }
        if !inside || l.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = l.split_once('=') {
            let k = k.trim();
            if !k.contains('[') {
                map.insert(k.to_string(), v.trim().to_string());
            }
        }
    }
    map
}

fn desktops() -> Vec<String> {
    std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .split(':')
        .filter(|d| !d.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Does the entry belong to this desktop at all? (OnlyShowIn=GNOME ones do not.)
fn for_this_desktop(k: &BTreeMap<String, String>, desktops: &[String]) -> bool {
    let list = |key: &str| -> Vec<String> {
        k.get(key).map(|v| v.split(';').filter(|s| !s.is_empty()).map(str::to_lowercase).collect()).unwrap_or_default()
    };
    let only = list("OnlyShowIn");
    let not = list("NotShowIn");
    if !only.is_empty() && !only.iter().any(|d| desktops.contains(d)) {
        return false;
    }
    !not.iter().any(|d| desktops.contains(d))
        // conditions from GNOME/KDE we cannot check: not ours
        && !k.contains_key("AutostartCondition")
        && k.get("Type").is_none_or(|t| t == "Application")
}

fn on(k: &BTreeMap<String, String>) -> bool {
    k.get("Hidden").is_none_or(|v| v != "true") && k.get("X-GNOME-Autostart-enabled").is_none_or(|v| v != "false")
}

fn files_in(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut v: Vec<(String, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "desktop"))
        .filter_map(|p| Some((p.file_name()?.to_string_lossy().into_owned(), p)))
        .collect();
    v.sort();
    v
}

/// Entries for this desktop, sorted by name.
pub fn list() -> Vec<Entry> {
    let desktops = desktops();
    let mut system: BTreeMap<String, PathBuf> = BTreeMap::new();
    // the first system dir wins, like the user's wins over all of them
    for dir in system_dirs().iter().rev() {
        system.extend(files_in(dir));
    }
    let user: BTreeMap<String, PathBuf> = files_in(&user_dir()).into_iter().collect();
    let mut out = Vec::new();
    for id in system.keys().chain(user.keys().filter(|id| !system.contains_key(*id))) {
        let path = user.get(id).or_else(|| system.get(id)).expect("listed").clone();
        let k = keys(&std::fs::read_to_string(&path).unwrap_or_default());
        // a user's Hidden=true copy turns the package's entry off, it still belongs here
        let base = match (user.get(id), system.get(id)) {
            (Some(_), Some(s)) => keys(&std::fs::read_to_string(s).unwrap_or_default()),
            _ => k.clone(),
        };
        if !for_this_desktop(&base, &desktops) {
            continue;
        }
        let get = |key: &str| k.get(key).or_else(|| base.get(key)).cloned().unwrap_or_default();
        out.push(Entry {
            id: id.clone(),
            name: Some(get("Name")).filter(|n| !n.is_empty()).unwrap_or_else(|| id.trim_end_matches(".desktop").to_string()),
            comment: get("Comment"),
            icon: get("Icon"),
            path,
            user: user.contains_key(id),
            system: system.contains_key(id),
            enabled: on(&k),
        });
    }
    out.sort_by_key(|e| e.name.to_lowercase());
    out
}

/// `text` with `key=value` set in [Desktop Entry] (added after the group line if missing).
fn with_key(text: &str, key: &str, value: &str) -> String {
    let mut out = Vec::new();
    let (mut inside, mut done) = (false, false);
    for line in text.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            if inside && !done {
                out.push(format!("{key}={value}"));
                done = true;
            }
            inside = l == "[Desktop Entry]";
            out.push(line.to_string());
            continue;
        }
        if inside && l.split_once('=').is_some_and(|(k, _)| k.trim() == key) {
            if !done {
                out.push(format!("{key}={value}"));
                done = true;
            }
            continue;
        }
        out.push(line.to_string());
    }
    if !done {
        if !inside {
            out.push("[Desktop Entry]".into());
        }
        out.push(format!("{key}={value}"));
    }
    out.join("\n") + "\n"
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    crate::labwc::write_atomic(path, text)
}

pub fn set_enabled(e: &Entry, enabled: bool) -> Result<(), String> {
    let target = user_dir().join(&e.id);
    let text = std::fs::read_to_string(&e.path).map_err(|err| format!("{}: {err}", e.path.display()))?;
    let mut text = with_key(&text, "Hidden", if enabled { "false" } else { "true" });
    if keys(&text).contains_key("X-GNOME-Autostart-enabled") {
        text = with_key(&text, "X-GNOME-Autostart-enabled", if enabled { "true" } else { "false" });
    }
    write(&target, &text)
}

/// Starts the app `desktop_id` (an installed app, e.g. "firefox.desktop") after login.
pub fn add(desktop_id: &str, source: &Path) -> Result<(), String> {
    let text = std::fs::read_to_string(source).map_err(|e| format!("{}: {e}", source.display()))?;
    let text = with_key(&text, "Hidden", "false");
    write(&user_dir().join(desktop_id), &text)
}

/// Removes the user's own entry; a package's entry can only be turned off.
pub fn remove(e: &Entry) -> Result<(), String> {
    if e.system || !e.user {
        return Err(format!("{} comes from a package: turn it off instead", e.name));
    }
    std::fs::remove_file(&e.path).map_err(|err| format!("{}: {err}", e.path.display()))
}

/// Does labwc's autostart run us? (Systems installed before this page need the line.)
pub fn hooked() -> bool {
    std::fs::read_to_string(crate::labwc::config_dir().join("autostart"))
        .is_ok_and(|t| t.lines().any(|l| !l.trim_start().starts_with('#') && l.contains("pivos-settings autostart run")))
}

/// Adds RUN_LINE to labwc's autostart (the rest of the file stays as it is).
pub fn hook() -> Result<(), String> {
    let path = crate::labwc::config_dir().join("autostart");
    let mut text = std::fs::read_to_string(&path).unwrap_or_default();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text += "# apps from ~/.config/autostart and /etc/xdg/autostart (PivOS Settings > Startup Apps)\n";
    text += RUN_LINE;
    text.push('\n');
    write(&path, &text)
}

/// Starts every enabled entry; returns the names of those it started and the errors.
pub fn run() -> (Vec<String>, Vec<String>) {
    use gtk::gio::prelude::*;
    let (mut started, mut errors) = (Vec::new(), Vec::new());
    for e in list().into_iter().filter(|e| e.enabled) {
        let k = keys(&std::fs::read_to_string(&e.path).unwrap_or_default());
        // TryExec: skip apps that are no longer installed
        if let Some(t) = k.get("TryExec") {
            if gtk::glib::find_program_in_path(t).is_none() {
                continue;
            }
        }
        match gio_unix::DesktopAppInfo::from_filename(&e.path) {
            Some(app) => match app.launch(&[], None::<&gtk::gio::AppLaunchContext>) {
                Ok(()) => started.push(e.name),
                Err(err) => errors.push(format!("{}: {err}", e.name)),
            },
            None => errors.push(format!("{}: not a valid .desktop file", e.path.display())),
        }
    }
    (started, errors)
}

/// Text for `pivos-settings autostart list`.
pub fn as_text() -> String {
    let mut t = String::new();
    for e in list() {
        let from = match (e.user, e.system) {
            (true, true) => "package, changed",
            (false, true) => "package",
            _ => "yours",
        };
        t += &format!("{:<4} {:<28} {:<18} {}\n", if e.enabled { "on" } else { "off" }, e.name, from, e.id);
    }
    t + &format!("started at login: {}\n", if hooked() { "yes" } else { "no (labwc autostart lacks the line)" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_entry_group_only() {
        let k = keys("[Desktop Entry]\nName=Steam\nName[cs]=Pára\nExec=steam %U\n[Desktop Action x]\nName=Other\n");
        assert_eq!(k.get("Name").map(String::as_str), Some("Steam"));
        assert_eq!(k.get("Exec").map(String::as_str), Some("steam %U"));
        assert_eq!(k.len(), 2);
    }

    #[test]
    fn desktop_filters() {
        let d = vec!["labwc".to_string(), "wlroots".to_string()];
        let k = |t: &str| keys(&format!("[Desktop Entry]\nType=Application\n{t}\n"));
        assert!(for_this_desktop(&k(""), &d));
        assert!(!for_this_desktop(&k("OnlyShowIn=GNOME;Unity;"), &d));
        assert!(for_this_desktop(&k("OnlyShowIn=GNOME;labwc;"), &d));
        assert!(!for_this_desktop(&k("NotShowIn=labwc;"), &d));
        assert!(!for_this_desktop(&k("AutostartCondition=GSettings x y"), &d));
        assert!(on(&k("")) && !on(&k("Hidden=true")) && !on(&k("X-GNOME-Autostart-enabled=false")));
    }

    #[test]
    fn sets_keys_in_the_entry_group() {
        let t = "[Desktop Entry]\nName=A\nHidden=false\n\n[Desktop Action b]\nHidden=x\n";
        let out = with_key(t, "Hidden", "true");
        assert_eq!(out, "[Desktop Entry]\nName=A\nHidden=true\n\n[Desktop Action b]\nHidden=x\n");
        let out = with_key("[Desktop Entry]\nName=A\n[Desktop Action b]\nExec=b\n", "Hidden", "true");
        assert_eq!(out, "[Desktop Entry]\nName=A\nHidden=true\n[Desktop Action b]\nExec=b\n");
        assert_eq!(with_key("[Desktop Entry]\nName=A", "Hidden", "true"), "[Desktop Entry]\nName=A\nHidden=true\n");
    }

    #[test]
    fn package_entries_are_turned_off_with_a_copy() {
        let dir = std::env::temp_dir().join(format!("pivos-autostart-{}", std::process::id()));
        let sys = dir.join("xdg/autostart");
        std::fs::create_dir_all(&sys).unwrap();
        std::fs::write(sys.join("a.desktop"), "[Desktop Entry]\nType=Application\nName=Alpha\nExec=true\n").unwrap();
        std::fs::write(sys.join("g.desktop"), "[Desktop Entry]\nType=Application\nName=G\nExec=true\nOnlyShowIn=GNOME;\n").unwrap();
        // SAFETY: the only test that changes the environment
        unsafe {
            std::env::set_var("XDG_CONFIG_HOME", dir.join("home"));
            std::env::set_var("XDG_CONFIG_DIRS", dir.join("xdg"));
            std::env::set_var("XDG_CURRENT_DESKTOP", "labwc:wlroots");
        }
        let l = list();
        assert_eq!(l.len(), 1, "the GNOME-only entry is not listed");
        assert!(l[0].enabled && l[0].system && !l[0].user);
        set_enabled(&l[0], false).unwrap();
        let l = list();
        assert!(!l[0].enabled && l[0].user && l[0].system);
        assert!(remove(&l[0]).is_err(), "a package's entry is not deleted");
        assert!(std::fs::read_to_string(sys.join("a.desktop")).unwrap().contains("Name=Alpha"));
        set_enabled(&l[0], true).unwrap();
        assert!(list()[0].enabled);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
