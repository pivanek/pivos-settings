//! Updates of this application: the running version, the newest release on GitHub, and
//! pacman to install it. The network is used only when the user asks.

use std::process::Command;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const LATEST: &str = "https://github.com/pivanek/pivos-settings/releases/latest";

/// The whole system, because Arch does not support updating single packages.
pub const UPDATE: &str = "sudo pacman -Syu";

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// pacman package with the [pivos] repository; the installed version
    Repo(String),
    /// pacman package, but [pivos] is not in pacman.conf
    NoRepo(String),
    /// built by hand (tools/install-user.sh)
    Unpackaged,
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
        _ => Source::Unpackaged,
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
    fn newer_versions() {
        assert!(newer("0.2.0", "0.1.9"));
        assert!(newer("0.10.0", "0.9.0"));
        assert!(!newer("0.1.0", "0.1.0-1"));
        assert!(!newer("0.1.0", "0.2.0"));
    }
}
