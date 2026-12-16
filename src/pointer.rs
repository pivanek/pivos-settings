//! Mouse and touchpad: labwc's `<libinput>` section of rc.xml, one
//! `<device category="…">` per kind. Only the categories and values we manage are
//! touched; a value that is not set means the device's own default.

use crate::{files, labwc};

/// labwc device categories we write.
pub const MOUSE: &str = "non-touch";
pub const TOUCHPAD: &str = "touchpad";

/// Settings of one category, filled with labwc/libinput defaults where rc.xml says nothing.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// -1.0 (slow) to 1.0 (fast)
    pub speed: f64,
    /// adaptive acceleration; off = flat, the same hand movement always moves as far
    pub accel: bool,
    pub natural_scroll: bool,
    pub left_handed: bool,
    /// lines per wheel step / scroll distance, 1.0 = normal
    pub scroll_factor: f64,
    /// touchpad only
    pub tap: bool,
    /// touchpad only
    pub disable_while_typing: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            speed: 0.0,
            accel: true,
            natural_scroll: false,
            left_handed: false,
            scroll_factor: 1.0,
            tap: true,
            disable_while_typing: true,
        }
    }
}

fn yes(b: bool) -> String {
    if b { "yes" } else { "no" }.to_string()
}

impl Settings {
    fn values(&self, category: &str) -> Vec<(&'static str, String)> {
        let mut v = vec![
            ("pointerSpeed", format!("{:.2}", self.speed.clamp(-1.0, 1.0))),
            ("accelProfile", if self.accel { "adaptive" } else { "flat" }.to_string()),
            ("naturalScroll", yes(self.natural_scroll)),
            ("leftHanded", yes(self.left_handed)),
            ("scrollFactor", format!("{:.2}", self.scroll_factor.clamp(0.1, 10.0))),
        ];
        if category == TOUCHPAD {
            v.push(("tap", yes(self.tap)));
            v.push(("disableWhileTyping", yes(self.disable_while_typing)));
        }
        v
    }
}

/// Inner range of `<device category="…">` inside `<libinput>`, outside comments.
fn device_span(text: &str, category: &str) -> Option<(usize, usize)> {
    let (start, end) = labwc::section_span(text, "libinput")?;
    let mut pos = start;
    while let Some(i) = labwc::outside_comments(&text[pos..end], "<device") {
        let at = pos + i;
        let tag_end = at + text[at..end].find('>')?;
        let tag = &text[at..tag_end];
        pos = tag_end;
        if tag.ends_with('/') {
            continue;
        }
        let cat = ["category=\"", "category='"].iter().find_map(|q| {
            let s = tag.find(q)? + q.len();
            let e = tag[s..].find(['"', '\''])? + s;
            Some(&tag[s..e])
        });
        if cat == Some(category) {
            let inner = tag_end + 1;
            let close = inner + text[inner..end].find("</device>")?;
            return Some((inner, close));
        }
    }
    None
}

fn value(text: &str, category: &str, tag: &str) -> Option<String> {
    let (s, e) = device_span(text, category)?;
    let inner = &text[s..e];
    let open = format!("<{tag}>");
    let vs = labwc::outside_comments(inner, &open)? + open.len();
    let ve = inner[vs..].find(&format!("</{tag}>"))? + vs;
    Some(inner[vs..ve].trim().to_string())
}

pub fn parse(text: &str, category: &str) -> Settings {
    let d = Settings::default();
    let get = |tag| value(text, category, tag);
    let flag = |tag, default| get(tag).map_or(default, |v| v == "yes");
    let num = |tag, default| get(tag).and_then(|v| v.parse::<f64>().ok()).unwrap_or(default);
    Settings {
        speed: num("pointerSpeed", d.speed),
        accel: get("accelProfile").is_none_or(|v| v != "flat"),
        natural_scroll: flag("naturalScroll", d.natural_scroll),
        left_handed: flag("leftHanded", d.left_handed),
        scroll_factor: num("scrollFactor", d.scroll_factor),
        tap: flag("tap", d.tap),
        disable_while_typing: flag("disableWhileTyping", d.disable_while_typing),
    }
}

/// rc.xml with the settings of `category` written in.
pub fn with_settings(text: &str, category: &str, s: &Settings) -> String {
    let mut text = labwc::set_section_values(text, "libinput", &[]);
    if device_span(&text, category).is_none() {
        let (inner, _) = labwc::section_span(&text, "libinput").expect("libinput exists");
        text.insert_str(inner, &format!("\n    <device category=\"{category}\">\n    </device>"));
    }
    labwc::set_values(&mut text, |t| device_span(t, category), &s.values(category), "      ");
    text
}

pub fn load(category: &str) -> Settings {
    parse(&std::fs::read_to_string(labwc::rc_path()).unwrap_or_default(), category)
}

/// Writes both kinds and reloads labwc.
pub fn save(all: &[(&str, &Settings)]) -> Result<(), String> {
    let path = labwc::rc_path();
    let mut text = std::fs::read_to_string(&path).unwrap_or_default();
    for (category, s) in all {
        text = with_settings(&text, category, s);
    }
    files::write_atomic(&path, &text)?;
    labwc::reconfigure()
}

/// Text for `pivos-settings mouse`.
pub fn as_text() -> String {
    let on = |b: bool| if b { "on" } else { "off" };
    let mut t = String::new();
    for (name, category) in [("mouse", MOUSE), ("touchpad", TOUCHPAD)] {
        let s = load(category);
        t += &format!(
            "{name:<9} speed {:.2}  accel {}  scroll {:.2}  natural {}  left-handed {}",
            s.speed, on(s.accel), s.scroll_factor, on(s.natural_scroll), on(s.left_handed)
        );
        if category == TOUCHPAD {
            t += &format!("  tap {}  off-while-typing {}", on(s.tap), on(s.disable_while_typing));
        }
        t.push('\n');
    }
    t + &format!("touchpad found: {}\n", if has_touchpad() { "yes" } else { "no" })
}

/// Is there a touchpad? udev marks them (the database is readable without root).
pub fn has_touchpad() -> bool {
    std::fs::read_dir("/run/udev/data")
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("c13:"))
        .any(|e| std::fs::read_to_string(e.path()).is_ok_and(|t| t.lines().any(|l| l == "E:ID_INPUT_TOUCHPAD=1")))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RC: &str = "<labwc_config>\n  <!-- <libinput><device category=\"touchpad\"><tap>no</tap></device></libinput> -->\n  <libinput>\n    <device category=\"default\">\n      <naturalScroll>yes</naturalScroll>\n    </device>\n    <device category='touchpad'>\n      <!-- <tap>no</tap> -->\n      <pointerSpeed>0.5</pointerSpeed>\n    </device>\n  </libinput>\n</labwc_config>\n";

    #[test]
    fn reads_the_right_device() {
        let t = parse(RC, TOUCHPAD);
        assert_eq!(t.speed, 0.5);
        assert!(t.tap, "a commented value is not set");
        assert!(!t.natural_scroll, "other categories do not count");
        assert_eq!(parse(RC, MOUSE), Settings::default());
    }

    #[test]
    fn writes_only_its_device() {
        let s = Settings { speed: -0.3, accel: false, natural_scroll: true, tap: false, ..Default::default() };
        let out = with_settings(RC, TOUCHPAD, &s);
        assert_eq!(parse(&out, TOUCHPAD), s);
        assert!(out.contains("<!-- <tap>no</tap> -->"));
        assert!(out.contains("<device category=\"default\">\n      <naturalScroll>yes</naturalScroll>"));
        assert_eq!(out.matches("<pointerSpeed>").count(), 1);
        let out = with_settings(&out, MOUSE, &s);
        assert_eq!(parse(&out, MOUSE).speed, -0.3);
        assert!(!out[out.find("category=\"non-touch\"").unwrap()..].split("</device>").next().unwrap().contains("<tap>"));
        assert_eq!(with_settings(&out, MOUSE, &s), out, "writing again changes nothing");
    }

    #[test]
    fn creates_the_section() {
        let out = with_settings("<labwc_config>\n</labwc_config>\n", MOUSE, &Settings::default());
        assert!(out.contains("<libinput>\n    <device category=\"non-touch\">"));
        assert_eq!(parse(&out, MOUSE), Settings::default());
        let out = with_settings("", TOUCHPAD, &Settings { tap: false, ..Default::default() });
        assert!(!parse(&out, TOUCHPAD).tap);
    }
}
