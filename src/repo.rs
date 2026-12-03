//! PivOS's own apps: the packages of the [pivos] pacman repository. The list comes from
//! the repository's database (pivos.db), downloaded without root into ~/.cache, so it
//! also works before [pivos] is in /etc/pacman.conf. Changes run pacman with sudo in a
//! terminal, where pacman lists what it will do and asks.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;

/// Where the repository is published now: the releases of PivOS, made from the releases
/// of all PivOS apps.
const NEW_SERVER: &str = "https://github.com/pivanek/PivOS/releases/download/repo";
/// The first home, in the releases of pivos-settings: only that app, and no longer updated.
/// Systems installed before the move still have it in pacman.conf.
const OLD_SERVER: &str = "https://github.com/pivanek/pivos-settings/releases/download/repo";
/// Tried in order when pacman.conf has no [pivos].
const DEFAULT_SERVERS: &[&str] = &[NEW_SERVER, OLD_SERVER];
/// The whole system: Arch does not support updating or installing against an old system.
const SYSTEM: &str = "sudo pacman -Syu";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct App {
    pub name: String,
    /// newest version in the repository
    pub version: String,
    pub description: String,
    pub url: String,
    /// installed size in bytes
    pub bytes: u64,
    /// package file name on the server
    pub filename: String,
    pub sha256: String,
    /// installed version, if any
    pub installed: Option<String>,
    /// not installed with pacman, but a program of that name is in the PATH (e.g. a build
    /// of the app's own checkout in ~/.local/bin)
    pub elsewhere: Option<String>,
}

impl App {
    pub fn has_update(&self) -> bool {
        self.installed.as_deref().is_some_and(|v| crate::update::newer(&self.version, v))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub apps: Vec<App>,
    /// [pivos] is in /etc/pacman.conf
    pub configured: bool,
    /// the server the list came from (empty: pacman's own copy of the database)
    pub server: String,
    /// seconds since the list was downloaded
    pub age: Option<u64>,
    /// pacman.conf has only the old address of [pivos], the list came from the new one
    pub moved: bool,
}

impl State {
    pub fn updates(&self) -> Vec<&App> {
        self.apps.iter().filter(|a| a.has_update()).collect()
    }

    /// pacman itself can install what this list shows
    pub fn pacman_knows(&self) -> bool {
        self.configured && !self.moved
    }
}

fn out(program: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(program).args(args).env("LC_ALL", "C").output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

pub fn configured() -> bool {
    out("pacman-conf", &["--repo-list"]).is_some_and(|t| t.lines().any(|r| r == "pivos"))
}

/// Only https URLs made of plain characters: they go into a shell command.
fn safe_url(u: &str) -> bool {
    u.starts_with("https://") && u.chars().all(|c| c.is_ascii_alphanumeric() || "/:._-~%".contains(c))
}

/// Package names and file names from the database go into a shell command too.
fn safe_name(n: &str) -> bool {
    !n.is_empty() && !n.starts_with(['-', '.']) && n.chars().all(|c| c.is_ascii_alphanumeric() || "@._+-:".contains(c))
}

/// Servers of [pivos] in pacman.conf, with $repo and $arch filled in.
fn conf_servers() -> Vec<String> {
    out("pacman-conf", &["--repo", "pivos", "Server"])
        .unwrap_or_default()
        .lines()
        .map(|l| l.trim().replace("$repo", "pivos").replace("$arch", "x86_64"))
        .filter(|l| safe_url(l))
        .collect()
}

/// Where to download the list from: pacman.conf's servers, the new address first when
/// it has only the old one; the defaults when it has none.
fn servers(conf: &[String]) -> Vec<String> {
    if conf.is_empty() {
        return DEFAULT_SERVERS.iter().map(|s| s.to_string()).collect();
    }
    let mut v = conf.to_vec();
    if v.iter().any(|s| s == OLD_SERVER) && !v.iter().any(|s| s == NEW_SERVER) {
        v.insert(0, NEW_SERVER.to_string());
    }
    v
}

/// The full path of `name` in the PATH, if it is there.
fn in_path(name: &str) -> Option<String> {
    use std::os::unix::fs::PermissionsExt;
    std::env::var("PATH").ok()?.split(':').filter(|d| !d.is_empty()).find_map(|d| {
        let p = std::path::Path::new(d).join(name);
        let m = std::fs::metadata(&p).ok()?;
        (m.is_file() && m.permissions().mode() & 0o111 != 0).then(|| p.to_string_lossy().into_owned())
    })
}

fn cache_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".cache"));
    base.join("pivos-settings")
}

/// Contents of the database's desc files (one after another), as bsdtar writes them.
fn parse_db(text: &str) -> Vec<App> {
    let mut apps = Vec::new();
    let mut cur: Option<App> = None;
    let mut key = "";
    for line in text.lines() {
        if line.len() > 2 && line.starts_with('%') && line.ends_with('%') {
            key = &line[1..line.len() - 1];
            // every desc starts with its file name
            if key == "FILENAME" {
                apps.extend(cur.take());
                cur = Some(App::default());
            }
            continue;
        }
        if line.is_empty() {
            key = "";
            continue;
        }
        let Some(a) = cur.as_mut() else { continue };
        let first = |s: &mut String| {
            if s.is_empty() {
                *s = line.to_string();
            }
        };
        match key {
            "FILENAME" => first(&mut a.filename),
            "NAME" => first(&mut a.name),
            "VERSION" => first(&mut a.version),
            "DESC" => first(&mut a.description),
            "URL" => first(&mut a.url),
            "SHA256SUM" => first(&mut a.sha256),
            "ISIZE" => a.bytes = line.parse().unwrap_or(0),
            _ => {}
        }
    }
    apps.extend(cur);
    apps.retain(|a| safe_name(&a.name) && safe_name(&a.filename) && !a.version.is_empty());
    apps.sort_by(|a, b| a.name.cmp(&b.name));
    apps
}

fn read_db(path: &std::path::Path) -> Option<Vec<App>> {
    let text = out("bsdtar", &["-xOf", path.to_str()?])?;
    Some(parse_db(&text))
}

/// Installed versions of `names`.
fn installed(names: &[&str]) -> HashMap<String, String> {
    if names.is_empty() {
        return HashMap::new();
    }
    // not installed ones only add a line to stderr (and exit 1)
    let o = Command::new("pacman").arg("-Q").args(names).env("LC_ALL", "C").output();
    o.map(|o| {
        String::from_utf8_lossy(&o.stdout)
            .lines()
            .filter_map(|l| l.split_once(' ').map(|(n, v)| (n.to_string(), v.to_string())))
            .collect()
    })
    .unwrap_or_default()
}

fn finish(mut apps: Vec<App>, server: String, age: Option<u64>) -> State {
    let names: Vec<&str> = apps.iter().map(|a| a.name.as_str()).collect();
    let have = installed(&names);
    for a in &mut apps {
        a.installed = have.get(&a.name).cloned();
        if a.installed.is_none() {
            a.elsewhere = in_path(&a.name);
        }
    }
    let configured = configured();
    let conf = conf_servers();
    let moved = configured && server == NEW_SERVER && !conf.iter().any(|s| s == NEW_SERVER);
    State { apps, configured, server, age, moved }
}

/// The list without the network: the last download, or pacman's copy of the database.
pub fn cached() -> Option<State> {
    let file = cache_dir().join("pivos.db");
    let age = std::fs::metadata(&file).ok()?.modified().ok()?.elapsed().ok().map(|d| d.as_secs());
    let server = std::fs::read_to_string(cache_dir().join("pivos.server")).unwrap_or_default();
    match read_db(&file) {
        Some(apps) if !apps.is_empty() => Some(finish(apps, server.trim().to_string(), age)),
        _ => {
            let apps = read_db(std::path::Path::new("/var/lib/pacman/sync/pivos.db"))?;
            Some(finish(apps, String::new(), None))
        }
    }
}

/// Downloads the newest list.
pub fn fetch() -> Result<State, String> {
    let dir = cache_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let tmp = dir.join("pivos.db.part");
    let tmp_s = tmp.to_string_lossy().into_owned();
    for server in servers(&conf_servers()) {
        let url = format!("{server}/pivos.db");
        let ok = out("curl", &["-sfL", "--max-time", "20", "-o", &tmp_s, &url]).is_some();
        let apps = if ok { read_db(&tmp) } else { None };
        if let Some(apps) = apps.filter(|a| !a.is_empty()) {
            let _ = std::fs::rename(&tmp, dir.join("pivos.db"));
            let _ = std::fs::write(dir.join("pivos.server"), &server);
            return Ok(finish(apps, server, Some(0)));
        }
    }
    let _ = std::fs::remove_file(&tmp);
    Err("The PivOS repository is not reachable (no internet, or GitHub is down)".into())
}

fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// Installs or updates `apps`. With [pivos] in pacman.conf it is pacman's normal way;
/// without it the packages are downloaded from `server`, checked against the database's
/// checksums and installed from the files (pacman takes unsigned packages only so).
/// The rest of the system is updated first either way. None when there is no safe way.
pub fn install_script(apps: &[&App], configured: bool, server: &str) -> Option<String> {
    if apps.is_empty() || !apps.iter().all(|a| safe_name(&a.name) && safe_name(&a.filename)) {
        return None;
    }
    if configured {
        let names: Vec<&str> = apps.iter().map(|a| a.name.as_str()).collect();
        return Some(format!("{SYSTEM} --needed -- {}", names.join(" ")));
    }
    if !safe_url(server) || !apps.iter().all(|a| a.sha256.len() == 64 && a.sha256.chars().all(|c| c.is_ascii_hexdigit())) {
        return None;
    }
    let mut s = String::from("d=$(mktemp -d) && cd \"$d\"");
    for a in apps {
        s += &format!(" && curl -fL -o {f} {u} && echo '{sum}  {f}' | sha256sum -c -", f = quote(&a.filename), u = quote(&format!("{server}/{}", a.filename)), sum = a.sha256);
    }
    let files: Vec<String> = apps.iter().map(|a| quote(&a.filename)).collect();
    Some(format!("{s} && {SYSTEM} && sudo pacman -U -- {}", files.join(" ")))
}

pub fn remove_script(app: &App) -> Option<String> {
    crate::packages::remove_script(std::slice::from_ref(&app.name))
}

/// Changes the old address of [pivos] in /etc/pacman.conf to the new one.
pub fn move_script() -> String {
    format!("sudo sed -i 's#^Server *= *{OLD_SERVER}/*$#Server = {NEW_SERVER}#' /etc/pacman.conf && {SYSTEM}")
}

/// Adds [pivos] to /etc/pacman.conf (not signed yet, like on the PivOS ISO) and updates
/// the system, so pacman knows the repository from then on.
pub fn setup_script(server: &str) -> String {
    let server = if safe_url(server) { server } else { DEFAULT_SERVERS[0] };
    format!(
        "grep -q '^\\[pivos\\]' /etc/pacman.conf || printf '\\n[pivos]\\n# PivOS packages. Not signed yet.\\nSigLevel = Optional TrustAll\\nServer = %s\\n' {} | sudo tee -a /etc/pacman.conf >/dev/null && {SYSTEM}",
        quote(server)
    )
}

/// Text for `pivos-settings pivos-apps`.
pub fn as_text(s: &State) -> String {
    let mut t = String::new();
    for a in &s.apps {
        let state = match &a.installed {
            None => match &a.elsewhere {
                Some(p) => format!("not a package, but {p} is there"),
                None => "not installed".to_string(),
            },
            Some(v) if a.has_update() => format!("installed {v}, update available"),
            Some(v) => format!("installed {v}"),
        };
        t += &format!("{:<20} {:<12} {}\n", a.name, a.version, state);
    }
    let from = if s.server.is_empty() { "pacman's database" } else { &s.server };
    let conf = match (s.configured, s.moved) {
        (false, _) => "no",
        (true, true) => "yes, the old address",
        (true, false) => "yes",
    };
    t + &format!("repository in pacman.conf: {conf}; list from {from}\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const DB: &str = "%FILENAME%\npivos-shot-0.1.0-1-x86_64.pkg.tar.zst\n\n%NAME%\npivos-shot\n\n%VERSION%\n0.1.0-1\n\n\
%DESC%\nScreenshots\n\n%ISIZE%\n2048\n\n%SHA256SUM%\n0000000000000000000000000000000000000000000000000000000000000000\n\n\
%DEPENDS%\ngrim\nwl-clipboard\n\n\
%FILENAME%\npivos-settings-0.1.1-1-x86_64.pkg.tar.zst\n\n%NAME%\npivos-settings\n\n%VERSION%\n0.1.1-1\n\n%DESC%\nSettings\n\n\
%FILENAME%\nbad;rm-1-1-x86_64.pkg.tar.zst\n\n%NAME%\nbad;rm\n\n%VERSION%\n1-1\n";

    #[test]
    fn parses_the_database() {
        let apps = parse_db(DB);
        let names: Vec<&str> = apps.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["pivos-settings", "pivos-shot"]);
        assert_eq!(apps[1].version, "0.1.0-1");
        assert_eq!(apps[1].description, "Screenshots");
        assert_eq!(apps[1].bytes, 2048);
        assert_eq!(apps[1].filename, "pivos-shot-0.1.0-1-x86_64.pkg.tar.zst");
    }

    #[test]
    fn new_address_is_tried_first() {
        let old = vec![OLD_SERVER.to_string()];
        assert_eq!(servers(&old), [NEW_SERVER, OLD_SERVER]);
        let mirror = vec!["https://m.org/r".to_string()];
        assert_eq!(servers(&mirror), mirror);
        assert_eq!(servers(&[]), DEFAULT_SERVERS);
    }

    #[test]
    fn scripts() {
        let apps = parse_db(DB);
        let shot = &apps[1];
        assert_eq!(install_script(&[shot], true, "").as_deref(), Some("sudo pacman -Syu --needed -- pivos-shot"));
        let s = install_script(&[shot], false, "https://x.org/repo").unwrap();
        assert!(s.contains("curl -fL -o 'pivos-shot-0.1.0-1-x86_64.pkg.tar.zst' 'https://x.org/repo/pivos-shot-0.1.0-1-x86_64.pkg.tar.zst'"), "{s}");
        assert!(s.contains("| sha256sum -c - && sudo pacman -Syu && sudo pacman -U -- 'pivos-shot-"), "{s}");
        // no checksum, or a server that is not a plain https URL: no script
        assert_eq!(install_script(&[&apps[0]], false, "https://x.org/repo"), None);
        assert_eq!(install_script(&[shot], false, "https://x.org/$(id)"), None);
        assert_eq!(install_script(&[], true, ""), None);
        assert!(move_script().starts_with("sudo sed -i 's#^Server *= *https://github.com/pivanek/pivos-settings/releases/download/repo/*$#Server = https://github.com/pivanek/PivOS/releases/download/repo#' /etc/pacman.conf"));
        assert!(setup_script("https://x.org/repo").contains("Server = %s\\n' 'https://x.org/repo' | sudo tee -a"));
    }
}
