//! The user's files: where they are (XDG base directories, .desktop files), writing them
//! so a crash never leaves one half written, ini keys, and sizes as text. No GUI here:
//! pivos-displayd uses it too.

use std::path::{Path, PathBuf};

/// The user's home folder ($HOME).
pub fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}

/// Settings of the user's apps: $XDG_CONFIG_HOME, or ~/.config when it is not set.
/// Tests set XDG_CONFIG_HOME to a scratch folder, so they never touch the real one.
pub fn config_home() -> PathBuf {
    xdg_dir("XDG_CONFIG_HOME", ".config")
}

/// Files that can be downloaded again: $XDG_CACHE_HOME, or ~/.cache.
pub fn cache_home() -> PathBuf {
    xdg_dir("XDG_CACHE_HOME", ".cache")
}

/// A base directory from `var`, or `fallback` in the home folder. A relative path in the
/// variable is ignored, as the XDG spec says.
fn xdg_dir(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home().join(fallback))
}

/// The desktops of this session from $XDG_CURRENT_DESKTOP, lower case ("labwc", "wlroots").
pub fn current_desktops() -> Vec<String> {
    std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .split(':')
        .filter(|d| !d.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// The .desktop files in `dir` (none when it is missing).
pub fn desktop_files(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "desktop"))
        .collect()
}

/// Writes `text` to `path`: first to a temporary file next to it, then renamed over it.
/// A rename is atomic, so a crash leaves the old file or the new one, never half of it.
/// Creates the folder when it is missing.
pub fn write_atomic(path: &Path, text: &str) -> Result<(), String> {
    let err = |e: std::io::Error| format!("{}: {e}", path.display());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(err)?;
    }
    let tmp = path.with_extension("pivos-tmp");
    std::fs::write(&tmp, text).map_err(err)?;
    std::fs::rename(&tmp, path).map_err(err)
}

/// `text` of an ini file (.desktop, GTK settings.ini) with `key=value` set in `[section]`
/// and the rest kept: an existing key is replaced, a new one goes at the end of the
/// section, a missing section at the end of the file.
pub fn ini_set(text: &str, section: &str, key: &str, value: &str) -> String {
    let header = format!("[{section}]");
    let mut out = Vec::new();
    let (mut inside, mut done) = (false, false);
    for line in text.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            if inside && !done {
                out.push(format!("{key}={value}"));
                done = true;
            }
            inside = l == header;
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
            out.push(header);
        }
        out.push(format!("{key}={value}"));
    }
    out.join("\n") + "\n"
}

/// A size for people: 512 KiB, 10.2 MiB, 1.5 GiB, 1.8 TiB (packages, disks, memory).
pub fn size_text(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    let b = bytes as f64;
    if b >= KIB.powi(4) {
        format!("{:.1} TiB", b / KIB.powi(4))
    } else if b >= KIB.powi(3) {
        format!("{:.1} GiB", b / KIB.powi(3))
    } else if b >= KIB.powi(2) {
        format!("{:.1} MiB", b / KIB.powi(2))
    } else {
        format!("{:.0} KiB", b / KIB)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(size_text(512 * 1024), "512 KiB");
        assert_eq!(size_text(10 * 1024 * 1024 + 200 * 1024), "10.2 MiB");
        assert_eq!(size_text(3 * 1024 * 1024 * 1024), "3.0 GiB");
        assert_eq!(size_text(2 * 1024 * 1024 * 1024 * 1024), "2.0 TiB");
    }

    #[test]
    fn ini_keys_are_set_in_their_section() {
        let set = |t: &str| ini_set(t, "Desktop Entry", "Hidden", "true");
        let t = "[Desktop Entry]\nName=A\nHidden=false\n\n[Desktop Action b]\nHidden=x\n";
        assert_eq!(set(t), "[Desktop Entry]\nName=A\nHidden=true\n\n[Desktop Action b]\nHidden=x\n");
        let t = "[Desktop Entry]\nName=A\n[Desktop Action b]\nExec=b\n";
        assert_eq!(set(t), "[Desktop Entry]\nName=A\nHidden=true\n[Desktop Action b]\nExec=b\n");
        assert_eq!(set("[Desktop Entry]\nName=A"), "[Desktop Entry]\nName=A\nHidden=true\n");
        assert_eq!(set("[Other]\nHidden=x"), "[Other]\nHidden=x\n[Desktop Entry]\nHidden=true\n");
        assert_eq!(set(""), "[Desktop Entry]\nHidden=true\n");
    }
}
