//! System theme: a palette of eight colours (dark or light) applied to every part
//! of the desktop PivOS ships, plus the standard light/dark switch for other apps.
//!
//! What a palette reaches:
//! - fully: PivOS Settings, labwc (title bars, menus, OSD), waybar, fuzzel, foot,
//!   the background colour (swaybg);
//! - other GTK apps, libadwaita apps and browsers: dark or light plus the nearest
//!   named accent (org.gnome.desktop.interface color-scheme / accent-color, and
//!   gtk-application-prefer-dark-theme for GTK 3/4). Recolouring foreign apps
//!   wholesale breaks them, so it is not done.
//!
//! Generated files live in ~/.config/pivos/theme/ and the labwc theme in
//! ~/.local/share/themes/PivOS/. User files are only ever given one include line
//! (foot.ini, fuzzel.ini) or created when missing (waybar style.css); a waybar
//! style the user wrote is left alone.
//!
//! ~/.config/pivos/theme/gtk.css is the palette for the other PivOS apps (pivos-shot,
//! pivos-player, ...): the `@define-color pv_*` lines this app uses itself. Its names
//! are a contract (README, "Where settings are stored"): adding one is fine, renaming
//! or removing one breaks those apps.

use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::{command, files, labwc};

/// The colours a person picks. Everything else is derived.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Palette {
    pub name: String,
    pub dark: bool,
    pub ground: String,  // window background
    pub surface: String, // panels, rows
    pub text: String,
    pub accent: String,  // primary buttons, selection
    pub success: String, // connected, ok
    pub warning: String,
    pub danger: String,  // errors, destructive actions
    pub values: String,  // numbers and measurements
    /// Title bar and border of the active window: "background" (like the ground),
    /// "accent", or a "#RRGGBB" of its own. Missing in older files = background.
    #[serde(default = "default_titlebar")]
    pub titlebar: String,
}

fn default_titlebar() -> String {
    "background".into()
}

pub const ROLES: &[(&str, &str)] = &[
    ("ground", "Background"),
    ("surface", "Panels"),
    ("text", "Text"),
    ("accent", "Accent"),
    ("success", "Success"),
    ("warning", "Warning"),
    ("danger", "Danger"),
    ("values", "Values"),
];

impl Palette {
    pub fn get(&self, role: &str) -> &str {
        match role {
            "ground" => &self.ground,
            "surface" => &self.surface,
            "text" => &self.text,
            "accent" => &self.accent,
            "success" => &self.success,
            "warning" => &self.warning,
            "danger" => &self.danger,
            _ => &self.values,
        }
    }

    pub fn set(&mut self, role: &str, hex: String) {
        match role {
            "ground" => self.ground = hex,
            "surface" => self.surface = hex,
            "text" => self.text = hex,
            "accent" => self.accent = hex,
            "success" => self.success = hex,
            "warning" => self.warning = hex,
            "danger" => self.danger = hex,
            _ => self.values = hex,
        }
    }
}

pub fn builtin() -> Vec<Palette> {
    vec![
        Palette {
            name: "PivOS Dark".into(),
            dark: true,
            ground: "#0D1117".into(),
            surface: "#151A22".into(),
            text: "#E6EDF3".into(),
            accent: "#1F6FEB".into(),
            success: "#56D364".into(),
            warning: "#E3B341".into(),
            danger: "#F85149".into(),
            values: "#C678DD".into(),
            titlebar: default_titlebar(),
        },
        Palette {
            name: "PivOS Light".into(),
            dark: false,
            ground: "#FFFFFF".into(),
            surface: "#F6F8FA".into(),
            text: "#1F2328".into(),
            accent: "#0969DA".into(),
            success: "#1A7F37".into(),
            warning: "#9A6700".into(),
            danger: "#CF222E".into(),
            values: "#8250DF".into(),
            titlebar: default_titlebar(),
        },
    ]
}

// ---- colour maths ----

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb(pub f64, pub f64, pub f64);

impl Rgb {
    pub fn parse(hex: &str) -> Option<Rgb> {
        let h = hex.trim().trim_start_matches('#');
        if h.len() != 6 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let c = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok().map(|v| v as f64 / 255.0);
        Some(Rgb(c(0)?, c(2)?, c(4)?))
    }

    pub fn hex(self) -> String {
        let c = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02X}{:02X}{:02X}", c(self.0), c(self.1), c(self.2))
    }

    /// Without '#', as foot and fuzzel want it.
    pub fn bare(self) -> String {
        self.hex()[1..].to_lowercase()
    }

    pub fn mix(self, other: Rgb, t: f64) -> Rgb {
        Rgb(
            self.0 + (other.0 - self.0) * t,
            self.1 + (other.1 - self.1) * t,
            self.2 + (other.2 - self.2) * t,
        )
    }

    fn luminance(self) -> f64 {
        let l = |c: f64| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
        0.2126 * l(self.0) + 0.7152 * l(self.1) + 0.0722 * l(self.2)
    }

    pub fn contrast(self, other: Rgb) -> f64 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    fn hue(self) -> Option<f64> {
        let max = self.0.max(self.1).max(self.2);
        let min = self.0.min(self.1).min(self.2);
        let d = max - min;
        if d < 0.08 {
            return None; // grey
        }
        let h = if max == self.0 {
            ((self.1 - self.2) / d).rem_euclid(6.0)
        } else if max == self.1 {
            (self.2 - self.0) / d + 2.0
        } else {
            (self.0 - self.1) / d + 4.0
        };
        Some(h * 60.0)
    }
}

const WHITE: Rgb = Rgb(1.0, 1.0, 1.0);
const BLACK: Rgb = Rgb(0.0, 0.0, 0.0);

/// Every colour the generators use, derived from a palette.
#[derive(Clone, Debug)]
pub struct Tokens {
    pub dark: bool,
    pub ground: Rgb,
    pub panel: Rgb,
    pub elevated: Rgb,
    pub seam: Rgb,
    pub seam_hi: Rgb,
    pub muted: Rgb,
    pub text: Rgb,
    pub keyword: Rgb, // accent as text (links, selection, focus)
    pub primary: Rgb, // accent as a fill
    pub primary_edge: Rgb,
    pub primary_hover: Rgb,
    pub on_primary: Rgb,
    pub knob: Rgb, // switch and slider handles
    pub hover: Rgb,
    pub pressed: Rgb,
    pub edge_hover: Rgb,
    pub success: Rgb,
    pub warning: Rgb,
    pub danger: Rgb,
    pub values: Rgb,
    pub title_bg: Rgb, // active window title bar and border
    pub title_fg: Rgb, // its text and buttons
}

impl Tokens {
    pub fn from(p: &Palette) -> Tokens {
        let fallback = &builtin()[if p.dark { 0 } else { 1 }];
        let c = |role: &str| Rgb::parse(p.get(role)).or(Rgb::parse(fallback.get(role))).unwrap();
        let (ground, panel, text, accent) = (c("ground"), c("surface"), c("text"), c("accent"));
        let elevated = panel.mix(text, 0.05);
        // the accent as text must stay readable on the ground
        let mut keyword = accent;
        let toward = if p.dark { WHITE } else { BLACK };
        let mut t = 0.0;
        while keyword.contrast(ground) < 4.5 && t < 1.0 {
            t += 0.05;
            keyword = accent.mix(toward, t);
        }
        let on_primary = if WHITE.contrast(accent) >= BLACK.contrast(accent) { WHITE } else { BLACK };
        Tokens {
            dark: p.dark,
            ground,
            panel,
            elevated,
            seam: ground.mix(text, 0.13),
            seam_hi: ground.mix(text, 0.18),
            muted: {
                // secondary text: as quiet as allowed, at least 4.5:1 on the ground
                let mut m = ground.mix(text, 0.55);
                let mut k = 0.55;
                while m.contrast(ground) < 4.5 && k < 1.0 {
                    k += 0.03;
                    m = ground.mix(text, k);
                }
                m
            },
            text,
            keyword,
            primary: accent,
            primary_edge: accent.mix(toward, 0.18),
            primary_hover: accent.mix(toward, 0.1),
            on_primary,
            knob: if p.dark { text } else { WHITE },
            hover: elevated.mix(text, 0.04),
            pressed: elevated.mix(text, 0.08),
            edge_hover: ground.mix(text, 0.24),
            success: c("success"),
            warning: c("warning"),
            danger: c("danger"),
            values: c("values"),
            title_bg: match p.titlebar.as_str() {
                "accent" => accent,
                hex => Rgb::parse(hex).unwrap_or(ground),
            },
            title_fg: {
                let bg = match p.titlebar.as_str() {
                    "accent" => accent,
                    hex => Rgb::parse(hex).unwrap_or(ground),
                };
                if bg == ground || text.contrast(bg) >= 4.5 {
                    text
                } else if WHITE.contrast(bg) >= BLACK.contrast(bg) {
                    WHITE
                } else {
                    BLACK
                }
            },
        }
    }

    /// Problems worth telling the person before they apply.
    pub fn warnings(&self) -> Vec<String> {
        let mut w = Vec::new();
        if self.text.contrast(self.ground) < 4.5 {
            w.push(format!(
                "Text on the background has contrast {:.1}:1, below 4.5:1: hard to read.",
                self.text.contrast(self.ground)
            ));
        }
        if self.text.contrast(self.panel) < 4.5 {
            w.push("Text on panels is hard to read (contrast below 4.5:1).".into());
        }
        if self.on_primary.contrast(self.primary) < 3.0 {
            w.push("Button text on the accent colour is hard to read.".into());
        }
        let ground_dark = self.ground.luminance() < 0.2;
        if ground_dark != self.dark {
            w.push(if self.dark {
                "Marked dark, but the background is light.".into()
            } else {
                "Marked light, but the background is dark.".into()
            });
        }
        w
    }
}

// ---- storage ----

pub fn theme_dir() -> PathBuf {
    files::config_home().join("pivos/theme")
}

fn palettes_dir() -> PathBuf {
    files::config_home().join("pivos/palettes")
}

fn current_file() -> PathBuf {
    files::config_home().join("pivos/theme.json")
}

#[derive(Serialize, Deserialize)]
struct Current {
    palette: Palette,
}

/// The built-in palettes, then the user's.
pub fn all() -> Vec<Palette> {
    let mut v = builtin();
    v.extend(custom());
    v
}

/// The palette called `name` (any case).
pub fn find(name: &str) -> Option<Palette> {
    all().into_iter().find(|p| p.name.eq_ignore_ascii_case(name))
}

/// User palettes, sorted by name.
pub fn custom() -> Vec<Palette> {
    let mut v: Vec<Palette> = std::fs::read_dir(palettes_dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| serde_json::from_str(&std::fs::read_to_string(e.path()).ok()?).ok())
        .collect();
    v.sort_by_key(|p: &Palette| p.name.to_lowercase());
    v
}

fn file_name(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect();
    format!("{}.json", s.trim_matches('-').to_lowercase())
}

pub fn save_custom(p: &Palette) -> Result<(), String> {
    let text = serde_json::to_string_pretty(p).map_err(|e| e.to_string())?;
    files::write_atomic(&palettes_dir().join(file_name(&p.name)), &(text + "\n"))
}

pub fn delete_custom(name: &str) -> Result<(), String> {
    let path = palettes_dir().join(file_name(name));
    std::fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Checks a palette read from a file: name present, colours valid, title bar valid.
pub fn validate(p: &Palette) -> Result<(), String> {
    if p.name.trim().is_empty() {
        return Err("the palette has no name".into());
    }
    for (role, label) in ROLES {
        if Rgb::parse(p.get(role)).is_none() {
            return Err(format!("{label}: \"{}\" is not a #RRGGBB colour", p.get(role)));
        }
    }
    if p.titlebar != "background" && p.titlebar != "accent" && Rgb::parse(&p.titlebar).is_none() {
        return Err(format!("title bar: \"{}\" is not background, accent or #RRGGBB", p.titlebar));
    }
    Ok(())
}

/// Writes a palette to a file to share it (the same JSON as in ~/.config/pivos/palettes).
pub fn export(p: &Palette, path: &Path) -> Result<(), String> {
    let text = serde_json::to_string_pretty(p).map_err(|e| e.to_string())?;
    std::fs::write(path, text + "\n").map_err(|e| format!("{}: {e}", path.display()))
}

/// Reads a shared palette and saves it as a custom one. A name that is taken
/// (built-in or custom) gets a number. Returns the saved palette.
pub fn import(path: &Path) -> Result<Palette, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut p: Palette =
        serde_json::from_str(&text).map_err(|e| format!("{}: not a PivOS palette ({e})", path.display()))?;
    p.name = p.name.trim().to_string();
    validate(&p)?;
    let taken: Vec<String> = all().iter().map(|q| q.name.to_lowercase()).collect();
    if taken.contains(&p.name.to_lowercase()) {
        let base = p.name.clone();
        p.name = (2..).map(|i| format!("{base} {i}")).find(|n| !taken.contains(&n.to_lowercase())).unwrap();
    }
    save_custom(&p)?;
    Ok(p)
}

/// Whether a theme was ever applied on this system.
pub fn is_applied() -> bool {
    current_file().exists()
}

/// The applied palette (PivOS Dark when none was applied yet).
pub fn current() -> Palette {
    std::fs::read_to_string(current_file())
        .ok()
        .and_then(|t| serde_json::from_str::<Current>(&t).ok())
        .map(|c| c.palette)
        .unwrap_or_else(|| builtin().remove(0))
}

thread_local! {
    static TOKENS: RefCell<Option<Tokens>> = const { RefCell::new(None) };
}

/// Tokens of the applied palette, cached for drawing code.
pub fn tokens() -> Tokens {
    TOKENS.with(|t| t.borrow_mut().get_or_insert_with(|| Tokens::from(&current())).clone())
}

fn set_cached(t: &Tokens) {
    TOKENS.with(|c| *c.borrow_mut() = Some(t.clone()));
}

// ---- generators ----

const HEADER: &str = "Generated by PivOS Settings (Appearance), rewritten on every theme change";

/// The token names and colours, in the order of the files. The names are shared with
/// the other PivOS apps through gtk.css: never rename or remove one.
fn token_rows(t: &Tokens) -> [(&'static str, Rgb); 20] {
    [
        ("pv_ground", t.ground),
        ("pv_panel", t.panel),
        ("pv_elevated", t.elevated),
        ("pv_seam", t.seam),
        ("pv_seam_hi", t.seam_hi),
        ("pv_muted", t.muted),
        ("pv_text", t.text),
        ("pv_keyword", t.keyword),
        ("pv_primary", t.primary),
        ("pv_primary_edge", t.primary_edge),
        ("pv_primary_hover", t.primary_hover),
        ("pv_on_primary", t.on_primary),
        ("pv_knob", t.knob),
        ("pv_hover", t.hover),
        ("pv_pressed", t.pressed),
        ("pv_edge_hover", t.edge_hover),
        ("pv_string", t.success),
        ("pv_number", t.values),
        ("pv_warning", t.warning),
        ("pv_danger", t.danger),
    ]
}

/// @define-color lines for the app's own style.css tokens.
pub fn app_css_tokens(t: &Tokens) -> String {
    token_rows(t).iter().map(|(n, c)| format!("@define-color {n} {};\n", c.hex())).collect()
}

/// ~/.config/pivos/theme/gtk.css: the palette for the other PivOS apps.
fn gtk_css(t: &Tokens) -> String {
    format!(
        "/* {HEADER}.\n   The PivOS palette for GTK apps: load it as a CSS provider and use the pv_* names.\n   \
         Names are stable (new ones may be added); colours change with the palette. */\n{}",
        app_css_tokens(t)
    )
}

/// Writes gtk.css into `dir` (the theme folder).
fn write_gtk_css(dir: &Path, t: &Tokens) -> Result<(), String> {
    files::write_atomic(&dir.join("gtk.css"), &gtk_css(t))
}

fn labwc_themerc(t: &Tokens) -> String {
    let h = |c: Rgb| c.hex();
    format!(
        "# {HEADER}\n\
         border.width: 1\n\
         window.active.border.color: {title_border}\n\
         window.inactive.border.color: {seam}\n\
         window.active.title.bg.color: {title_bg}\n\
         window.inactive.title.bg.color: {ground}\n\
         window.active.label.text.color: {title_fg}\n\
         window.inactive.label.text.color: {muted}\n\
         window.active.button.unpressed.image.color: {title_fg}\n\
         window.inactive.button.unpressed.image.color: {muted}\n\
         window.button.hover.bg.color: {elevated}\n\
         window.active.indicator.toggled-keybind.color: {danger}\n\
         menu.border.color: {seam_hi}\n\
         menu.items.bg.color: {panel}\n\
         menu.items.text.color: {text}\n\
         menu.items.active.bg.color: {primary}\n\
         menu.items.active.text.color: {on_primary}\n\
         menu.separator.color: {seam}\n\
         menu.title.bg.color: {ground}\n\
         menu.title.text.color: {muted}\n\
         osd.bg.color: {panel}\n\
         osd.border.color: {seam_hi}\n\
         osd.label.text.color: {text}\n\
         osd.window-switcher.style-classic.item.active.border.color: {keyword}\n\
         osd.window-switcher.style-thumbnail.item.active.border.color: {keyword}\n\
         snapping.overlay.region.bg.color: {primary}40\n\
         snapping.overlay.edge.bg.color: {primary}40\n",
        seam_hi = h(t.seam_hi),
        title_bg = h(t.title_bg),
        title_fg = h(t.title_fg),
        title_border = h(if t.title_bg == t.ground { t.seam_hi } else { t.title_bg }),
        seam = h(t.seam),
        ground = h(t.ground),
        text = h(t.text),
        muted = h(t.muted),
        elevated = h(t.elevated),
        danger = h(t.danger),
        panel = h(t.panel),
        primary = h(t.primary),
        on_primary = h(t.on_primary),
        keyword = h(t.keyword),
    )
}

fn waybar_css(t: &Tokens) -> String {
    // every module is its own cell: panel fill, 1 px seam, gap between cells; values in mono
    format!(
        "/* {HEADER}. To style waybar yourself, replace ~/.config/waybar/style.css. */\n\
@define-color bar_bg {ground};\n@define-color bar_fg {text};\n@define-color bar_muted {muted};\n\
@define-color bar_seam {seam};\n@define-color bar_cell {panel};\n@define-color bar_cell_hover {elevated};\n\
@define-color bar_accent {keyword};\n@define-color bar_ok {ok};\n@define-color bar_warn {warn};\n@define-color bar_crit {danger};\n\
* {{ font-family: \"Adwaita Mono\", FontAwesome, monospace; font-size: 12px; border: none; border-radius: 0; min-height: 0; }}\n\
window#waybar {{ background-color: @bar_bg; color: @bar_fg; border-bottom: 1px solid @bar_seam; }}\n\
tooltip {{ background-color: @bar_cell; border: 1px solid @bar_seam; border-radius: 4px; }}\n\
tooltip label {{ color: @bar_fg; font-family: \"Adwaita Sans\", sans-serif; }}\n\
\n/* cells */\n\
.modules-left > widget > *, .modules-center > widget > *, .modules-right > widget > * {{\n\
  background-color: @bar_cell; color: @bar_fg; border: 1px solid @bar_seam; border-radius: 4px;\n\
  padding: 0 10px; margin: 4px 0 4px 6px;\n}}\n\
.modules-right > widget:last-child > * {{ margin-right: 6px; }}\n\
.modules-left > widget > *:hover, .modules-right > widget > *:hover {{ background-color: @bar_cell_hover; }}\n\
/* empty or idle modules recede */\n\
#mpd.disconnected, #mpd.stopped, #idle_inhibitor.deactivated, #pulseaudio.muted, #wireplumber.muted {{ color: @bar_muted; }}\n\
\n/* workspaces: buttons inside one cell, the current one marked */\n\
#workspaces {{ padding: 0 2px; }}\n\
#workspaces button {{ padding: 0 8px; color: @bar_muted; background: transparent; box-shadow: none; border-radius: 3px; }}\n\
#workspaces button:hover {{ background: @bar_cell_hover; color: @bar_fg; }}\n\
#workspaces button.active, #workspaces button.focused {{ color: @bar_accent; box-shadow: inset 0 -2px @bar_accent; }}\n\
#workspaces button.urgent {{ color: @bar_crit; }}\n\
\n/* the clock is the one cell read at a glance */\n\
#clock {{ color: @bar_accent; border-color: @bar_accent; }}\n\
\n/* state colours only where they report something */\n\
#network:not(.disconnected) {{ color: @bar_fg; }}\n\
#network.disconnected {{ color: @bar_crit; border-color: @bar_crit; }}\n\
#battery.charging, #battery.plugged {{ color: @bar_ok; }}\n\
#battery.warning:not(.charging), #cpu.warning, #memory.warning, #temperature.warning {{ color: @bar_warn; border-color: @bar_warn; }}\n\
#battery.critical:not(.charging), #temperature.critical, #cpu.critical, #memory.critical {{ color: @bar_crit; border-color: @bar_crit; }}\n\
#tray > .needs-attention {{ background-color: @bar_crit; }}\n",
        ground = t.ground.hex(),
        text = t.text.hex(),
        muted = t.muted.hex(),
        seam = t.seam_hi.hex(),
        panel = t.panel.hex(),
        elevated = t.elevated.hex(),
        keyword = t.keyword.hex(),
        ok = t.success.hex(),
        warn = t.warning.hex(),
        danger = t.danger.hex(),
    )
}

fn foot_ini(t: &Tokens) -> String {
    // the 16 ANSI colours from the palette's roles
    let cyan = t.keyword.mix(t.success, 0.5);
    let (black, white) = if t.dark { (t.elevated, t.text.mix(t.ground, 0.2)) } else { (t.text, t.panel) };
    let bright = |c: Rgb| c.mix(if t.dark { WHITE } else { BLACK }, 0.15);
    let regular = [black, t.danger, t.success, t.warning, t.keyword, t.values, cyan, white];
    let mut s = format!(
        "# {HEADER}\ninitial-color-theme={}\n\n[colors-{}]\nbackground={}\nforeground={}\nselection-background={}\nselection-foreground={}\n",
        if t.dark { "dark" } else { "light" },
        if t.dark { "dark" } else { "light" },
        t.ground.bare(),
        t.text.bare(),
        t.primary.bare(),
        t.on_primary.bare(),
    );
    for (i, c) in regular.iter().enumerate() {
        s += &format!("regular{i}={}\n", c.bare());
    }
    for (i, c) in regular.iter().enumerate() {
        let b = if i == 0 { t.muted } else { bright(*c) };
        s += &format!("bright{i}={}\n", b.bare());
    }
    s
}

fn fuzzel_ini(t: &Tokens) -> String {
    let a = |c: Rgb| format!("{}ff", c.bare());
    format!(
        "# {HEADER}\n[colors]\nbackground={}\ntext={}\nprompt={}\nplaceholder={}\ninput={}\nmatch={}\nselection={}\nselection-text={}\nselection-match={}\ncounter={}\nborder={}\n",
        a(t.panel),
        a(t.text),
        a(t.muted),
        a(t.muted),
        a(t.text),
        a(t.keyword),
        a(t.primary),
        a(t.on_primary),
        a(t.on_primary),
        a(t.muted),
        a(t.seam_hi),
    )
}

/// The nearest of the accent colours GNOME/libadwaita and the portal know.
pub fn named_accent(c: Rgb) -> &'static str {
    let Some(h) = c.hue() else { return "slate" };
    let named = [
        ("red", 355.0),
        ("orange", 25.0),
        ("yellow", 45.0),
        ("green", 130.0),
        ("teal", 185.0),
        ("blue", 215.0),
        ("purple", 285.0),
        ("pink", 330.0),
    ];
    let dist = |a: f64, b: f64| ((a - b + 540.0) % 360.0 - 180.0).abs();
    named
        .iter()
        .min_by(|x, y| dist(h, x.1).total_cmp(&dist(h, y.1)))
        .map(|x| x.0)
        .unwrap_or("blue")
}

// ---- applying ----

/// Adds `line` as the first line of a user's file unless it is already there.
/// A missing file is created with only that line. Nothing else is changed.
fn ensure_line(path: &Path, line: &str) -> Result<(), String> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    if text.lines().any(|l| l.trim() == line) {
        return Ok(());
    }
    files::write_atomic(path, &format!("{line}\n{text}"))
}

/// Sets key=value under [Settings] of a GTK settings.ini, keeping the rest.
fn set_gtk_setting(path: &Path, key: &str, value: &str) -> Result<(), String> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    files::write_atomic(path, &files::ini_set(&text, "Settings", key, value))
}

/// Writes every generated file and tells the running programs. Returns notes
/// about parts that were skipped (missing programs, the user's own files).
pub fn apply(p: &Palette) -> Result<Vec<String>, String> {
    let t = Tokens::from(p);
    let mut notes = Vec::new();
    let dir = theme_dir();
    let write = |name: &str, text: &str| files::write_atomic(&dir.join(name), text);

    let current = serde_json::to_string_pretty(&Current { palette: p.clone() }).map_err(|e| e.to_string())?;
    files::write_atomic(&current_file(), &(current + "\n"))?;
    write("background", &(t.ground.hex() + "\n"))?;
    // the other PivOS apps read the palette from here
    write_gtk_css(&dir, &t)?;

    // labwc: own theme directory, selected in rc.xml
    files::write_atomic(&files::home().join(".local/share/themes/PivOS/labwc/themerc"), &labwc_themerc(&t))?;
    labwc::set_rc_theme_name("PivOS")?;

    // foot and fuzzel: our file, included from theirs
    write("foot.ini", &foot_ini(&t))?;
    ensure_line(&files::config_home().join("foot/foot.ini"), &format!("include={}", dir.join("foot.ini").display()))?;
    write("fuzzel.ini", &fuzzel_ini(&t))?;
    ensure_line(&files::config_home().join("fuzzel/fuzzel.ini"), &format!("include={}", dir.join("fuzzel.ini").display()))?;

    // waybar: a complete style; only installed where the user has none of their own
    write("waybar.css", &waybar_css(&t))?;
    let wb = files::config_home().join("waybar/style.css");
    let ours = format!("/* {HEADER} */\n@import url(\"file://{}\");\n", dir.join("waybar.css").display());
    match std::fs::read_to_string(&wb) {
        Err(_) => files::write_atomic(&wb, &ours)?,
        Ok(text) if text.contains(HEADER) => {}
        Ok(_) => notes.push("waybar has your own style.css, it was left as it is".into()),
    }

    // other applications: dark/light and the nearest named accent
    let pref = if t.dark { "true" } else { "false" };
    for v in ["gtk-3.0", "gtk-4.0"] {
        set_gtk_setting(&files::config_home().join(v).join("settings.ini"), "gtk-application-prefer-dark-theme", pref)?;
    }
    let scheme = if t.dark { "prefer-dark" } else { "prefer-light" };
    let gs = |k: &str, v: &str| {
        command::run("gsettings", &["set", "org.gnome.desktop.interface", k, v]).is_ok()
    };
    if !gs("color-scheme", scheme) {
        notes.push("gsettings not available: other apps keep their light/dark choice".into());
    } else {
        gs("accent-color", named_accent(t.primary));
    }

    // running programs pick it up now
    let _ = labwc::reconfigure();
    let _ = command::run("pkill", &["-SIGUSR2", "-x", "waybar"]);
    restart_swaybg(&t.ground.hex());
    set_cached(&t);
    Ok(notes)
}

/// Replaces a running swaybg (solid colour) with one in the new colour.
fn restart_swaybg(color: &str) {
    let running = command::run("pgrep", &["-x", "swaybg"]).is_ok();
    if !running {
        return;
    }
    let _ = command::run("pkill", &["-x", "swaybg"]);
    let _ = Command::new("setsid")
        .args(["swaybg", "-c", color])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

/// `pivos-settings theme ensure` (labwc autostart, before swaybg and waybar): on the
/// first login applies the default palette to everything, so the includes and the
/// background colour always have their files.
pub fn ensure() -> Result<String, String> {
    if current_file().exists() && theme_dir().join("background").exists() {
        // set up before gtk.css existed: only that file, nothing else changes
        if !theme_dir().join("gtk.css").exists() {
            write_gtk_css(&theme_dir(), &Tokens::from(&current()))?;
            return Ok("theme already set up; wrote gtk.css for the other PivOS apps".into());
        }
        return Ok("theme already set up".into());
    }
    let p = current();
    let notes = apply(&p)?;
    Ok(format!("theme {} applied{}", p.name, notes.iter().map(|n| format!("; {n}")).collect::<String>()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours() {
        let c = Rgb::parse("#0D1117").unwrap();
        assert_eq!(c.hex(), "#0D1117");
        assert_eq!(c.bare(), "0d1117");
        assert!(Rgb::parse("#12345").is_none());
        assert!((WHITE.contrast(BLACK) - 21.0).abs() < 0.01);
    }

    #[test]
    fn builtins_are_readable() {
        for p in builtin() {
            let t = Tokens::from(&p);
            assert!(t.warnings().is_empty(), "{}: {:?}", p.name, t.warnings());
            assert!(t.keyword.contrast(t.ground) >= 4.5);
            assert!(t.muted.contrast(t.ground) >= 4.5, "{} muted", p.name);
        }
    }

    #[test]
    fn titlebar_and_files() {
        let mut p = builtin().remove(0);
        p.titlebar = "accent".into();
        let t = Tokens::from(&p);
        assert_eq!(t.title_bg, t.primary);
        assert!(t.title_fg.contrast(t.title_bg) >= 4.5);
        assert!(labwc_themerc(&t).contains("window.active.title.bg.color: #1F6FEB"));
        p.titlebar = "#zz".into();
        assert!(validate(&p).is_err());
        // older files without "titlebar" still load
        let old = r##"{"name":"X","dark":true,"ground":"#000000","surface":"#111111","text":"#FFFFFF",
            "accent":"#0000FF","success":"#00FF00","warning":"#FFFF00","danger":"#FF0000","values":"#FF00FF"}"##;
        let q: Palette = serde_json::from_str(old).unwrap();
        assert_eq!(q.titlebar, "background");
        assert!(validate(&q).is_ok());
    }

    #[test]
    fn palette_file_for_other_apps() {
        let t = Tokens::from(&builtin().remove(0));
        let css = gtk_css(&t);
        assert!(css.starts_with("/* ") && css.contains(HEADER));
        let lines: Vec<&str> = css.lines().filter(|l| l.starts_with("@define-color")).collect();
        let names: Vec<&str> = token_rows(&t).iter().map(|(n, _)| *n).collect();
        assert_eq!(lines.len(), names.len());
        for name in &names {
            assert_eq!(css.matches(&format!("@define-color {name} ")).count(), 1, "{name}");
        }
        // every line: @define-color NAME #RRGGBB;
        for l in &lines {
            let parts: Vec<&str> = l.split_whitespace().collect();
            assert_eq!(parts.len(), 3, "{l}");
            assert!(parts[1].starts_with("pv_"), "{l}");
            let hex = parts[2].strip_suffix(';').expect("ends with ;");
            assert!(Rgb::parse(hex).is_some(), "{l}");
        }
        // what pivos-settings uses itself, so both always agree
        assert!(css.ends_with(&app_css_tokens(&t)));
        // written into the given folder only (never the real ~/.config)
        let dir = std::env::temp_dir().join(format!("pivos-gtk-css-{}", std::process::id()));
        write_gtk_css(&dir, &t).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("gtk.css")).unwrap(), css);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn accents() {
        assert_eq!(named_accent(Rgb::parse("#1F6FEB").unwrap()), "blue");
        assert_eq!(named_accent(Rgb::parse("#E62D42").unwrap()), "red");
        assert_eq!(named_accent(Rgb::parse("#3A944A").unwrap()), "green");
        assert_eq!(named_accent(Rgb::parse("#777777").unwrap()), "slate");
    }

    #[test]
    fn gtk_settings_edit() {
        let dir = std::env::temp_dir().join(format!("pivos-theme-test-{}", std::process::id()));
        let p = dir.join("settings.ini");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&p, "[Settings]\ngtk-font-name=Sans 11\ngtk-application-prefer-dark-theme=false\n").unwrap();
        set_gtk_setting(&p, "gtk-application-prefer-dark-theme", "true").unwrap();
        let t = std::fs::read_to_string(&p).unwrap();
        assert_eq!(t, "[Settings]\ngtk-font-name=Sans 11\ngtk-application-prefer-dark-theme=true\n");
        std::fs::remove_file(&p).unwrap();
        set_gtk_setting(&p, "a", "1").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "[Settings]\na=1\n");
        ensure_line(&p, "include=x").unwrap();
        ensure_line(&p, "include=x").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "include=x\n[Settings]\na=1\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
