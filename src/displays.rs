//! Displays backend: reads outputs with `wlr-randr --json`, applies a layout with
//! `wlr-randr` (one atomic wlr-output-management request, so a bad layout is
//! refused as a whole) and keeps the saved layout in ~/.config/pivos/displays.json.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use crate::xprimary;

#[derive(Deserialize, Clone, Debug)]
pub struct Mode {
    pub width: i32,
    pub height: i32,
    pub refresh: f64,
    #[serde(default)]
    pub preferred: bool,
    #[serde(default)]
    pub current: bool,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Pos {
    pub x: i32,
    pub y: i32,
}

/// One output as the compositor reports it.
#[derive(Deserialize, Clone, Debug)]
pub struct Output {
    pub name: String,
    #[serde(default)]
    pub make: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub serial: Option<String>,
    pub enabled: bool,
    #[serde(default)]
    pub modes: Vec<Mode>,
    #[serde(default)]
    pub position: Option<Pos>,
    #[serde(default)]
    pub transform: Option<String>,
    #[serde(default)]
    pub scale: Option<f64>,
    #[serde(default)]
    pub adaptive_sync: Option<bool>,
}

impl Output {
    /// Identifies the monitor itself (not the port it is plugged into).
    pub fn id(&self) -> String {
        let parts: Vec<&str> = [&self.make, &self.model, &self.serial]
            .iter()
            .filter_map(|p| p.as_deref())
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .collect();
        parts.join(" ")
    }

    /// Human readable name: "Samsung Electric Company LS27DG30X" -> as reported.
    pub fn label(&self) -> String {
        let make_model: Vec<&str> = [&self.make, &self.model]
            .iter()
            .filter_map(|p| p.as_deref())
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .collect();
        if make_model.is_empty() {
            self.name.clone()
        } else {
            format!("{} ({})", make_model.join(" "), self.name)
        }
    }

    pub fn current_mode(&self) -> Option<&Mode> {
        self.modes.iter().find(|m| m.current)
    }

    pub fn preferred_mode(&self) -> Option<&Mode> {
        self.modes.iter().find(|m| m.preferred).or(self.modes.first())
    }

    /// Highest refresh rate available for a resolution.
    pub fn max_refresh(&self, width: i32, height: i32) -> Option<f64> {
        self.modes
            .iter()
            .filter(|m| m.width == width && m.height == height)
            .map(|m| m.refresh)
            .fold(None, |acc, r| Some(acc.map_or(r, |a: f64| a.max(r))))
    }

    pub fn has_mode(&self, width: i32, height: i32, refresh: f64) -> bool {
        self.modes
            .iter()
            .any(|m| m.width == width && m.height == height && (m.refresh - refresh).abs() < 0.01)
    }

    pub fn to_conf(&self) -> OutputConf {
        let mode = self.current_mode().or(self.preferred_mode());
        let pos = self.position.clone().unwrap_or_default();
        OutputConf {
            name: self.name.clone(),
            id: self.id(),
            enabled: self.enabled,
            width: mode.map_or(0, |m| m.width),
            height: mode.map_or(0, |m| m.height),
            refresh: mode.map_or(0.0, |m| m.refresh),
            x: pos.x,
            y: pos.y,
            transform: self.transform.clone().unwrap_or_else(|| "normal".into()),
            scale: self.scale.unwrap_or(1.0),
            adaptive_sync: self.adaptive_sync.unwrap_or(false),
            primary: false,
        }
    }

    pub fn summary(&self) -> String {
        if !self.enabled {
            return format!("{:<10} off  {}", self.name, self.label());
        }
        let c = self.to_conf();
        format!(
            "{:<10} {}x{}@{:.2}Hz  pos {},{}  transform {}  scale {}  vrr {}  {}",
            c.name,
            c.width,
            c.height,
            c.refresh,
            c.x,
            c.y,
            c.transform,
            c.scale,
            if c.adaptive_sync { "on" } else { "off" },
            self.label()
        )
    }
}

/// The state we set for one output; also what is saved.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct OutputConf {
    /// connector name (DP-2), can change when the cable moves to another port
    pub name: String,
    /// make + model + serial, used to find the monitor again
    pub id: String,
    pub enabled: bool,
    pub width: i32,
    pub height: i32,
    pub refresh: f64,
    pub x: i32,
    pub y: i32,
    pub transform: String,
    pub scale: f64,
    pub adaptive_sync: bool,
    /// XWayland primary output (X11 games treat it as monitor 0)
    #[serde(default)]
    pub primary: bool,
}

impl OutputConf {
    pub fn rotated(&self) -> bool {
        matches!(self.transform.as_str(), "90" | "270" | "flipped-90" | "flipped-270")
    }

    /// Size in the layout (after rotation and scale).
    pub fn logical_size(&self) -> (i32, i32) {
        let (w, h) = if self.rotated() {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        };
        let s = if self.scale > 0.0 { self.scale } else { 1.0 };
        ((w as f64 / s).round() as i32, (h as f64 / s).round() as i32)
    }
}

#[derive(Serialize, Deserialize, Default, Debug)]
pub struct Config {
    #[serde(default)]
    pub outputs: Vec<OutputConf>,
}

pub const TRANSFORMS: &[(&str, &str)] = &[
    ("normal", "Landscape"),
    ("90", "Portrait (rotated right)"),
    ("180", "Landscape (upside down)"),
    ("270", "Portrait (rotated left)"),
    ("flipped", "Landscape, mirrored"),
    ("flipped-90", "Portrait right, mirrored"),
    ("flipped-180", "Upside down, mirrored"),
    ("flipped-270", "Portrait left, mirrored"),
];

pub fn config_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")
        });
    base.join("pivos/displays.json")
}

pub fn load_config() -> Result<Option<Config>, String> {
    let path = config_path();
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text)
            .map(Some)
            .map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

pub fn save_config(cfg: &Config) -> Result<(), String> {
    let path = config_path();
    let err = |e: std::io::Error| format!("{}: {e}", path.display());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(err)?;
    }
    let text = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    // write + rename, so a crash never leaves a half written file
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text + "\n").map_err(err)?;
    std::fs::rename(&tmp, &path).map_err(err)
}

pub fn query() -> Result<Vec<Output>, String> {
    let out = Command::new("wlr-randr")
        .arg("--json")
        .output()
        .map_err(|e| format!("cannot run wlr-randr ({e}); is the wlr-randr package installed?"))?;
    if !out.status.success() {
        return Err(format!(
            "wlr-randr failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    serde_json::from_slice(&out.stdout).map_err(|e| format!("cannot parse wlr-randr output: {e}"))
}

/// Moves the layout so its top left corner is 0,0. Negative positions work in
/// labwc, but X11 games and XWayland handle them badly.
pub fn normalize(confs: &mut [OutputConf]) {
    let enabled = confs.iter().filter(|c| c.enabled);
    let min_x = enabled.clone().map(|c| c.x).min().unwrap_or(0);
    let min_y = enabled.map(|c| c.y).min().unwrap_or(0);
    for c in confs.iter_mut() {
        c.x -= min_x;
        c.y -= min_y;
    }
}

pub fn wlr_args(confs: &[OutputConf]) -> Vec<String> {
    let mut a = Vec::new();
    for c in confs {
        a.push("--output".into());
        a.push(c.name.clone());
        if !c.enabled {
            a.push("--off".into());
            continue;
        }
        a.push("--on".into());
        a.push("--mode".into());
        // virtual outputs (headless, some VMs) report 0 Hz, which wlr-randr refuses
        a.push(if c.refresh > 0.0 {
            format!("{}x{}@{:.6}Hz", c.width, c.height, c.refresh)
        } else {
            format!("{}x{}", c.width, c.height)
        });
        a.push("--pos".into());
        a.push(format!("{},{}", c.x, c.y));
        a.push("--transform".into());
        a.push(c.transform.clone());
        a.push("--scale".into());
        a.push(format!("{}", c.scale));
        a.push("--adaptive-sync".into());
        a.push(if c.adaptive_sync { "enabled" } else { "disabled" }.into());
    }
    a
}

/// Applies a layout. `dry_run` only asks the compositor whether it would accept it.
pub fn apply(confs: &[OutputConf], dry_run: bool) -> Result<(), String> {
    if !confs.iter().any(|c| c.enabled) {
        return Err("at least one display must stay on".into());
    }
    let mut confs = confs.to_vec();
    normalize(&mut confs);
    let mut cmd = Command::new("wlr-randr");
    if dry_run {
        cmd.arg("--dryrun");
    }
    let out = cmd
        .args(wlr_args(&confs))
        .output()
        .map_err(|e| format!("cannot run wlr-randr: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let msg = if msg.is_empty() {
            "the compositor refused this configuration".to_string()
        } else {
            msg
        };
        // wlroots only says "failed to apply configuration": find out what it was
        match explain_refusal(&confs) {
            Some(why) => Err(format!("{msg}: {why}")),
            None => Err(msg),
        }
    }
}

fn dry_run_ok(confs: &[OutputConf]) -> bool {
    Command::new("wlr-randr")
        .arg("--dryrun")
        .args(wlr_args(confs))
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Tests each output alone, then without each risky setting, to name the cause.
fn explain_refusal(confs: &[OutputConf]) -> Option<String> {
    let mut reasons = Vec::new();
    for c in confs.iter().filter(|c| c.enabled) {
        if dry_run_ok(std::slice::from_ref(c)) {
            continue;
        }
        let variants: [(&str, Box<dyn Fn(&mut OutputConf)>); 3] = [
            ("adaptive sync (VRR) is not supported", Box::new(|c| c.adaptive_sync = false)),
            ("this scale is not accepted", Box::new(|c| c.scale = 1.0)),
            ("this rotation is not accepted", Box::new(|c| c.transform = "normal".into())),
        ];
        let reason = variants.iter().find_map(|(why, change)| {
            let mut t = c.clone();
            change(&mut t);
            (t != *c && dry_run_ok(&[t])).then_some(*why)
        });
        reasons.push(format!(
            "{}: {}",
            c.name,
            reason.unwrap_or("this mode is refused (cable or port bandwidth? driver?)")
        ));
    }
    if reasons.is_empty() {
        // each output works alone, together they don't
        return if confs.iter().filter(|c| c.enabled).count() > 1 {
            Some("each display works alone but not all together (GPU limit on connected displays or bandwidth)".into())
        } else {
            None
        };
    }
    Some(reasons.join("; "))
}

/// Matches saved outputs to the connected ones: by monitor id when it is unique,
/// otherwise by connector name. Returns (matched configs, saved outputs not connected).
pub fn match_saved(saved: &[OutputConf], current: &[Output]) -> (Vec<OutputConf>, Vec<String>) {
    let mut matched = Vec::new();
    let mut missing = Vec::new();
    for s in saved {
        let by_id: Vec<&Output> = if s.id.is_empty() {
            Vec::new()
        } else {
            current.iter().filter(|o| o.id() == s.id).collect()
        };
        let found = if by_id.len() == 1 {
            Some(by_id[0])
        } else {
            current.iter().find(|o| o.name == s.name)
        };
        let Some(o) = found else {
            missing.push(format!("{} ({})", s.name, s.id));
            continue;
        };
        let mut c = s.clone();
        c.name = o.name.clone();
        // a saved mode the monitor no longer offers (other cable, other port): use its preferred one
        if c.enabled && !o.has_mode(c.width, c.height, c.refresh) {
            if let Some(m) = o.preferred_mode() {
                c.width = m.width;
                c.height = m.height;
                c.refresh = m.refresh;
            }
        }
        matched.push(c);
    }
    (matched, missing)
}

/// `pivos-settings displays apply` (the saved layout at login) and pivos-displayd (after a
/// monitor is connected). `xwayland_wait`: how long to retry the X11 primary output while
/// Xwayland may still be starting.
pub fn apply_saved(xwayland_wait: Duration) -> Result<String, String> {
    let Some(cfg) = load_config()? else {
        return Ok(format!("no saved layout ({})", config_path().display()));
    };
    let current = query()?;
    let (matched, missing) = match_saved(&cfg.outputs, &current);
    if matched.is_empty() {
        return Ok("none of the saved displays is connected, nothing changed".into());
    }
    apply(&matched, false)?;
    let mut msg = format!(
        "applied: {}",
        matched.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ")
    );
    if !missing.is_empty() {
        msg += &format!("; not connected: {}", missing.join(", "));
    }
    if let Some(p) = matched.iter().find(|c| c.primary && c.enabled) {
        match xprimary::set_with_retry(&p.name, xwayland_wait) {
            Ok(()) => msg += &format!("; X11 primary: {}", p.name),
            Err(e) => msg += &format!("; X11 primary not set: {e}"),
        }
    }
    Ok(msg)
}

/// Layout mistakes that make displays misbehave: overlaps and displays the
/// mouse cannot reach (labwc only moves the cursor across shared edges).
pub fn layout_problems(confs: &[OutputConf]) -> Vec<String> {
    let on: Vec<&OutputConf> = confs.iter().filter(|c| c.enabled).collect();
    let rect = |c: &OutputConf| {
        let (w, h) = c.logical_size();
        (c.x, c.y, c.x + w, c.y + h)
    };
    let mut problems = Vec::new();
    let n = on.len();
    let mut touching = vec![vec![false; n]; n];
    for i in 0..n {
        for j in i + 1..n {
            let (a0, b0, a1, b1) = rect(on[i]);
            let (c0, d0, c1, d1) = rect(on[j]);
            let ox = a1.min(c1) - a0.max(c0); // overlap length on x
            let oy = b1.min(d1) - b0.max(d0);
            if ox > 0 && oy > 0 {
                problems.push(format!("{} and {} overlap", on[i].name, on[j].name));
            }
            // shared edge: touching on one axis, overlapping on the other
            touching[i][j] = (ox >= 0 && oy > 0) || (oy >= 0 && ox > 0);
            touching[j][i] = touching[i][j];
        }
    }
    if n > 1 {
        // everything reachable from the first display
        let mut seen = vec![false; n];
        let mut todo = vec![0];
        seen[0] = true;
        while let Some(i) = todo.pop() {
            for j in 0..n {
                if touching[i][j] && !seen[j] {
                    seen[j] = true;
                    todo.push(j);
                }
            }
        }
        for (i, s) in seen.iter().enumerate() {
            if !s {
                problems.push(format!(
                    "{} does not touch the other displays, the mouse cannot move to it",
                    on[i].name
                ));
            }
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conf(name: &str, x: i32, y: i32, w: i32, h: i32, t: &str) -> OutputConf {
        OutputConf {
            name: name.into(),
            id: format!("id-{name}"),
            enabled: true,
            width: w,
            height: h,
            refresh: 60.0,
            x,
            y,
            transform: t.into(),
            scale: 1.0,
            adaptive_sync: false,
            primary: false,
        }
    }

    #[test]
    fn rotated_size_and_normalize() {
        let mut c = vec![
            conf("DP-2", 0, 0, 1920, 1080, "normal"),
            conf("HDMI-A-1", 1920, -300, 2560, 1080, "270"),
        ];
        assert_eq!(c[1].logical_size(), (1080, 2560));
        normalize(&mut c);
        assert_eq!((c[0].x, c[0].y, c[1].x, c[1].y), (0, 300, 1920, 0));
    }

    #[test]
    fn problems() {
        let ok = vec![
            conf("A", 0, 0, 1920, 1080, "normal"),
            conf("B", 1920, -300, 2560, 1080, "270"),
        ];
        assert!(layout_problems(&ok).is_empty());
        let gap = vec![conf("A", 0, 0, 1920, 1080, "normal"), conf("B", 2000, 0, 1920, 1080, "normal")];
        assert_eq!(layout_problems(&gap).len(), 1);
        let overlap = vec![conf("A", 0, 0, 1920, 1080, "normal"), conf("B", 1000, 0, 1920, 1080, "normal")];
        assert!(layout_problems(&overlap)[0].contains("overlap"));
    }

    #[test]
    fn args() {
        let a = wlr_args(&[conf("DP-2", 0, 0, 1920, 1080, "normal")]).join(" ");
        assert_eq!(
            a,
            "--output DP-2 --on --mode 1920x1080@60.000000Hz --pos 0,0 --transform normal --scale 1 --adaptive-sync disabled"
        );
    }

    #[test]
    fn parse_wlr_randr_json() {
        let json = r#"[{"name":"DP-2","description":"x","make":"Samsung","model":"LS27","serial":"H8 ",
            "physical_size":{"width":600,"height":330},"enabled":true,
            "modes":[{"width":1920,"height":1080,"refresh":179.998001,"preferred":true,"current":true}],
            "position":{"x":0,"y":0},"transform":"normal","scale":1.0,"adaptive_sync":false}]"#;
        let o: Vec<Output> = serde_json::from_str(json).unwrap();
        assert_eq!(o[0].id(), "Samsung LS27 H8");
        assert_eq!(o[0].to_conf().refresh, 179.998001);
    }
}
