//! labwc configuration owned by PivOS Settings.
//!
//! Environment variables go to our own files in ~/.config/labwc/environment.d/
//! (labwc reads them after ~/.config/labwc/environment and again on
//! --reconfigure), so the user's own environment file is never rewritten.
//! Keyboard repeat and NumLock live in rc.xml; only the <keyboard> settings we
//! manage are touched there.

use std::path::PathBuf;
use std::process::Command;

pub fn config_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"));
    base.join("labwc")
}

/// Our file in environment.d, e.g. env_file("keyboard") -> .../environment.d/50-pivos-keyboard.env
pub fn env_file(name: &str) -> PathBuf {
    config_dir().join(format!("environment.d/50-pivos-{name}.env"))
}

/// Value of a variable as labwc sees it: our file wins over ~/.config/labwc/environment,
/// which wins over the process environment.
pub fn env_value(name: &str, key: &str) -> Option<String> {
    for path in [env_file(name), config_dir().join("environment")] {
        if let Ok(text) = std::fs::read_to_string(path) {
            let found = text
                .lines()
                .filter(|l| !l.trim_start().starts_with('#'))
                .filter_map(|l| l.split_once('='))
                .filter(|(k, _)| k.trim() == key)
                .last()
                .map(|(_, v)| v.trim().to_string());
            if found.is_some() {
                return found;
            }
        }
    }
    std::env::var(key).ok()
}

/// Replaces our env file with these variables.
pub fn write_env(name: &str, vars: &[(&str, String)]) -> Result<(), String> {
    let mut text = String::from(
        "# Written by PivOS Settings, changes here are overwritten.\n\
         # Your own variables belong in ~/.config/labwc/environment\n",
    );
    for (k, v) in vars {
        text += &format!("{k}={v}\n");
    }
    write_atomic(&env_file(name), &text)
}

pub fn write_atomic(path: &std::path::Path, text: &str) -> Result<(), String> {
    let err = |e: std::io::Error| format!("{}: {e}", path.display());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(err)?;
    }
    let tmp = path.with_extension("pivos-tmp");
    std::fs::write(&tmp, text).map_err(err)?;
    std::fs::rename(&tmp, path).map_err(err)
}

/// Tells the running labwc to reload rc.xml and the environment files.
pub fn reconfigure() -> Result<(), String> {
    if std::env::var_os("LABWC_PID").is_none() {
        return Err("not running under labwc, the change applies at the next login".into());
    }
    let out = Command::new("labwc")
        .arg("--reconfigure")
        .output()
        .map_err(|e| format!("cannot run labwc: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Ends the labwc session (back to the login screen).
pub fn log_out() -> Result<(), String> {
    Command::new("labwc")
        .arg("--exit")
        .status()
        .map_err(|e| e.to_string())
        .map(|_| ())
}

pub fn rc_path() -> PathBuf {
    config_dir().join("rc.xml")
}

/// Reads `<keyboard><tag>value</tag>` from rc.xml.
pub fn rc_keyboard_value(tag: &str) -> Option<String> {
    let text = std::fs::read_to_string(rc_path()).ok()?;
    let kb = section_span(&text, "keyboard")?;
    let inner = &text[kb.0..kb.1];
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let s = inner.find(&open)? + open.len();
    let e = inner[s..].find(&close)? + s;
    Some(inner[s..e].trim().to_string())
}

/// Sets `<keyboard>` child values in rc.xml, keeping everything else.
pub fn set_rc_keyboard(values: &[(&str, String)]) -> Result<(), String> {
    set_rc_section("keyboard", values)
}

/// Selects a theme by name: `<theme><name>…</name></theme>` in rc.xml.
pub fn set_rc_theme_name(name: &str) -> Result<(), String> {
    set_rc_section("theme", &[("name", name.to_string())])
}

fn set_rc_section(section: &str, values: &[(&str, String)]) -> Result<(), String> {
    let path = rc_path();
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let new = set_section_values(&text, section, values);
    write_atomic(&path, &new)
}

/// Byte range of the inside of the first <section>...</section>, outside comments.
pub(crate) fn section_span(text: &str, section: &str) -> Option<(usize, usize)> {
    let open = format!("<{section}>");
    let close = format!("</{section}>");
    let mut pos = 0;
    while let Some(i) = text[pos..].find(&open) {
        let start = pos + i;
        // skip a match inside a comment
        let before = &text[..start];
        if before.rfind("<!--").is_some_and(|c| before[c..].find("-->").is_none()) {
            pos = start + 1;
            continue;
        }
        let inner = start + open.len();
        let end = text[inner..].find(&close)? + inner;
        return Some((inner, end));
    }
    None
}

#[cfg(test)]
fn set_keyboard_values(text: &str, values: &[(&str, String)]) -> String {
    set_section_values(text, "keyboard", values)
}

pub(crate) fn set_section_values(text: &str, section: &str, values: &[(&str, String)]) -> String {
    let open_s = format!("<{section}>");
    let mut text = if text.trim().is_empty() {
        "<?xml version=\"1.0\"?>\n<labwc_config>\n</labwc_config>\n".to_string()
    } else {
        text.to_string()
    };
    // <section/> -> <section></section>
    text = text.replacen(&format!("<{section}/>"), &format!("{open_s}\n  </{section}>"), 1);
    if section_span(&text, section).is_none() {
        let at = text.rfind("</labwc_config>").unwrap_or(text.len());
        text.insert_str(at, &format!("  {open_s}\n  </{section}>\n"));
    }
    set_values(&mut text, |t| section_span(t, section), values, "    ");
    text
}

/// Sets `<tag>value</tag>` children inside the element whose inner range `span` finds,
/// replacing existing values and adding missing ones at its start.
pub(crate) fn set_values(
    text: &mut String,
    span: impl Fn(&str) -> Option<(usize, usize)>,
    values: &[(&str, String)],
    indent: &str,
) {
    for (tag, value) in values {
        let Some((inner, end)) = span(text) else { return };
        let open = format!("<{tag}>");
        let close = format!("</{tag}>");
        if let Some(s) = outside_comments(&text[inner..end], &open) {
            let vs = inner + s + open.len();
            if let Some(e) = text[vs..end].find(&close) {
                text.replace_range(vs..vs + e, value);
                continue;
            }
        }
        text.insert_str(inner, &format!("\n{indent}{open}{value}{close}"));
    }
}

/// Position of `needle` in `text` that is not inside an XML comment.
pub(crate) fn outside_comments(text: &str, needle: &str) -> Option<usize> {
    let mut pos = 0;
    while let Some(i) = text[pos..].find(needle) {
        let at = pos + i;
        let before = &text[..at];
        if before.rfind("<!--").is_some_and(|c| before[c..].find("-->").is_none()) {
            pos = at + 1;
            continue;
        }
        return Some(at);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_values() {
        let rc = "<labwc_config>\n  <!-- <keyboard>old</keyboard> -->\n  <keyboard>\n    <default />\n    <repeatRate>25</repeatRate>\n  </keyboard>\n</labwc_config>\n";
        let out = set_keyboard_values(rc, &[("repeatRate", "40".into()), ("numlock", "on".into())]);
        assert!(out.contains("<repeatRate>40</repeatRate>"));
        assert!(out.contains("<numlock>on</numlock>"));
        assert!(out.contains("<default />"));
        assert!(out.contains("<!-- <keyboard>old</keyboard> -->"));
        assert_eq!(out.matches("<keyboard>").count(), 2); // comment + real one
    }

    #[test]
    fn keyboard_missing_or_empty() {
        let out = set_keyboard_values("<labwc_config>\n</labwc_config>\n", &[("repeatDelay", "300".into())]);
        assert!(out.contains("<keyboard>\n    <repeatDelay>300</repeatDelay>\n  </keyboard>\n</labwc_config>"));
        let out = set_keyboard_values("", &[("numlock", "off".into())]);
        assert!(out.starts_with("<?xml") && out.contains("<numlock>off</numlock>"));
        let out = set_keyboard_values("<labwc_config><keyboard/></labwc_config>", &[("numlock", "on".into())]);
        assert!(out.contains("<numlock>on</numlock>"));
    }
}
