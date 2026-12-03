//! Updates of this application: the running version, the newest release on GitHub, and
//! pacman to install it. The network is used only when the user asks.

use std::path::Path;
use std::process::Command;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const LATEST: &str = "https://github.com/pivanek/pivos-settings/releases/latest";

const DOWNLOADS: &str = "https://github.com/pivanek/pivos-settings/releases/download";
/// The whole system, because Arch does not support updating single packages.
const SYSTEM: &str = "sudo pacman -Syu";
/// Set by tools/install-user.sh: the checkout this binary was built from.
const CHECKOUT: Option<&str> = option_env!("PIVOS_SETTINGS_CHECKOUT");

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// pacman package with the [pivos] repository; the installed version
    Repo(String),
    /// pacman package, but [pivos] is not in pacman.conf
    NoRepo(String),
    /// installed for this user by tools/install-user.sh from this checkout
    Checkout(String),
    /// built by hand, the sources are gone or unknown
    Unknown,
}

fn out(program: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(program).args(args).env("LC_ALL", "C").output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

/// How the running binary got here and what is installed.
pub fn source() -> Source {
    let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    // "/usr/bin/pivos-settings (deleted)" after an update replaced the running file
    let packaged = exe.starts_with("/usr/bin/pivos-settings");
    let version = out("pacman", &["-Q", "pivos-settings"])
        .and_then(|t| t.split_whitespace().nth(1).map(str::to_string));
    match version {
        Some(v) if packaged => {
            let repos = out("pacman-conf", &["--repo-list"]).unwrap_or_default();
            if repos.lines().any(|r| r == "pivos") { Source::Repo(v) } else { Source::NoRepo(v) }
        }
        _ => match CHECKOUT {
            Some(dir) if Path::new(dir).join("tools/install-user.sh").is_file() => Source::Checkout(dir.to_string()),
            _ => Source::Unknown,
        },
    }
}

/// Was the running binary replaced on disk by another one?
pub fn replaced() -> bool {
    std::fs::read_link("/proc/self/exe")
        .ok()
        .and_then(|p| p.to_str()?.strip_suffix(" (deleted)").map(|p| Path::new(p).is_file()))
        .unwrap_or(false)
}

/// Shell script for the terminal that installs `version`; None when there is no way to.
pub fn script(source: &Source, version: &str) -> Option<String> {
    match source {
        Source::Repo(_) => Some(SYSTEM.to_string()),
        Source::NoRepo(_) => {
            // downloaded first: pacman takes unsigned packages only from local files
            let file = format!("pivos-settings-{version}-1-x86_64.pkg.tar.zst");
            Some(format!(
                "d=$(mktemp -d) && curl -fL -o \"$d/{file}\" {DOWNLOADS}/v{version}/{file} && {SYSTEM} && sudo pacman -U \"$d/{file}\""
            ))
        }
        Source::Checkout(dir) => {
            let dir = format!("'{}'", dir.replace('\'', r"'\''"));
            // cargo of rustup may be missing in the PATH of the session
            Some(format!("PATH=\"$PATH:$HOME/.cargo/bin\"; git -C {dir} pull --ff-only && {dir}/tools/install-user.sh"))
        }
        Source::Unknown => None,
    }
}

/// "https://github.com/…/releases/tag/v0.2.0" -> "0.2.0"
fn version_in(url: &str) -> Option<String> {
    let tag = url.trim().rsplit_once("/releases/tag/v")?.1;
    (!tag.is_empty() && tag.chars().all(|c| c.is_ascii_alphanumeric() || "._".contains(c))).then(|| tag.to_string())
}

/// Version of the newest release (GitHub redirects "latest" to its tag).
pub fn latest() -> Result<String, String> {
    let url = out("curl", &["-sfIL", "--max-time", "15", "-o", "/dev/null", "-w", "%{url_effective}", LATEST])
        .ok_or("GitHub is not reachable, or nothing is published yet")?;
    version_in(&url).ok_or_else(|| "no published version".to_string())
}

/// Is `a` newer than `b`? (pacman's own comparison; a missing package release is ignored)
pub fn newer(a: &str, b: &str) -> bool {
    out("vercmp", &[a, b]).and_then(|r| r.parse::<i32>().ok()).is_some_and(|r| r > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comes_from_the_release_url() {
        assert_eq!(version_in("https://github.com/a/b/releases/tag/v0.2.0\n").as_deref(), Some("0.2.0"));
        assert_eq!(version_in("https://github.com/a/b/releases"), None);
        assert_eq!(version_in("https://github.com/a/b/releases/tag/v1;rm"), None);
    }

    #[test]
    fn scripts_per_source() {
        assert_eq!(script(&Source::Repo("0.1.0-1".into()), "0.2.0").as_deref(), Some("sudo pacman -Syu"));
        let s = script(&Source::NoRepo("0.1.0-1".into()), "0.2.0").unwrap();
        assert!(s.contains("/v0.2.0/pivos-settings-0.2.0-1-x86_64.pkg.tar.zst && sudo pacman -Syu && sudo pacman -U"));
        let s = script(&Source::Checkout("/a b/it's".into()), "0.2.0").unwrap();
        assert!(s.contains(r"git -C '/a b/it'\''s' pull --ff-only && '/a b/it'\''s'/tools/install-user.sh"), "{s}");
        assert_eq!(script(&Source::Unknown, "0.2.0"), None);
    }

    #[test]
    fn newer_versions() {
        assert!(newer("0.2.0", "0.1.9"));
        assert!(newer("0.10.0", "0.9.0"));
        assert!(!newer("0.1.0", "0.1.0-1"));
        assert!(!newer("0.1.0", "0.2.0"));
    }
}
