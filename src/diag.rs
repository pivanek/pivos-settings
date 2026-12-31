//! Display diagnostics: one text report from the kernel (DRM), the compositor
//! (wlr-randr), Xwayland, the saved layout, labwc autostart and the kernel log,
//! with a list of likely problems at the top. Meant to be read or pasted into a bug report.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use crate::displays::{self, Output, OutputConf};
use crate::{command, labwc, xprimary};

/// Words that mark a kernel log line as display related (matched lowercase).
const KLOG_WORDS: &[&str] = &[
    "drm", "nvidia", "nvrm", "nouveau", "amdgpu", "i915", "hdmi", "displayport", "edid", "dp-",
    "link training", "flip", "modeset", "connector",
];
const KLOG_LINES: usize = 80;

fn read(p: impl AsRef<Path>) -> Option<String> {
    fs::read_to_string(p).ok().map(|s| s.trim().to_string())
}

fn section(out: &mut String, title: &str) {
    let _ = write!(out, "\n== {title} ==\n");
}

pub fn report() -> String {
    let mut f: Vec<String> = Vec::new(); // findings
    let mut b = String::new(); // body

    // ---- system ----
    section(&mut b, "System");
    let _ = writeln!(b, "date:        {}", command::run("date", &["-Iseconds"]).unwrap_or_default().trim());
    let _ = writeln!(b, "kernel:      {}", read("/proc/sys/kernel/osrelease").unwrap_or_default());
    let _ = writeln!(b, "cmdline:     {}", read("/proc/cmdline").unwrap_or_default());
    for var in ["XDG_SESSION_TYPE", "XDG_CURRENT_DESKTOP", "WAYLAND_DISPLAY", "DISPLAY"] {
        let v = std::env::var(var).unwrap_or_else(|_| "(not set)".into());
        let _ = writeln!(b, "{var:<20} {v}");
    }
    let labwc_version = command::run("labwc", &["--version"]).unwrap_or_else(|e| e);
    let _ = writeln!(b, "labwc:       {}", labwc_version.trim());
    let _ = writeln!(b, "pivos-settings {}", env!("CARGO_PKG_VERSION"));
    if std::env::var_os("WAYLAND_DISPLAY").is_none() {
        f.push("Not running inside a Wayland session: compositor and Xwayland checks are skipped.".into());
    }

    // ---- GPU ----
    section(&mut b, "GPU and driver");
    let mut nvidia_gpu = false;
    for card in drm_entries().into_iter().filter(|p| !file_name(p).contains('-')) {
        let dev = card.join("device");
        let vendor = read(dev.join("vendor")).unwrap_or_default();
        let device = read(dev.join("device")).unwrap_or_default();
        let driver = fs::read_link(dev.join("driver"))
            .ok()
            .map(|p| file_name(&p))
            .unwrap_or_else(|| "(none)".into());
        let boot_vga = read(dev.join("boot_vga")).unwrap_or_default();
        let _ = writeln!(
            b,
            "{}: vendor {vendor} device {device} driver {driver}{}",
            file_name(&card),
            if boot_vga == "1" { " (boot GPU)" } else { "" }
        );
        nvidia_gpu |= vendor == NVIDIA;
        f.extend(gpu_finding(&vendor, &driver));
    }
    if let Some(v) = read("/sys/module/nvidia/version") {
        let _ = writeln!(b, "nvidia module: {v}");
        match read("/sys/module/nvidia_drm/parameters/modeset") {
            Some(m) => {
                let _ = writeln!(b, "nvidia_drm modeset: {m}");
                if m != "Y" {
                    f.push("nvidia_drm modeset is off: Wayland needs nvidia_drm.modeset=1.".into());
                }
            }
            None => {
                let _ = writeln!(b, "nvidia_drm modeset: (not readable as user; default on since driver 560)");
            }
        }
        match command::run(
            "nvidia-smi",
            &[
                "--query-gpu=name,driver_version,temperature.gpu,clocks.gr,clocks.mem,power.draw,pstate",
                "--format=csv",
            ],
        ) {
            Ok(t) => b.push_str(&t),
            Err(e) => {
                let _ = writeln!(b, "{e}");
            }
        }
    } else if nvidia_gpu {
        let _ = writeln!(b, "nvidia module: not loaded");
    }

    // ---- kernel connectors ----
    section(&mut b, "Kernel connectors (DRM)");
    let mut kernel_connected: Vec<String> = Vec::new();
    for c in drm_entries().into_iter().filter(|p| file_name(p).contains('-')) {
        let full = file_name(&c);
        let name = full.split_once('-').map_or(full.clone(), |(_, n)| n.to_string());
        let status = read(c.join("status")).unwrap_or_default();
        let enabled = read(c.join("enabled")).unwrap_or_default();
        let dpms = read(c.join("dpms")).unwrap_or_default();
        let edid = fs::read(c.join("edid")).map(|e| e.len()).unwrap_or(0);
        let modes = read(c.join("modes")).unwrap_or_default();
        let first = modes.lines().next().unwrap_or("-");
        let _ = writeln!(
            b,
            "{name:<10} {status:<13} {enabled:<9} dpms {dpms:<4} edid {edid:>4} B  modes {:>3} (best {first})",
            modes.lines().count()
        );
        if status == "connected" {
            f.extend(edid_finding(&name, edid));
            kernel_connected.push(name);
        }
    }

    // ---- compositor ----
    section(&mut b, "Compositor outputs (wlr-randr)");
    let outputs = match displays::query() {
        Ok(o) => o,
        Err(e) => {
            let _ = writeln!(b, "{e}");
            f.push(format!("Cannot read the outputs from the compositor: {e}"));
            Vec::new()
        }
    };
    for o in &outputs {
        let _ = writeln!(b, "{}", o.summary());
        output_findings(o, &mut f);
    }
    f.extend(connected_findings(&kernel_connected, &outputs));
    let confs: Vec<OutputConf> = outputs.iter().map(Output::to_conf).collect();
    f.extend(layout_findings(&confs));

    // ---- Xwayland ----
    section(&mut b, "Xwayland (X11 games)");
    let saved = displays::load_config();
    let saved_primary = saved
        .as_ref()
        .ok()
        .and_then(|c| c.as_ref())
        .and_then(|c| c.outputs.iter().find(|o| o.primary).map(|o| o.name.clone()));
    match xprimary::get() {
        Ok((primary, xouts)) => {
            let _ = writeln!(b, "primary: {}", primary.as_deref().unwrap_or("(none)"));
            for o in &xouts {
                let geo = o
                    .geometry
                    .map(|(x, y, w, h)| format!("{w}x{h}+{x}+{y}"))
                    .unwrap_or_else(|| "-".into());
                let _ = writeln!(
                    b,
                    "{:<10} {:<13} {geo}",
                    o.name,
                    if o.connected { "connected" } else { "disconnected" }
                );
            }
            f.extend(xwayland_findings(primary.as_deref(), &xouts, saved_primary.as_deref()));
        }
        Err(e) => {
            let _ = writeln!(b, "{e}");
        }
    }

    // ---- saved layout ----
    section(&mut b, "Saved layout");
    let _ = writeln!(b, "file: {}", displays::config_path().display());
    let mut has_saved = false;
    match &saved {
        Ok(Some(cfg)) => {
            has_saved = true;
            for c in &cfg.outputs {
                let _ = writeln!(
                    b,
                    "{:<10} {} {}x{}@{:.2}Hz pos {},{} {} scale {}{}  [{}]",
                    c.name,
                    if c.enabled { "on " } else { "off" },
                    c.width,
                    c.height,
                    c.refresh,
                    c.x,
                    c.y,
                    c.transform,
                    c.scale,
                    if c.primary { " primary" } else { "" },
                    c.id
                );
            }
            let (matched, missing) = displays::match_saved(&cfg.outputs, &outputs);
            for m in missing {
                let _ = writeln!(b, "not connected now: {m}");
            }
            let differs = differs_from_saved(&matched, &confs);
            if !differs.is_empty() && !outputs.is_empty() {
                f.push(format!(
                    "Current state of {} differs from the saved layout (not applied at login, or changed since).",
                    differs.join(", ")
                ));
            }
        }
        Ok(None) => {
            let _ = writeln!(b, "(none saved yet)");
        }
        Err(e) => {
            let _ = writeln!(b, "{e}");
            f.push(format!("The saved layout cannot be read: {e}"));
        }
    }

    // ---- autostart ----
    section(&mut b, "labwc autostart (display related lines)");
    let autostart = labwc::config_dir().join("autostart");
    let text = read(&autostart).unwrap_or_default();
    let Autostart { lines, applies_saved, others } = autostart_lines(&text);
    for line in lines {
        let _ = writeln!(b, "{line}");
    }
    if has_saved && !applies_saved {
        f.push(format!(
            "The saved layout is not applied at login: {} has no \"pivos-settings displays apply\".",
            autostart.display()
        ));
    }
    if !others.is_empty() {
        f.push(format!(
            "autostart also sets displays with {}: it can fight with the saved layout, remove those lines.",
            others.join(", ")
        ));
    }

    // ---- kernel log ----
    section(&mut b, &format!("Kernel log, display related (this boot, last {KLOG_LINES})"));
    match command::run("journalctl", &["-k", "-b", "-o", "short-monotonic", "--no-pager", "-q"]) {
        Ok(log) => {
            let (lines, findings) = kernel_log(&log);
            f.extend(findings);
            for l in &lines[lines.len().saturating_sub(KLOG_LINES)..] {
                let _ = writeln!(b, "{l}");
            }
        }
        Err(e) => {
            let _ = writeln!(b, "{e}");
        }
    }

    let mut out = String::from("PivOS display diagnostics\n\n== Findings ==\n");
    if f.is_empty() {
        out.push_str("No problems found.\n");
    }
    for x in &f {
        let _ = writeln!(out, "* {x}");
    }
    out + &b
}

const NVIDIA: &str = "0x10de";

/// A GPU (PCI vendor as in sysfs) on a driver that holds it back.
fn gpu_finding(vendor: &str, driver: &str) -> Option<String> {
    (vendor == NVIDIA && driver == "nouveau").then(|| {
        "The NVIDIA GPU runs on nouveau: no reclocking (slow), fewer features. Install the NVIDIA driver (GTX 10xx: nvidia-580xx).".into()
    })
}

/// A connected monitor whose EDID (`edid` bytes) is empty.
fn edid_finding(name: &str, edid: usize) -> Option<String> {
    (edid == 0).then(|| {
        format!("{name}: connected but no EDID. The monitor can't report its modes: check the cable/adapter, or the port.")
    })
}

/// Monitors the kernel sees connected but the compositor lists not at all or turned off.
/// No compositor outputs at all means it could not be asked: nothing to compare.
fn connected_findings(kernel_connected: &[String], outputs: &[Output]) -> Vec<String> {
    let mut f = Vec::new();
    for k in kernel_connected {
        match outputs.iter().find(|o| &o.name == k) {
            None if !outputs.is_empty() => {
                f.push(format!("{k} is connected (kernel) but the compositor does not list it."))
            }
            Some(o) if !o.enabled => f.push(format!("{k} is connected but turned off.")),
            _ => {}
        }
    }
    f
}

/// Overlaps and gaps in the current layout, and negative positions.
fn layout_findings(confs: &[OutputConf]) -> Vec<String> {
    let mut f: Vec<String> = displays::layout_problems(confs).iter().map(|p| format!("Layout: {p}.")).collect();
    if confs.iter().any(|c| c.enabled && (c.x < 0 || c.y < 0)) {
        f.push("Layout has negative positions: X11 games may put windows on the wrong display. Applying the layout from PivOS Settings moves it to 0,0.".into());
    }
    f
}

/// The X11 primary output: missing with several monitors, or not the saved one.
fn xwayland_findings(primary: Option<&str>, xouts: &[xprimary::XOutput], saved_primary: Option<&str>) -> Vec<String> {
    let mut f = Vec::new();
    if primary.is_none() && xouts.iter().filter(|o| o.geometry.is_some()).count() > 1 {
        f.push("No X11 primary display: X11 games pick a display on their own. Set \"Primary display for games\" on the Displays page.".into());
    }
    if let (Some(want), Some(have)) = (saved_primary, primary) {
        if want != have {
            f.push(format!("X11 primary is {have}, the saved layout wants {want}."));
        }
    }
    f
}

/// Names of the saved outputs (`matched`: those connected now) whose current state
/// (`now`, from the compositor) is not what was saved. The current layout is
/// normalized first, as saving does; primary and id are not compared.
fn differs_from_saved<'a>(matched: &'a [OutputConf], now: &[OutputConf]) -> Vec<&'a str> {
    let mut now = now.to_vec();
    displays::normalize(&mut now);
    matched
        .iter()
        .filter(|s| {
            now.iter().find(|n| n.name == s.name).is_some_and(|n| {
                let mut n = n.clone();
                n.primary = s.primary;
                n.id = s.id.clone();
                !same_conf(&n, s)
            })
        })
        .map(|s| s.name.as_str())
        .collect()
}

/// The display related lines of labwc's autostart.
struct Autostart<'a> {
    lines: Vec<&'a str>,
    /// runs `pivos-settings` (displays apply)
    applies_saved: bool,
    /// other tools that set displays
    others: Vec<&'static str>,
}

fn autostart_lines(text: &str) -> Autostart<'_> {
    let mut a = Autostart { lines: Vec::new(), applies_saved: false, others: Vec::new() };
    for line in text.lines().map(str::trim).filter(|l| !l.starts_with('#')) {
        let tool = ["pivos-settings", "wlr-randr", "kanshi", "xrandr", "pivos-xprimary", "wdisplays"]
            .into_iter()
            .find(|t| line.contains(t));
        if let Some(t) = tool {
            a.lines.push(line);
            if t == "pivos-settings" {
                a.applies_saved = true;
            } else {
                a.others.push(t);
            }
        }
    }
    a
}

/// The display related lines of the kernel log, and findings for NVIDIA Xid errors
/// and other error lines among them.
fn kernel_log(log: &str) -> (Vec<&str>, Vec<String>) {
    let lines: Vec<&str> = log
        .lines()
        .filter(|l| {
            let l = l.to_lowercase();
            KLOG_WORDS.iter().any(|w| l.contains(w))
        })
        .collect();
    let mut f = Vec::new();
    let xid = lines.iter().filter(|l| l.contains("Xid")).count();
    if xid > 0 {
        f.push(format!("Kernel log has {xid} NVIDIA Xid error(s): GPU/driver errors, see the log below."));
    }
    let errors = lines
        .iter()
        .filter(|l| {
            let l = l.to_lowercase();
            ["error", "fail", "timeout", "timed out"].iter().any(|w| l.contains(w))
                // harmless: out-of-tree NVIDIA module is not signed
                && !l.contains("module verification failed")
        })
        .count();
    if errors > 0 {
        f.push(format!("Kernel log has {errors} display related error line(s), see the log below."));
    }
    (lines, f)
}

/// Hints for one output: not the preferred resolution, refresh below the maximum.
fn output_findings(o: &Output, f: &mut Vec<String>) {
    if !o.enabled {
        return;
    }
    let (Some(cur), Some(pref)) = (o.current_mode(), o.preferred_mode()) else {
        return;
    };
    if (cur.width, cur.height) != (pref.width, pref.height) {
        f.push(format!(
            "{} runs at {}x{}, its native resolution is {}x{} (blurry picture).",
            o.name, cur.width, cur.height, pref.width, pref.height
        ));
    }
    if let Some(max) = o.max_refresh(cur.width, cur.height) {
        if max - cur.refresh > 1.0 {
            f.push(format!(
                "{} runs at {:.0} Hz, up to {:.0} Hz is available at this resolution.",
                o.name, cur.refresh, max
            ));
        }
    }
    if o.name.starts_with("HDMI") && cur.refresh < 49.0 && cur.width >= 1920 {
        f.push(format!(
            "{} runs at {:.0} Hz over HDMI: often a cable/port bandwidth limit.",
            o.name, cur.refresh
        ));
    }
}

fn same_conf(a: &OutputConf, b: &OutputConf) -> bool {
    a.enabled == b.enabled
        && (!a.enabled
            || (a.width == b.width
                && a.height == b.height
                && (a.refresh - b.refresh).abs() < 0.01
                && a.x == b.x
                && a.y == b.y
                && a.transform == b.transform
                && (a.scale - b.scale).abs() < 0.001
                && a.adaptive_sync == b.adaptive_sync))
}

fn drm_entries() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir("/sys/class/drm")
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    v.retain(|p| file_name(p).starts_with("card"));
    v.sort();
    v
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}


#[cfg(test)]
mod tests {
    use super::*;
    use xprimary::XOutput;

    /// wlr-randr JSON of one output: modes as (width, height, refresh, preferred, current)
    fn output(name: &str, enabled: bool, modes: &[(i32, i32, f64, bool, bool)]) -> Output {
        let modes: Vec<String> = modes
            .iter()
            .map(|(w, h, r, p, c)| {
                format!(r#"{{"width":{w},"height":{h},"refresh":{r},"preferred":{p},"current":{c}}}"#)
            })
            .collect();
        let json = format!(r#"{{"name":"{name}","enabled":{enabled},"modes":[{}]}}"#, modes.join(","));
        serde_json::from_str(&json).unwrap()
    }

    fn conf(name: &str, x: i32, y: i32, w: i32, h: i32, transform: &str) -> OutputConf {
        OutputConf {
            name: name.into(),
            id: format!("id-{name}"),
            enabled: true,
            width: w,
            height: h,
            refresh: 60.0,
            x,
            y,
            transform: transform.into(),
            scale: 1.0,
            adaptive_sync: false,
            primary: false,
        }
    }

    fn findings(o: &Output) -> Vec<String> {
        let mut f = Vec::new();
        output_findings(o, &mut f);
        f
    }

    #[test]
    fn output_at_its_best_mode_has_no_findings() {
        let o = output("DP-2", true, &[(1920, 1080, 179.998, true, true), (1920, 1080, 60.0, false, false)]);
        assert!(findings(&o).is_empty());
        // turned off or without modes: nothing to say
        assert!(findings(&output("DP-3", false, &[(1920, 1080, 60.0, true, false)])).is_empty());
        assert!(findings(&output("DP-3", true, &[])).is_empty());
    }

    #[test]
    fn output_below_its_native_mode() {
        let o = output("DP-2", true, &[(2560, 1440, 144.0, true, false), (1920, 1080, 60.0, false, true)]);
        assert_eq!(findings(&o), vec!["DP-2 runs at 1920x1080, its native resolution is 2560x1440 (blurry picture)."]);
        let o = output("DP-2", true, &[(1920, 1080, 180.0, true, false), (1920, 1080, 60.0, false, true)]);
        assert_eq!(findings(&o), vec!["DP-2 runs at 60 Hz, up to 180 Hz is available at this resolution."]);
        let o = output("HDMI-A-1", true, &[(3840, 2160, 30.0, true, true)]);
        assert_eq!(findings(&o), vec!["HDMI-A-1 runs at 30 Hz over HDMI: often a cable/port bandwidth limit."]);
    }

    #[test]
    fn same_conf_ignores_what_an_off_output_has() {
        let a = conf("DP-2", 0, 0, 1920, 1080, "normal");
        assert!(same_conf(&a, &a.clone()));
        let mut b = a.clone();
        b.refresh += 0.001;
        assert!(same_conf(&a, &b), "refresh within rounding");
        b.transform = "90".into();
        assert!(!same_conf(&a, &b));
        let mut off_a = a.clone();
        let mut off_b = conf("DP-2", 100, 100, 1280, 720, "270");
        off_a.enabled = false;
        off_b.enabled = false;
        assert!(same_conf(&off_a, &off_b));
        assert!(!same_conf(&a, &off_b));
    }

    #[test]
    fn kernel_and_compositor_disagree() {
        let outs = vec![
            output("DP-2", true, &[(1920, 1080, 60.0, true, true)]),
            output("HDMI-A-1", false, &[(2560, 1080, 60.0, true, false)]),
        ];
        let connected = ["DP-2".to_string(), "HDMI-A-1".to_string(), "DP-3".to_string()];
        assert_eq!(
            connected_findings(&connected, &outs),
            vec![
                "HDMI-A-1 is connected but turned off.",
                "DP-3 is connected (kernel) but the compositor does not list it."
            ]
        );
        // the compositor could not be asked: no comparison
        assert!(connected_findings(&connected, &[]).is_empty());
        assert!(gpu_finding(NVIDIA, "nouveau").is_some());
        assert!(gpu_finding(NVIDIA, "nvidia").is_none());
        assert!(gpu_finding("0x1002", "amdgpu").is_none());
        assert!(edid_finding("DP-2", 0).is_some());
        assert!(edid_finding("DP-2", 256).is_none());
    }

    #[test]
    fn layout_of_two_monitors() {
        // side by side, the second one rotated: fine
        let ok = [conf("DP-2", 0, 0, 1920, 1080, "normal"), conf("HDMI-A-1", 1920, 0, 2560, 1080, "270")];
        assert!(layout_findings(&ok).is_empty());
        let negative = [conf("DP-2", 0, 0, 1920, 1080, "normal"), conf("HDMI-A-1", 1920, -300, 2560, 1080, "270")];
        let f = layout_findings(&negative);
        assert_eq!(f.len(), 1);
        assert!(f[0].starts_with("Layout has negative positions"));
        let overlap = [conf("DP-2", 0, 0, 1920, 1080, "normal"), conf("HDMI-A-1", 1000, 0, 1920, 1080, "normal")];
        assert_eq!(layout_findings(&overlap), vec!["Layout: DP-2 and HDMI-A-1 overlap."]);
    }

    #[test]
    fn saved_layout_compared_after_normalizing() {
        let saved = vec![conf("DP-2", 0, 300, 1920, 1080, "normal"), conf("HDMI-A-1", 1920, 0, 2560, 1080, "270")];
        // the same layout shifted (as the compositor may report it), other ids and primary
        let mut now = vec![conf("DP-2", 0, 0, 1920, 1080, "normal"), conf("HDMI-A-1", 1920, -300, 2560, 1080, "270")];
        now[1].id = "other".into();
        now[1].primary = true;
        assert!(differs_from_saved(&saved, &now).is_empty());
        now[1].transform = "normal".into();
        assert_eq!(differs_from_saved(&saved, &now), vec!["HDMI-A-1"]);
        // a saved output that is not in the current state is not "different"
        assert!(differs_from_saved(&saved[..1], &now[1..]).is_empty());
    }

    #[test]
    fn xwayland_primary() {
        let x = |name: &str, geometry: Option<(i16, i16, u16, u16)>| XOutput { name: name.into(), connected: true, geometry };
        // two monitors, the second rotated (its CRTC is taller than wide)
        let two = [x("DP-2", Some((0, 0, 1920, 1080))), x("HDMI-A-1", Some((1920, 0, 1080, 2560)))];
        assert_eq!(xwayland_findings(None, &two, None).len(), 1);
        assert!(xwayland_findings(Some("DP-2"), &two, Some("DP-2")).is_empty());
        assert_eq!(
            xwayland_findings(Some("DP-2"), &two, Some("HDMI-A-1")),
            vec!["X11 primary is DP-2, the saved layout wants HDMI-A-1."]
        );
        // one monitor, or a second one without a CRTC: no primary needed
        let one = [x("DP-2", Some((0, 0, 1920, 1080))), x("DP-3", None)];
        assert!(xwayland_findings(None, &one, None).is_empty());
    }

    #[test]
    fn autostart_display_lines() {
        let text = "# comment wlr-randr\nswaybg -i x &\npivos-settings displays apply &\nkanshi &\n  wlr-randr --output DP-2 --on\n";
        let a = autostart_lines(text);
        assert_eq!(a.lines, vec!["pivos-settings displays apply &", "kanshi &", "wlr-randr --output DP-2 --on"]);
        assert!(a.applies_saved);
        assert_eq!(a.others, vec!["kanshi", "wlr-randr"]);
        let a = autostart_lines("");
        assert!(a.lines.is_empty() && !a.applies_saved && a.others.is_empty());
    }

    #[test]
    fn kernel_log_findings() {
        let log = "[1.0] usb 1-1: new device\n\
[2.0] nvidia: module verification failed: signature and/or required key missing\n\
[3.0] NVRM: Xid (PCI:0000:01:00): 79, GPU has fallen off the bus\n\
[4.0] amdgpu 0000:03:00.0: [drm] *ERROR* dc_dmub_srv_log_diagnostic_data\n\
[5.0] [drm] Initialized amdgpu\n";
        let (lines, f) = kernel_log(log);
        assert_eq!(lines.len(), 4, "the USB line is not display related");
        // the Xid line counts as Xid; the unsigned module line is not an error
        assert_eq!(
            f,
            vec![
                "Kernel log has 1 NVIDIA Xid error(s): GPU/driver errors, see the log below.",
                "Kernel log has 1 display related error line(s), see the log below."
            ]
        );
        assert_eq!(kernel_log(""), (vec![], vec![]));
    }
}
