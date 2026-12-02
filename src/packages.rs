//! Installed packages, unused dependencies and the package cache. Reading needs no
//! rights; every change runs pacman with sudo in a terminal, where pacman itself lists
//! what it will do and asks (never --noconfirm).

use std::collections::HashSet;
use std::path::PathBuf;
use std::process::Command;

#[derive(Clone, Debug, PartialEq)]
pub struct Package {
    pub name: String,
    pub description: String,
    pub bytes: u64,
    /// installed on request, not as a dependency
    pub explicit: bool,
    pub required_by: Vec<String>,
    /// has an entry in the launcher
    pub app: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// what the user can think about removing: installed on request, or an application
    pub packages: Vec<Package>,
    /// dependencies nothing needs any more
    pub unused: Vec<Package>,
    pub cache_files: usize,
    pub cache_bytes: u64,
}

/// Without these the system does not boot, log in, connect or show this desktop.
const SYSTEM: &[&str] = &[
    "base", "btrfs-progs", "cage", "chwd", "efibootmgr", "foot", "fuzzel", "greetd", "greetd-regreet", "grub",
    "labwc", "mkinitcpio", "networkmanager", "pacman", "pipewire", "pipewire-pulse", "sudo", "waybar",
    "wireplumber", "xdg-terminal-exec", "xorg-xwayland",
];
const SYSTEM_PREFIXES: &[&str] = &["linux", "nvidia", "pivos-", "vulkan-"];
const SYSTEM_SUFFIXES: &[&str] = &["-keyring", "-mirrorlist", "-ucode"];

/// Why a package cannot be removed here, if it cannot.
pub fn blocked(p: &Package) -> Option<String> {
    let n = p.name.as_str();
    if SYSTEM.contains(&n)
        || SYSTEM_PREFIXES.iter().any(|s| n.starts_with(s))
        || SYSTEM_SUFFIXES.iter().any(|s| n.ends_with(s))
    {
        return Some("Part of the system".into());
    }
    if !p.required_by.is_empty() {
        return Some(format!("Needed by {}", p.required_by.join(", ")));
    }
    None
}

fn pacman(args: &[&str]) -> Result<std::process::Output, String> {
    Command::new("pacman").args(args).env("LC_ALL", "C").output().map_err(|e| format!("cannot run pacman: {e}"))
}

pub fn query() -> Result<State, String> {
    let out = pacman(&["-Qi"])?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let apps = app_packages();
    let mut all = parse_info(&String::from_utf8_lossy(&out.stdout));
    for p in &mut all {
        p.app = apps.contains(&p.name);
    }
    // exits with 1 and prints nothing when there are none
    let out = pacman(&["-Qdtq"])?;
    let names: HashSet<String> = String::from_utf8_lossy(&out.stdout).lines().map(str::to_string).collect();
    let unused = all.iter().filter(|p| names.contains(&p.name)).cloned().collect();
    let (cache_files, cache_bytes) = cache();
    all.retain(|p| p.explicit || p.app);
    Ok(State { packages: all, unused, cache_files, cache_bytes })
}

/// Output of `LC_ALL=C pacman -Qi`.
fn parse_info(text: &str) -> Vec<Package> {
    let mut v = Vec::new();
    for block in text.split("\n\n") {
        let get = |key: &str| {
            block.lines().find_map(|l| {
                let (k, val) = l.split_once(" : ")?;
                (k.trim_end() == key).then(|| val.trim())
            })
        };
        let Some(name) = get("Name") else { continue };
        let list = |key: &str| -> Vec<String> {
            get(key).filter(|v| *v != "None").map(|v| v.split_whitespace().map(str::to_string).collect()).unwrap_or_default()
        };
        v.push(Package {
            name: name.to_string(),
            description: get("Description").unwrap_or_default().to_string(),
            bytes: get("Installed Size").map_or(0, parse_size),
            explicit: get("Install Reason").is_some_and(|r| r.starts_with("Explicitly")),
            required_by: list("Required By"),
            app: false,
        });
    }
    v
}

/// "10.15 MiB" -> bytes
fn parse_size(s: &str) -> u64 {
    let Some((n, unit)) = s.split_once(' ') else { return 0 };
    let factor = match unit {
        "KiB" => 1024.0,
        "MiB" => 1024.0 * 1024.0,
        "GiB" => 1024.0 * 1024.0 * 1024.0,
        _ => 1.0,
    };
    (n.parse::<f64>().unwrap_or(0.0) * factor) as u64
}

pub fn size_text(bytes: u64) -> String {
    let mib = bytes as f64 / (1024.0 * 1024.0);
    if mib >= 1024.0 {
        format!("{:.1} GiB", mib / 1024.0)
    } else if mib >= 1.0 {
        format!("{mib:.1} MiB")
    } else {
        format!("{:.0} KiB", bytes as f64 / 1024.0)
    }
}

/// Packages that own a visible launcher entry.
fn app_packages() -> HashSet<String> {
    let files: Vec<PathBuf> = std::fs::read_dir("/usr/share/applications")
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "desktop"))
        .filter(|p| !std::fs::read_to_string(p).unwrap_or_default().lines().any(|l| l.trim() == "NoDisplay=true"))
        .collect();
    if files.is_empty() {
        return HashSet::new();
    }
    // files no package owns only add a line to stderr
    Command::new("pacman")
        .args(["-Qqo", "--"])
        .args(&files)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).lines().map(str::to_string).collect())
        .unwrap_or_default()
}

/// Number of packages in the cache and the size of everything there.
fn cache() -> (usize, u64) {
    let dirs = Command::new("pacman-conf").arg("CacheDir").output().map(|o| o.stdout).unwrap_or_default();
    let (mut files, mut bytes) = (0, 0);
    for dir in String::from_utf8_lossy(&dirs).lines() {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let Ok(m) = e.metadata() else { continue };
            if !m.is_file() {
                continue;
            }
            bytes += m.len();
            let name = e.file_name().to_string_lossy().into_owned();
            files += usize::from(name.contains(".pkg.tar") && !name.ends_with(".sig"));
        }
    }
    (files, bytes)
}

// ---- scripts for the terminal ----

/// Removes packages and the dependencies only they needed. Changed files in /etc stay
/// as .pacsave. None when a name is not a valid package name.
pub fn remove_script(names: &[String]) -> Option<String> {
    let valid = |n: &String| {
        !n.is_empty() && !n.starts_with(['-', '.']) && n.chars().all(|c| c.is_ascii_alphanumeric() || "@._+-".contains(c))
    };
    if names.is_empty() || !names.iter().all(valid) {
        return None;
    }
    Some(format!("sudo pacman -Rs -- {}", names.join(" ")))
}

/// Deletes cached packages that are not installed (other versions, removed packages).
pub const CLEAN_CACHE: &str = "sudo pacman -Sc";
/// Deletes every cached package.
pub const EMPTY_CACHE: &str = "sudo pacman -Scc";

/// Text for `pivos-settings packages`.
pub fn as_text(s: &State) -> String {
    let mut t = String::new();
    for p in &s.packages {
        let kind = if p.app { "app" } else { "package" };
        t += &format!("{kind:<8} {:<32} {:>10}  {}\n", p.name, size_text(p.bytes), blocked(p).unwrap_or_default());
    }
    for p in &s.unused {
        t += &format!("unused   {:<32} {:>10}\n", p.name, size_text(p.bytes));
    }
    t + &format!("cache    {} packages, {}\n", s.cache_files, size_text(s.cache_bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    const INFO: &str = "Installed From  : extra\nName            : foot\nDescription     : Terminal : fast\n\
Required By     : None\nInstalled Size  : 1.50 MiB\nInstall Reason  : Explicitly installed\n\n\
Name            : libx\nDescription     : A library\nOptional Deps   : a: text\n                  b: text\n\
Required By     : foo  bar\nInstalled Size  : 512.00 KiB\nInstall Reason  : Installed as a dependency for another package\n";

    #[test]
    fn parses_pacman_info() {
        let v = parse_info(INFO);
        assert_eq!(v.len(), 2);
        assert_eq!((v[0].name.as_str(), v[0].description.as_str()), ("foot", "Terminal : fast"));
        assert!(v[0].explicit && v[0].required_by.is_empty());
        assert_eq!(v[0].bytes, 1536 * 1024);
        assert!(!v[1].explicit);
        assert_eq!(v[1].required_by, ["foo", "bar"]);
        assert_eq!(v[1].bytes, 512 * 1024);
    }

    #[test]
    fn system_and_needed_packages_are_blocked() {
        let mut p = parse_info(INFO).remove(0);
        for n in ["labwc", "linux-cachyos", "amd-ucode", "pivos-settings", "archlinux-keyring"] {
            p.name = n.into();
            assert!(blocked(&p).is_some(), "{n}");
        }
        p.name = "firefox".into();
        assert_eq!(blocked(&p), None);
        p.required_by = vec!["x".into()];
        assert_eq!(blocked(&p).as_deref(), Some("Needed by x"));
    }

    #[test]
    fn remove_script_takes_only_package_names() {
        assert_eq!(remove_script(&["gtk4".into(), "libc++".into()]).as_deref(), Some("sudo pacman -Rs -- gtk4 libc++"));
        for bad in ["a;b", "-Rdd", "$(x)", "a b", ""] {
            assert_eq!(remove_script(&[bad.to_string()]), None, "{bad}");
        }
        assert_eq!(remove_script(&[]), None);
    }

    #[test]
    fn sizes() {
        assert_eq!(size_text(512 * 1024), "512 KiB");
        assert_eq!(size_text(3 * 1024 * 1024 * 1024), "3.0 GiB");
    }
}
