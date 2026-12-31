//! Caches for the Storage page: each one with its size and its own way to clean it,
//! never one "clean all". Only caches of what is installed are listed.
//!
//! Finding them only reads. Cleaning a folder of the user deletes exactly the paths
//! found, after checking each is inside an allowed folder (home, Steam libraries);
//! cleaning what root owns goes through a terminal with sudo, like the other root
//! actions.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::storage::{self, Progress};

/// How a cache is cleaned.
#[derive(Debug, Clone, PartialEq)]
pub enum Clean {
    /// delete these files and folders (each with everything under it), as the user
    Delete(Vec<PathBuf>),
    /// a script for a terminal (root)
    Terminal(String),
    /// the pacman cache: keep the newest version of each package, or delete all
    Pacman { keep_newest: String, all: String },
    /// delete the items the user picks (Rust build folders); same order as `items`
    Pick(Vec<PathBuf>),
    /// remove these packages through pacman in a terminal
    Packages(Vec<String>),
    /// run this program as the user (go clean)
    Command(Vec<String>),
}

/// A cache row.
#[derive(Debug, Clone, PartialEq)]
pub struct Cache {
    pub id: &'static str,
    pub title: String,
    /// what it is and where it is
    pub about: String,
    /// space it takes; None when it cannot be read (Docker without its service)
    pub bytes: Option<u64>,
    /// listed under the row: largest subfolders, packages, build folders, games
    pub items: Vec<(String, u64)>,
    pub clean: Clean,
    /// what the confirmation says goes, and whether it comes back
    pub confirm: String,
    /// why it cannot be cleaned now ("Close Firefox first")
    pub blocked: Option<String>,
}

impl Cache {
    /// Whether there is something to clean.
    pub fn is_empty(&self) -> bool {
        self.bytes == Some(0)
            || match &self.clean {
                Clean::Delete(p) | Clean::Pick(p) => p.is_empty(),
                Clean::Packages(n) => n.is_empty(),
                _ => false,
            }
    }
}

/// What the search for caches needs to know about the system: its folders, which
/// programs are installed and which run. Tests give their own.
pub struct Env<'a> {
    pub home: PathBuf,
    /// $XDG_CACHE_HOME or ~/.cache
    pub cache: PathBuf,
    /// $CARGO_HOME or ~/.cargo
    pub cargo: PathBuf,
    /// /var/cache/pacman/pkg (pacman's CacheDir)
    pub pacman_cache: PathBuf,
    pub journal: PathBuf,
    pub coredump: PathBuf,
    /// whether a program is installed (in /usr/bin)
    pub has: &'a dyn Fn(&str) -> bool,
    /// whether a process with this name runs
    pub running: &'a dyn Fn(&str) -> bool,
    /// orphaned packages: names and sizes (`pacman -Qdtq`)
    pub orphans: &'a dyn Fn() -> Vec<(String, u64)>,
    /// reclaimable bytes of Docker (`docker system df`), None when it cannot be asked
    pub docker: &'a dyn Fn() -> Option<u64>,
}

/// Folders of ~/.cache that have their own row; the rest of ~/.cache is one more row.
const OWN_ROWS: &[&str] = &["paru", "yay", "thumbnails", "mozilla", "chromium", "pip", "go-build"];

/// The caches of this system, in the order of the page. Rows of things that are not
/// installed are left out.
pub fn find(env: &Env, progress: &Progress) -> Result<Vec<Cache>, String> {
    let size = |p: &Path| storage::size(p, progress);
    let sizes = |paths: &[PathBuf]| -> Result<u64, String> { paths.iter().map(|p| size(p)).sum() };
    let mut v = Vec::new();

    // ---- packages ----
    if env.pacman_cache.is_dir() {
        let keep_newest = if (env.has)("paccache") {
            "sudo paccache -rk1".to_string()
        } else {
            // without pacman-contrib: drops the versions that are not installed
            "sudo pacman -Sc".to_string()
        };
        v.push(Cache {
            id: "pacman",
            title: "Package cache".into(),
            about: format!("Downloaded packages, {}", env.pacman_cache.display()),
            bytes: Some(size(&env.pacman_cache)?),
            items: Vec::new(),
            clean: Clean::Pacman { keep_newest, all: "sudo pacman -Scc".into() },
            confirm: "Deletes downloaded packages. Keeping the installed versions lets you reinstall without \
                      downloading; deleting all of them means a reinstall downloads them again."
                .into(),
            blocked: None,
        });
    }
    let orphans = (env.orphans)();
    if (env.has)("pacman") {
        let bytes = orphans.iter().map(|(_, b)| b).sum();
        v.push(Cache {
            id: "orphans",
            title: "Unused packages".into(),
            about: "Installed as dependencies of something that is gone (pacman -Qdtq)".into(),
            bytes: Some(bytes),
            items: orphans.clone(),
            clean: Clean::Packages(orphans.iter().map(|(n, _)| n.clone()).collect()),
            confirm: "Removes these packages in a terminal, where pacman shows what goes and asks again. \
                      They can be installed again later."
                .into(),
            blocked: None,
        });
    }
    for helper in ["paru", "yay"] {
        let dir = env.cache.join(helper);
        if dir.is_dir() {
            let paths = children(&dir);
            v.push(Cache {
                id: if helper == "paru" { "paru" } else { "yay" },
                title: format!("AUR builds ({helper})"),
                about: format!("Sources and builds of AUR packages, {}", dir.display()),
                bytes: Some(sizes(&paths)?),
                items: largest(&paths, progress, 5)?,
                clean: Clean::Delete(paths),
                confirm: format!(
                    "Deletes what {helper} downloaded and built. Updating an AUR package downloads and builds it again."
                ),
                blocked: None,
            });
        }
    }

    // ---- system logs ----
    if env.journal.is_dir() {
        v.push(Cache {
            id: "journal",
            title: "System log (journal)".into(),
            about: format!("Logs of the system and its services, {}", env.journal.display()),
            bytes: Some(size(&env.journal)?),
            items: Vec::new(),
            clean: Clean::Terminal("sudo journalctl --vacuum-size=100M".into()),
            confirm: "Deletes the oldest logs until 100 MB are left. Deleted logs do not come back; the \
                      newest stay."
                .into(),
            blocked: None,
        });
    }
    if env.coredump.is_dir() {
        v.push(Cache {
            id: "coredump",
            title: "Crash dumps".into(),
            about: format!("Memory of programs that crashed, {}", env.coredump.display()),
            bytes: Some(size(&env.coredump)?),
            items: Vec::new(),
            clean: Clean::Terminal(format!(
                "sudo find {} -mindepth 1 -type f -delete",
                crate::command::quote(&env.coredump.to_string_lossy())
            )),
            confirm: "Deletes the crash dumps. They are only needed to find out why a program crashed; \
                      they do not come back."
                .into(),
            blocked: None,
        });
    }

    // ---- files ----
    let trash = env.home.join(".local/share/Trash");
    if trash.is_dir() {
        let paths: Vec<PathBuf> = ["files", "info", "expunged"].iter().flat_map(|d| children(&trash.join(d))).collect();
        v.push(Cache {
            id: "trash",
            title: "Trash".into(),
            about: format!("Files you deleted in a file manager, {}", trash.display()),
            bytes: Some(sizes(&paths)?),
            items: Vec::new(),
            clean: Clean::Delete(paths),
            confirm: "Empties the Trash. The files are deleted for good and cannot be restored.".into(),
            blocked: None,
        });
    }
    let thumbs = env.cache.join("thumbnails");
    if thumbs.is_dir() {
        let paths = children(&thumbs);
        v.push(Cache {
            id: "thumbnails",
            title: "Thumbnails".into(),
            about: format!("Small previews of pictures and videos, {}", thumbs.display()),
            bytes: Some(sizes(&paths)?),
            items: Vec::new(),
            clean: Clean::Delete(paths),
            confirm: "Deletes the previews. File managers make them again when a folder is opened.".into(),
            blocked: None,
        });
    }

    // ---- browsers: only while closed ----
    for (id, title, dir, process) in [
        ("firefox", "Firefox cache", env.cache.join("mozilla"), "firefox"),
        ("chromium", "Chromium cache", env.cache.join("chromium"), "chromium"),
    ] {
        if dir.is_dir() && (env.has)(process) {
            let paths = children(&dir);
            let name = title.trim_end_matches(" cache");
            v.push(Cache {
                id,
                title: title.into(),
                about: format!("Web pages and pictures the browser keeps, {}", dir.display()),
                bytes: Some(sizes(&paths)?),
                items: Vec::new(),
                clean: Clean::Delete(paths),
                confirm: format!(
                    "Deletes the cache of {name}. Bookmarks, history, passwords and logins stay; pages load \
                     slower once while the cache fills again."
                ),
                blocked: (env.running)(process).then(|| format!("Close {name} first")),
            });
        }
    }

    // ---- games ----
    if let Some(c) = steam_shaders(env, progress)? {
        v.push(c);
    }

    // ---- development ----
    let registry: Vec<PathBuf> =
        ["registry/cache", "registry/src"].iter().map(|d| env.cargo.join(d)).filter(|p| p.is_dir()).collect();
    if !registry.is_empty() {
        v.push(Cache {
            id: "cargo",
            title: "Cargo downloads".into(),
            about: format!("Downloaded Rust crates, {}", env.cargo.join("registry").display()),
            bytes: Some(sizes(&registry)?),
            items: Vec::new(),
            clean: Clean::Delete(registry),
            confirm: "Deletes the downloaded crates. Cargo downloads what a project needs on its next build.".into(),
            blocked: None,
        });
    }
    if (env.has)("cargo") {
        let targets = rust_targets(&env.home, progress)?;
        v.push(Cache {
            id: "rust-target",
            title: "Rust build folders".into(),
            about: "target/ folders of Rust projects in your home folder".into(),
            bytes: Some(targets.iter().map(|(_, _, b)| b).sum()),
            items: targets.iter().map(|(name, _, b)| (name.clone(), *b)).collect(),
            clean: Clean::Pick(targets.into_iter().map(|(_, p, _)| p).collect()),
            confirm: "Deletes the build folders you pick. Cargo builds those projects from scratch next \
                      time, which takes a while."
                .into(),
            blocked: None,
        });
    }
    let npm = env.home.join(".npm/_cacache");
    if npm.is_dir() {
        v.push(Cache {
            id: "npm",
            title: "npm cache".into(),
            about: format!("Downloaded JavaScript packages, {}", npm.display()),
            bytes: Some(size(&npm)?),
            items: Vec::new(),
            clean: Clean::Delete(vec![npm]),
            confirm: "Deletes the npm download cache. npm downloads packages again when they are installed.".into(),
            blocked: None,
        });
    }
    let pip = env.cache.join("pip");
    if pip.is_dir() {
        let paths = children(&pip);
        v.push(Cache {
            id: "pip",
            title: "pip cache".into(),
            about: format!("Downloaded Python packages, {}", pip.display()),
            bytes: Some(sizes(&paths)?),
            items: Vec::new(),
            clean: Clean::Delete(paths),
            confirm: "Deletes the pip download cache. pip downloads packages again when they are installed.".into(),
            blocked: None,
        });
    }
    if (env.has)("go") {
        // the module cache is read-only on purpose: `go clean` removes it properly
        let dirs: Vec<PathBuf> =
            [env.cache.join("go-build"), env.home.join("go/pkg/mod")].into_iter().filter(|p| p.is_dir()).collect();
        if !dirs.is_empty() {
            v.push(Cache {
                id: "go",
                title: "Go caches".into(),
                about: "Build cache and downloaded modules (go clean -cache -modcache)".into(),
                bytes: Some(sizes(&dirs)?),
                items: Vec::new(),
                clean: Clean::Command(["go", "clean", "-cache", "-modcache"].map(String::from).to_vec()),
                confirm: "Deletes Go's build cache and downloaded modules. They come back on the next build.".into(),
                blocked: None,
            });
        }
    }
    if (env.has)("docker") {
        let bytes = (env.docker)();
        v.push(Cache {
            id: "docker",
            title: "Docker".into(),
            about: if bytes.is_some() {
                "Unused images, stopped containers, networks and build cache".into()
            } else {
                "Unused images and stopped containers (size unknown: is the Docker service running?)".into()
            },
            bytes,
            items: Vec::new(),
            clean: Clean::Terminal(
                "if docker info >/dev/null 2>&1; then docker system prune; else sudo docker system prune; fi".into(),
            ),
            confirm: "Runs docker system prune in a terminal: stopped containers, unused networks, dangling \
                      images and the build cache go (Docker asks again). Images are downloaded again when needed."
                .into(),
            blocked: None,
        });
    }

    // ---- the rest of ~/.cache ----
    if env.cache.is_dir() {
        let paths: Vec<PathBuf> = children(&env.cache)
            .into_iter()
            .filter(|p| p.file_name().is_none_or(|n| !OWN_ROWS.contains(&n.to_string_lossy().as_ref())))
            .collect();
        v.push(Cache {
            id: "cache",
            title: "Other caches".into(),
            about: format!("The rest of {}", env.cache.display()),
            bytes: Some(sizes(&paths)?),
            items: largest(&paths, progress, 5)?,
            clean: Clean::Delete(paths),
            confirm: "Deletes the other caches of your programs. They make them again; a program that is \
                      running may need a restart."
                .into(),
            blocked: None,
        });
    }
    Ok(v)
}

/// The entries of `dir` (empty when it cannot be read).
fn children(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    v.sort();
    v
}

/// The `n` biggest of `paths` by name, biggest first.
fn largest(paths: &[PathBuf], progress: &Progress, n: usize) -> Result<Vec<(String, u64)>, String> {
    let mut v = Vec::new();
    for p in paths {
        let name = p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned());
        v.push((name, storage::size(p, progress)?));
    }
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    v.retain(|(_, b)| *b > 0);
    v.truncate(n);
    Ok(v)
}

// ---- Steam ----

/// Steam libraries from libraryfolders.vdf: the values of "path".
pub fn steam_libraries(vdf: &str) -> Vec<PathBuf> {
    vdf.lines()
        .filter_map(|l| {
            let mut q = l.split('"').skip(1).step_by(2);
            (q.next()? == "path").then(|| q.next().map(|p| PathBuf::from(p.replace("\\\\", "\\"))))?
        })
        .collect()
}

/// App ids of the games installed in `libraries` (their appmanifest_ID.acf files).
fn installed_games(libraries: &[PathBuf]) -> HashSet<u64> {
    libraries
        .iter()
        .flat_map(|l| children(&l.join("steamapps")))
        .filter_map(|p| {
            let name = p.file_name()?.to_string_lossy().into_owned();
            name.strip_prefix("appmanifest_")?.strip_suffix(".acf")?.parse().ok()
        })
        .collect()
}

/// Shader caches of games that are not installed any more. Non-Steam games (ids from
/// 2^31) cannot be checked and stay. Not offered while Steam runs, or while a library
/// is missing (an unmounted disk: its games would look uninstalled).
fn steam_shaders(env: &Env, progress: &Progress) -> Result<Option<Cache>, String> {
    let root = env.home.join(".local/share/Steam");
    let Ok(vdf) = std::fs::read_to_string(root.join("steamapps/libraryfolders.vdf")) else { return Ok(None) };
    let mut libraries = steam_libraries(&vdf);
    if !libraries.contains(&root) {
        libraries.push(root.clone());
    }
    let missing: Vec<&PathBuf> = libraries.iter().filter(|l| !l.join("steamapps").is_dir()).collect();
    let installed = installed_games(&libraries);
    let (mut items, mut paths) = (Vec::new(), Vec::new());
    for lib in &libraries {
        for p in children(&lib.join("steamapps/shadercache")) {
            let Some(id) = p.file_name().and_then(|n| n.to_str()?.parse::<u64>().ok()) else { continue };
            if id >= 1 << 31 || installed.contains(&id) {
                continue;
            }
            items.push((format!("app {id}"), storage::size(&p, progress)?));
            paths.push(p);
        }
    }
    // biggest first, the paths in the same order
    let mut both: Vec<((String, u64), PathBuf)> = items.into_iter().zip(paths).collect();
    both.sort_by(|a, b| b.0 .1.cmp(&a.0 .1).then_with(|| a.0 .0.cmp(&b.0 .0)));
    let (items, paths): (Vec<_>, Vec<_>) = both.into_iter().unzip();
    let blocked = if (env.running)("steam") {
        Some("Close Steam first".to_string())
    } else if !missing.is_empty() {
        let list: Vec<String> = missing.iter().map(|p| p.display().to_string()).collect();
        Some(format!("A Steam library is not there ({}): cannot tell which games are installed", list.join(", ")))
    } else {
        None
    };
    Ok(Some(Cache {
        id: "steam",
        title: "Steam shader cache".into(),
        about: "Compiled shaders of games that are not installed any more".into(),
        bytes: Some(items.iter().map(|(_, b)| b).sum()),
        items,
        clean: Clean::Delete(paths),
        confirm: "Deletes the shader caches of these uninstalled games. If a game is installed again, Steam \
                  downloads or compiles its shaders again."
            .into(),
        blocked,
    }))
}

// ---- Rust ----

/// The tag cargo writes into every target folder.
const CACHEDIR_TAG: &str = "Signature: 8a477f597d28d172789f06886806bc55";

/// Rust build folders under `home`: a folder called target with cargo's CACHEDIR.TAG.
/// (path shown, path, bytes), biggest first. Caches, the Trash and cargo's own folders
/// are not searched, nor other filesystems.
fn rust_targets(home: &Path, progress: &Progress) -> Result<Vec<(String, PathBuf, u64)>, String> {
    use std::os::unix::fs::MetadataExt;
    let Ok(m) = std::fs::symlink_metadata(home) else { return Ok(Vec::new()) };
    let dev = m.dev();
    let skip: Vec<PathBuf> =
        [".cache", ".local/share/Trash", ".cargo", ".rustup", ".local/share/Steam"].iter().map(|d| home.join(d)).collect();
    let mut found = Vec::new();
    let mut todo = vec![home.to_path_buf()];
    while let Some(dir) = todo.pop() {
        if progress.is_cancelled() {
            return Err(storage::CANCELLED.into());
        }
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = e.path();
            let Ok(m) = std::fs::symlink_metadata(&path) else { continue };
            if !m.is_dir() || m.dev() != dev || skip.contains(&path) {
                continue;
            }
            progress.items.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if e.file_name() == "target" && is_cargo_target(&path) {
                let shown = path.strip_prefix(home).map_or_else(|_| path.display().to_string(), |p| format!("~/{}", p.display()));
                found.push((shown, path.clone(), storage::size(&path, progress)?));
            } else {
                todo.push(path);
            }
        }
    }
    found.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
    Ok(found)
}

fn is_cargo_target(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join("CACHEDIR.TAG")).is_ok_and(|t| t.starts_with(CACHEDIR_TAG))
}

// ---- cleaning ----

/// Deletes `paths`, each with everything under it, as the user. Each must be inside
/// one of `allowed` (and not be it): a path from anywhere else is refused before
/// anything is deleted. Symbolic links are deleted, not followed. Returns how many
/// were deleted; the first error stops it.
pub fn delete(paths: &[PathBuf], allowed: &[PathBuf]) -> Result<usize, String> {
    for p in paths {
        let inside = p.is_absolute()
            && !p.components().any(|c| matches!(c, std::path::Component::ParentDir))
            && allowed.iter().any(|a| p.starts_with(a) && p != a);
        if !inside {
            return Err(format!("{} is not inside a folder that may be cleaned", p.display()));
        }
    }
    let mut n = 0;
    for p in paths {
        let Ok(m) = std::fs::symlink_metadata(p) else { continue }; // already gone
        let r = if m.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) };
        r.map_err(|e| format!("{}: {e}", p.display()))?;
        n += 1;
    }
    Ok(n)
}

/// Folders `delete` may delete in: home and the Steam libraries.
pub fn allowed(home: &Path) -> Vec<PathBuf> {
    let mut v = vec![home.to_path_buf()];
    if let Ok(vdf) = std::fs::read_to_string(home.join(".local/share/Steam/steamapps/libraryfolders.vdf")) {
        v.extend(steam_libraries(&vdf));
    }
    v
}

// ---- this system ----

/// Whether a process called `name` runs (its /proc/PID/comm).
pub fn running(name: &str) -> bool {
    std::fs::read_dir("/proc").into_iter().flatten().flatten().any(|e| {
        std::fs::read_to_string(e.path().join("comm")).is_ok_and(|c| c.trim_end() == name)
    })
}

/// Whether `program` is installed in /usr/bin.
pub fn installed(program: &str) -> bool {
    Path::new("/usr/bin").join(program).exists()
}

/// Orphaned packages with their sizes.
pub fn orphans() -> Vec<(String, u64)> {
    crate::packages::query().map(|s| s.unused.into_iter().map(|p| (p.name, p.bytes)).collect()).unwrap_or_default()
}

/// Reclaimable bytes Docker reports, None when it cannot be asked.
pub fn docker_reclaimable() -> Option<u64> {
    let out = crate::command::output("docker", &["system", "df", "--format", "{{.Reclaimable}}"])?;
    let mut total = 0;
    for line in out.lines() {
        total += parse_docker_size(line.split_whitespace().next()?)?;
    }
    Some(total)
}

/// "1.234GB", "512MB", "0B" (Docker's decimal units).
pub fn parse_docker_size(s: &str) -> Option<u64> {
    let i = s.find(|c: char| !(c.is_ascii_digit() || c == '.'))?;
    let n: f64 = s[..i].parse().ok()?;
    let unit = match &s[i..] {
        "B" => 1.0,
        "kB" | "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        "TB" => 1e12,
        _ => return None,
    };
    Some((n * unit) as u64)
}

/// The caches of this system.
pub fn find_here(progress: &Progress) -> Result<Vec<Cache>, String> {
    let home = crate::files::home();
    let cargo = std::env::var_os("CARGO_HOME").map_or_else(|| home.join(".cargo"), PathBuf::from);
    let pacman_cache = crate::command::output("pacman-conf", &["CacheDir"])
        .and_then(|o| o.lines().next().map(|l| PathBuf::from(l.trim())))
        .unwrap_or_else(|| PathBuf::from("/var/cache/pacman/pkg"));
    let env = Env {
        cache: crate::files::cache_home(),
        home,
        cargo,
        pacman_cache,
        journal: PathBuf::from("/var/log/journal"),
        coredump: PathBuf::from("/var/lib/systemd/coredump"),
        has: &installed,
        running: &running,
        orphans: &orphans,
        docker: &docker_reclaimable,
    };
    find(&env, progress)
}

/// Text for `pivos-settings storage caches`.
pub fn as_text(caches: &[Cache]) -> String {
    let mut s = String::new();
    for c in caches {
        let size = c.bytes.map_or_else(|| "?".to_string(), crate::files::size_text);
        let blocked = c.blocked.as_deref().map(|b| format!("  ({b})")).unwrap_or_default();
        s += &format!("{:<12} {:>10}  {}{blocked}\n", c.id, size, c.title);
        for (name, bytes) in c.items.iter().take(10) {
            s += &format!("{:<12} {:>10}    {name}\n", "", crate::files::size_text(*bytes));
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pivos-caches-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn write(path: &Path, bytes: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![3u8; bytes]).unwrap();
    }

    /// An Env on the temporary home `h`: `has` and `running` from lists.
    fn find_in(h: &Path, has: &[&str], running: &[&str]) -> Vec<Cache> {
        let has_list: Vec<String> = has.iter().map(|s| s.to_string()).collect();
        let run_list: Vec<String> = running.iter().map(|s| s.to_string()).collect();
        let has_f = move |p: &str| has_list.iter().any(|x| x == p);
        let run_f = move |p: &str| run_list.iter().any(|x| x == p);
        let env = Env {
            home: h.join("home"),
            cache: h.join("home/.cache"),
            cargo: h.join("home/.cargo"),
            pacman_cache: h.join("pkg"),
            journal: h.join("journal"),
            coredump: h.join("coredump"),
            has: &has_f,
            running: &run_f,
            orphans: &|| vec![("libfoo".to_string(), 1000)],
            docker: &|| None,
        };
        find(&env, &Progress::default()).unwrap()
    }

    fn ids(v: &[Cache]) -> Vec<&str> {
        v.iter().map(|c| c.id).collect()
    }

    #[test]
    fn only_what_is_installed_is_listed() {
        let h = tmp("empty");
        fs::create_dir_all(h.join("home")).unwrap();
        assert!(find_in(&h, &[], &[]).is_empty());
        // pacman installed: its orphans row; a browser cache without the browser stays hidden
        write(&h.join("home/.cache/chromium/Default/Cache/data_1"), 5000);
        let v = find_in(&h, &["pacman"], &[]);
        assert_eq!(ids(&v), ["orphans", "cache"]);
        assert_eq!(v[0].clean, Clean::Packages(vec!["libfoo".into()]));
        // the browser's own folder is not in "Other caches"
        assert!(v[1].is_empty());
        fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn rows_sizes_and_blocking() {
        let h = tmp("full");
        let home = h.join("home");
        write(&h.join("pkg/foo-1.0-1-x86_64.pkg.tar.zst"), 200_000);
        write(&h.join("journal/m/system.journal"), 100_000);
        write(&home.join(".cache/yay/foo/foo.tar.gz"), 50_000);
        write(&home.join(".cache/thumbnails/normal/a.png"), 8_000);
        write(&home.join(".cache/chromium/Default/Cache/x"), 30_000);
        write(&home.join(".cache/fontconfig/x.cache"), 20_000);
        write(&home.join(".cache/big-app/blob"), 90_000);
        write(&home.join(".local/share/Trash/files/old.txt"), 10_000);
        write(&home.join(".local/share/Trash/info/old.txt.trashinfo"), 100);
        write(&home.join(".cargo/registry/cache/index/crate.crate"), 40_000);
        let v = find_in(&h, &["chromium", "paccache"], &["chromium"]);
        assert_eq!(ids(&v), ["pacman", "yay", "journal", "trash", "thumbnails", "chromium", "cargo", "cache"]);
        let get = |id: &str| v.iter().find(|c| c.id == id).unwrap();
        assert_eq!(get("pacman").clean, Clean::Pacman { keep_newest: "sudo paccache -rk1".into(), all: "sudo pacman -Scc".into() });
        assert!(get("pacman").bytes.unwrap() >= 200_000);
        assert_eq!(get("chromium").blocked.as_deref(), Some("Close Chromium first"));
        assert!(get("journal").clean == Clean::Terminal("sudo journalctl --vacuum-size=100M".into()));
        assert_eq!(get("trash").clean, Clean::Delete(vec![
            home.join(".local/share/Trash/files/old.txt"),
            home.join(".local/share/Trash/info/old.txt.trashinfo"),
        ]));
        // other caches: biggest first, without the folders that have their own row
        let other = get("cache");
        assert_eq!(other.items.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["big-app", "fontconfig"]);
        assert!(other.bytes.unwrap() >= 110_000);
        fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn rust_build_folders() {
        let h = tmp("rust");
        let home = h.join("home");
        for (p, size) in [("Projects/a/target", 300_000), ("Projects/b/target", 100_000)] {
            write(&home.join(p).join("release/bin"), size);
            fs::write(home.join(p).join("CACHEDIR.TAG"), format!("{CACHEDIR_TAG}\n# cargo")).unwrap();
        }
        // a folder called target that cargo did not make stays
        write(&home.join("Documents/target/plan.txt"), 1000);
        // nor anything in cargo's own folders
        write(&home.join(".cargo/git/checkouts/x/target/CACHEDIR.TAG"), 10);
        let v = find_in(&h, &["cargo"], &[]);
        let rt = v.iter().find(|c| c.id == "rust-target").unwrap();
        let names: Vec<&str> = rt.items.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["~/Projects/a/target", "~/Projects/b/target"]);
        assert_eq!(rt.clean, Clean::Pick(vec![home.join("Projects/a/target"), home.join("Projects/b/target")]));
        fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn steam_shader_cache_of_uninstalled_games() {
        let h = tmp("steam");
        let home = h.join("home");
        let steam = home.join(".local/share/Steam");
        let lib2 = h.join("games");
        fs::create_dir_all(steam.join("steamapps")).unwrap();
        fs::write(
            steam.join("steamapps/libraryfolders.vdf"),
            format!("\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n", steam.display(), lib2.display()),
        )
        .unwrap();
        write(&steam.join("steamapps/appmanifest_10.acf"), 10);
        write(&lib2.join("steamapps/appmanifest_20.acf"), 10);
        write(&steam.join("steamapps/shadercache/10/a"), 1000); // installed here
        write(&lib2.join("steamapps/shadercache/20/a"), 1000); // installed in the other library
        write(&lib2.join("steamapps/shadercache/30/a"), 70_000); // not installed
        write(&steam.join("steamapps/shadercache/3000000000/a"), 1000); // a non-Steam game
        let v = find_in(&h, &[], &[]);
        let s = v.iter().find(|c| c.id == "steam").unwrap();
        assert_eq!(s.clean, Clean::Delete(vec![lib2.join("steamapps/shadercache/30")]));
        assert_eq!(s.blocked, None);
        // Steam running, or a library missing: not now
        assert_eq!(find_in(&h, &[], &["steam"]).iter().find(|c| c.id == "steam").unwrap().blocked.as_deref(), Some("Close Steam first"));
        fs::remove_dir_all(lib2.join("steamapps")).unwrap();
        let blocked = find_in(&h, &[], &[]).into_iter().find(|c| c.id == "steam").unwrap().blocked.unwrap();
        assert!(blocked.starts_with("A Steam library is not there"), "{blocked}");
        assert_eq!(allowed(&home), vec![home.clone(), steam.clone(), lib2.clone()]);
        fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn delete_only_inside_allowed_folders() {
        let h = tmp("delete");
        let home = h.join("home");
        write(&home.join(".cache/a/x"), 100);
        write(&home.join(".cache/b"), 100);
        write(&h.join("outside/keep"), 100);
        std::os::unix::fs::symlink(h.join("outside"), home.join(".cache/link")).unwrap();
        let allowed = vec![home.clone()];
        // one path outside: nothing is deleted
        let r = delete(&[home.join(".cache/a"), h.join("outside")], &allowed);
        assert!(r.is_err());
        assert!(home.join(".cache/a/x").exists());
        assert!(delete(std::slice::from_ref(&home), &allowed).is_err(), "not the allowed folder itself");
        assert!(delete(&[home.join(".cache/../../outside")], &allowed).is_err());
        assert!(delete(&[PathBuf::from("relative")], &allowed).is_err());
        // a symbolic link goes, not what it points to
        let n = delete(&[home.join(".cache/a"), home.join(".cache/b"), home.join(".cache/link"), home.join(".cache/gone")], &allowed).unwrap();
        assert_eq!(n, 3);
        assert!(!home.join(".cache/a").exists() && !home.join(".cache/link").exists());
        assert!(h.join("outside/keep").exists());
        fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn library_paths_and_docker_sizes() {
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"/home/me/.local/share/Steam\"\n\t\t\"label\"\t\t\"\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"/mnt/Games\"\n\t}\n}";
        assert_eq!(steam_libraries(vdf), vec![PathBuf::from("/home/me/.local/share/Steam"), PathBuf::from("/mnt/Games")]);
        assert_eq!(steam_libraries(""), Vec::<PathBuf>::new());
        assert_eq!(parse_docker_size("1.5GB"), Some(1_500_000_000));
        assert_eq!(parse_docker_size("0B"), Some(0));
        assert_eq!(parse_docker_size("12.3kB"), Some(12_300));
        assert_eq!(parse_docker_size("x"), None);
        assert_eq!(parse_docker_size("5PB"), None);
    }
}
