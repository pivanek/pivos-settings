//! Default applications. Everything except the terminal goes through GIO, which reads
//! and writes ~/.config/mimeapps.list (the freedesktop standard every toolkit follows).
//! The terminal has no MIME type: it is the first entry of ~/.config/xdg-terminals.list,
//! read by xdg-terminal-exec (the labwc keybind, fuzzel and GLib launch terminals with it).

use gtk::gio;
use gtk::gio::prelude::*;
use std::path::PathBuf;

pub struct Kind {
    /// stable name for the command line
    pub id: &'static str,
    pub title: &'static str,
    /// MIME types this choice is saved for; the first decides the list of apps
    /// (empty = the terminal)
    pub types: &'static [&'static str],
}

pub const KINDS: &[Kind] = &[
    Kind { id: "browser", title: "Web browser", types: &["x-scheme-handler/https", "x-scheme-handler/http", "text/html", "application/xhtml+xml"] },
    Kind { id: "terminal", title: "Terminal", types: &[] },
    Kind {
        id: "editor",
        title: "Code editor",
        types: &[
            "text/plain", "text/markdown", "text/x-csrc", "text/x-chdr", "text/x-c++src", "text/x-python",
            "text/x-rust", "text/x-script.python", "application/x-shellscript", "application/json",
            "application/xml", "application/toml", "application/x-yaml", "text/css", "text/javascript",
        ],
    },
    Kind { id: "files", title: "File manager", types: &["inode/directory"] },
    Kind { id: "mail", title: "Mail", types: &["x-scheme-handler/mailto"] },
    Kind { id: "images", title: "Images", types: &["image/png", "image/jpeg", "image/gif", "image/webp", "image/bmp"] },
    Kind { id: "video", title: "Video", types: &["video/mp4", "video/x-matroska", "video/webm", "video/x-msvideo", "video/quicktime"] },
    Kind { id: "music", title: "Music", types: &["audio/mpeg", "audio/flac", "audio/ogg", "audio/x-wav", "audio/mp4"] },
    Kind { id: "pdf", title: "PDF documents", types: &["application/pdf"] },
];

pub fn kind(id: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.id == id)
}

/// An installed app that can be picked.
#[derive(Clone)]
pub struct App {
    /// desktop file id, e.g. "firefox.desktop"
    pub id: String,
    pub name: String,
    pub icon: Option<gio::Icon>,
}

fn app(info: &gio::AppInfo) -> Option<App> {
    Some(App { id: info.id()?.to_string(), name: info.display_name().to_string(), icon: info.icon() })
}

/// Apps offered for a kind, sorted by name.
pub fn candidates(k: &Kind) -> Vec<App> {
    let mut apps: Vec<App> = match k.types.first() {
        Some(t) => gio::AppInfo::all_for_type(t).iter().filter(|a| a.should_show()).filter_map(app).collect(),
        None => gio::AppInfo::all()
            .iter()
            .filter(|a| a.should_show())
            .filter(|a| {
                a.downcast_ref::<gio_unix::DesktopAppInfo>()
                    .and_then(|d| d.categories())
                    .is_some_and(|c| c.split(';').any(|c| c == "TerminalEmulator"))
            })
            .filter_map(app)
            // daemons such as foot-server are not something to open a window with
            .filter(|a| !a.id.ends_with("-server.desktop"))
            .collect(),
    };
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps.dedup_by(|a, b| a.id == b.id);
    apps
}

/// Desktop id of the current default, if any.
pub fn current(k: &Kind) -> Option<String> {
    match k.types.first() {
        Some(t) => gio::AppInfo::default_for_type(t, false).and_then(|a| a.id()).map(|s| s.to_string()),
        None => terminal_lists()
            .iter()
            .filter_map(|p| std::fs::read_to_string(p).ok())
            .find_map(|text| first_terminal(&text))
            .filter(|id| gio_unix::DesktopAppInfo::new(id).is_some()),
    }
}

/// Makes `app_id` the default for every type of the kind.
pub fn set(k: &Kind, app_id: &str) -> Result<(), String> {
    let info = gio_unix::DesktopAppInfo::new(app_id).ok_or_else(|| format!("no app {app_id}"))?;
    if k.types.is_empty() {
        return set_terminal(app_id);
    }
    for t in k.types {
        // types the app does not declare get it too: "open my .rs files in the IDE"
        info.set_as_default_for_type(t).map_err(|e| format!("{t}: {e}"))?;
    }
    Ok(())
}

// ---- terminal: xdg-terminals.list ----

fn config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"))
}

/// Lists xdg-terminal-exec reads in the user's config, desktop-specific first.
fn terminal_lists() -> Vec<PathBuf> {
    let dir = config_dir();
    let mut v: Vec<PathBuf> = std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .split(':')
        .filter(|d| !d.is_empty())
        .map(|d| dir.join(format!("{}-xdg-terminals.list", d.to_lowercase())))
        .collect();
    v.push(dir.join("xdg-terminals.list"));
    v
}

/// First usable entry: lines are desktop ids, '#' comments, '+'/'-' are directives.
fn first_terminal(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with('+') && !l.starts_with('-'))
        .map(|l| l.split(':').next().unwrap_or(l).to_string())
}

/// The list with `id` moved to the top; other lines are kept.
fn with_terminal_first(text: &str, id: &str) -> String {
    let mut out = format!("{id}\n");
    for l in text.lines() {
        let t = l.trim();
        if t == id || t.split(':').next() == Some(id) {
            continue;
        }
        out.push_str(l);
        out.push('\n');
    }
    out
}

fn set_terminal(id: &str) -> Result<(), String> {
    // the generic list always; a desktop-specific one only if it already exists (it wins)
    let lists = terminal_lists();
    for (i, path) in lists.iter().enumerate() {
        let last = i + 1 == lists.len();
        let old = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(_) if last => String::new(),
            Err(_) => continue,
        };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        std::fs::write(path, with_terminal_first(&old, id)).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(())
}

/// Text for `pivos-settings defaults list`.
pub fn as_text() -> String {
    let mut s = String::new();
    for k in KINDS {
        let cur = current(k).unwrap_or_else(|| "-".into());
        let apps: Vec<String> = candidates(k).into_iter().map(|a| a.id).collect();
        s.push_str(&format!("{:<10} {:<28} [{}]\n", k.id, cur, apps.join(" ")));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_terminal_skips_comments_and_directives() {
        assert_eq!(first_terminal("# c\n\n+action\nfoot.desktop\nkitty.desktop\n").as_deref(), Some("foot.desktop"));
        assert_eq!(first_terminal("org.x.Term.desktop:new-window\n").as_deref(), Some("org.x.Term.desktop"));
        assert_eq!(first_terminal("# only\n"), None);
    }

    #[test]
    fn terminal_moves_to_the_top() {
        assert_eq!(with_terminal_first("# mine\nfoot.desktop\nkitty.desktop\n", "kitty.desktop"), "kitty.desktop\n# mine\nfoot.desktop\n");
        assert_eq!(with_terminal_first("", "foot.desktop"), "foot.desktop\n");
    }

    #[test]
    fn kinds_have_unique_ids() {
        let mut ids: Vec<_> = KINDS.iter().map(|k| k.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), KINDS.len());
    }
}
