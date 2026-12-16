//! Per-user language and formats. Written to labwc's environment.d (the
//! graphical session) and ~/.config/locale.conf (text consoles and login shells,
//! read by /etc/profile.d/locale.sh). Generating a new locale needs root, so it
//! runs in a terminal with sudo.

use std::path::PathBuf;
use std::process::Command;

use crate::{command, files, labwc};

/// Format categories set by "Formats" (LC_MESSAGES follows LANG).
pub const FORMAT_VARS: &[&str] = &[
    "LC_TIME", "LC_NUMERIC", "LC_MONETARY", "LC_PAPER", "LC_MEASUREMENT", "LC_ADDRESS",
    "LC_TELEPHONE",
];

/// "cs_CZ.utf8" / "cs_CZ.UTF-8" -> "cs_CZ.UTF-8"
pub fn normalize(l: &str) -> String {
    match l.split_once('.') {
        Some((base, cs)) if cs.eq_ignore_ascii_case("utf8") || cs.eq_ignore_ascii_case("utf-8") => {
            format!("{base}.UTF-8")
        }
        _ => l.to_string(),
    }
}

/// UTF-8 locales generated on this system.
pub fn installed() -> Vec<String> {
    let out = command::output("locale", &["-a"]).unwrap_or_default();
    let mut v: Vec<String> = out
        .lines()
        .filter(|l| l.contains('_') && l.to_lowercase().contains("utf8"))
        .map(normalize)
        .collect();
    v.sort_by_key(|l| name(l));
    v.dedup();
    v
}

/// UTF-8 locales glibc can generate, not installed yet.
pub fn available(installed: &[String]) -> Vec<String> {
    let text = std::fs::read_to_string("/usr/share/i18n/SUPPORTED").unwrap_or_default();
    let mut v: Vec<String> = text
        .lines()
        .filter_map(|l| l.split_whitespace().next())
        .filter(|l| l.ends_with(".UTF-8") && !l.contains('@'))
        .filter(|l| !installed.iter().any(|i| i == l))
        .map(str::to_string)
        .collect();
    v.sort_by_key(|l| name(l));
    v
}

/// Current value as the session sets it.
pub fn current(var: &str) -> Option<String> {
    labwc::env_value("locale", var)
        .or_else(|| {
            let text = std::fs::read_to_string(locale_conf()).ok()?;
            text.lines()
                .filter_map(|l| l.split_once('='))
                .find(|(k, _)| k.trim() == var)
                .map(|(_, v)| v.trim().trim_matches('"').to_string())
        })
        .map(|v| normalize(&v))
}

/// Saves the language and (None = same as the language) the formats locale.
pub fn save(lang: &str, formats: Option<&str>) -> Result<(), String> {
    let mut vars: Vec<(&str, String)> = vec![("LANG", lang.to_string())];
    for v in FORMAT_VARS {
        vars.push((v, formats.unwrap_or(lang).to_string()));
    }
    labwc::write_env("locale", &vars)?;
    let mut text = String::from("# Written by PivOS Settings\n");
    for (k, v) in &vars {
        text += &format!("{k}={v}\n");
    }
    files::write_atomic(&locale_conf(), &text)
}

/// ~/.config/locale.conf, where /etc/profile.d/locale.sh looks ($XDG_CONFIG_HOME first).
fn locale_conf() -> PathBuf {
    files::config_home().join("locale.conf")
}

/// Shell script (run with sudo in a terminal) that enables and generates a locale.
pub fn install_script(locale: &str) -> String {
    // the name comes from /usr/share/i18n/SUPPORTED: letters, digits, _ . - only
    let safe: String = locale
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || "_.-".contains(*c))
        .collect();
    let pattern = safe.replace('.', "\\.");
    format!(
        "echo 'Installing {safe}'; sudo sed -i 's/^#[[:space:]]*\\({pattern} UTF-8\\)/\\1/' /etc/locale.gen && sudo locale-gen"
    )
}

/// Example date, number and currency in a locale.
pub fn preview(locale: &str) -> String {
    // not command::run: these must speak `locale`, not English
    let run = |args: &[&str]| {
        Command::new(args[0])
            .args(&args[1..])
            .env("LC_ALL", locale)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default()
    };
    let date = run(&["date", "+%x  %X"]);
    // the integer part with the locale's grouping, then its own decimal mark (a "%'.2f" of
    // 1234567.89 fails where the decimal mark is a comma)
    let number = format!(
        "{}{}89",
        run(&["sh", "-c", "printf \"%'d\" 1234567"]),
        run(&["locale", "decimal_point"])
    );
    let currency = run(&["locale", "currency_symbol"]);
    let weekday = run(&["date", "-d", "2024-01-01", "+%A"]); // a Monday, in that language
    format!("Date: {date}    Number: {number}    Currency: {currency}    Weekday: {weekday}")
}

/// "cs_CZ.UTF-8" -> "Czech (Czechia)"
pub fn name(locale: &str) -> String {
    let base = locale.split(['.', '@']).next().unwrap_or(locale);
    let (lang, country) = base.split_once('_').unwrap_or((base, ""));
    let l = LANGUAGES.iter().find(|(c, _)| *c == lang).map(|(_, n)| *n).unwrap_or(lang);
    if country.is_empty() {
        return l.to_string();
    }
    let c = COUNTRIES.iter().find(|(c, _)| *c == country).map(|(_, n)| *n).unwrap_or(country);
    format!("{l} ({c})")
}

const LANGUAGES: &[(&str, &str)] = &[
    ("ar", "Arabic"), ("bg", "Bulgarian"), ("ca", "Catalan"), ("cs", "Czech"), ("da", "Danish"),
    ("de", "German"), ("el", "Greek"), ("en", "English"), ("eo", "Esperanto"), ("es", "Spanish"),
    ("et", "Estonian"), ("eu", "Basque"), ("fi", "Finnish"), ("fr", "French"), ("ga", "Irish"),
    ("gl", "Galician"), ("he", "Hebrew"), ("hi", "Hindi"), ("hr", "Croatian"), ("hu", "Hungarian"),
    ("id", "Indonesian"), ("is", "Icelandic"), ("it", "Italian"), ("ja", "Japanese"),
    ("ko", "Korean"), ("lt", "Lithuanian"), ("lv", "Latvian"), ("mk", "Macedonian"),
    ("nb", "Norwegian Bokmål"), ("nl", "Dutch"), ("nn", "Norwegian Nynorsk"), ("pl", "Polish"),
    ("pt", "Portuguese"), ("ro", "Romanian"), ("ru", "Russian"), ("sk", "Slovak"),
    ("sl", "Slovenian"), ("sq", "Albanian"), ("sr", "Serbian"), ("sv", "Swedish"), ("th", "Thai"),
    ("tr", "Turkish"), ("uk", "Ukrainian"), ("vi", "Vietnamese"), ("zh", "Chinese"),
];

const COUNTRIES: &[(&str, &str)] = &[
    ("AL", "Albania"), ("AR", "Argentina"), ("AT", "Austria"), ("AU", "Australia"), ("BE", "Belgium"),
    ("BG", "Bulgaria"), ("BR", "Brazil"), ("CA", "Canada"), ("CH", "Switzerland"), ("CN", "China"),
    ("CZ", "Czechia"), ("DE", "Germany"), ("DK", "Denmark"), ("EE", "Estonia"), ("ES", "Spain"),
    ("FI", "Finland"), ("FR", "France"), ("GB", "United Kingdom"), ("GR", "Greece"),
    ("HK", "Hong Kong"), ("HR", "Croatia"), ("HU", "Hungary"), ("IE", "Ireland"), ("IL", "Israel"),
    ("IN", "India"), ("IS", "Iceland"), ("IT", "Italy"), ("JP", "Japan"), ("KR", "Korea"),
    ("LT", "Lithuania"), ("LU", "Luxembourg"), ("LV", "Latvia"), ("MX", "Mexico"),
    ("NL", "Netherlands"), ("NO", "Norway"), ("NZ", "New Zealand"), ("PL", "Poland"),
    ("PT", "Portugal"), ("RO", "Romania"), ("RS", "Serbia"), ("RU", "Russia"), ("SE", "Sweden"),
    ("SG", "Singapore"), ("SI", "Slovenia"), ("SK", "Slovakia"), ("TR", "Turkey"), ("TW", "Taiwan"),
    ("UA", "Ukraine"), ("US", "United States"), ("ZA", "South Africa"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(name("cs_CZ.UTF-8"), "Czech (Czechia)");
        assert_eq!(name("en_US.utf8"), "English (United States)");
        assert_eq!(name("xx_YY.UTF-8"), "xx (YY)");
        assert_eq!(normalize("cs_CZ.utf8"), "cs_CZ.UTF-8");
    }

    #[test]
    fn script_is_safe() {
        let s = install_script("de_DE.UTF-8; rm -rf /");
        assert!(!s.contains(';') || s.matches(';').count() == 1); // only our own separator
        assert!(s.contains("de_DE\\.UTF-8rm-rf"));
        assert!(install_script("de_DE.UTF-8").contains("s/^#[[:space:]]*\\(de_DE\\.UTF-8 UTF-8\\)/\\1/"));
    }
}
