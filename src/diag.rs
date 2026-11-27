//! Display diagnostics: one text report from the kernel (DRM), the compositor
//! (wlr-randr), Xwayland, the saved layout, labwc autostart and the kernel log,
//! with a list of likely problems at the top. Meant to be read or pasted into a bug report.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::displays::{self, Output, OutputConf};
use crate::xprimary;

/// Words that mark a kernel log line as display related (matched lowercase).
const KLOG_WORDS: &[&str] = &[
    "drm", "nvidia", "nvrm", "nouveau", "amdgpu", "i915", "hdmi", "displayport", "edid", "dp-",
    "link training", "flip", "modeset", "connector",
];
const KLOG_LINES: usize = 80;

fn run(cmd: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(cmd)
        .args(args)
        .output()
        .map_err(|e| format!("cannot run {cmd}: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    if out.status.success() {
        Ok(text)
    } else {
        Err(format!("{cmd} failed: {}", String::from_utf8_lossy(&out.stderr).trim()))
    }
}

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
    let _ = writeln!(b, "date:        {}", run("date", &["-Iseconds"]).unwrap_or_default().trim());
    let _ = writeln!(b, "kernel:      {}", read("/proc/sys/kernel/osrelease").unwrap_or_default());
    let _ = writeln!(b, "cmdline:     {}", read("/proc/cmdline").unwrap_or_default());
    for var in ["XDG_SESSION_TYPE", "XDG_CURRENT_DESKTOP", "WAYLAND_DISPLAY", "DISPLAY"] {
        let v = std::env::var(var).unwrap_or_else(|_| "(not set)".into());
        let _ = writeln!(b, "{var:<20} {v}");
    }
    let labwc = run("labwc", &["--version"]).unwrap_or_else(|e| e);
    let _ = writeln!(b, "labwc:       {}", labwc.trim());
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
        if vendor == "0x10de" {
            nvidia_gpu = true;
            if driver == "nouveau" {
                f.push("The NVIDIA GPU runs on nouveau: no reclocking (slow), fewer features. Install the NVIDIA driver (GTX 10xx: nvidia-580xx).".into());
            }
        }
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
        match run(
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
            if edid == 0 {
                f.push(format!("{name}: connected but no EDID. The monitor can't report its modes: check the cable/adapter, or the port."));
            }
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
    for k in &kernel_connected {
        match outputs.iter().find(|o| &o.name == k) {
            None if !outputs.is_empty() => f.push(format!(
                "{k} is connected (kernel) but the compositor does not list it."
            )),
            Some(o) if !o.enabled => f.push(format!("{k} is connected but turned off.")),
            _ => {}
        }
    }
    let confs: Vec<OutputConf> = outputs.iter().map(Output::to_conf).collect();
    for p in displays::layout_problems(&confs) {
        f.push(format!("Layout: {p}."));
    }
    if confs.iter().any(|c| c.enabled && (c.x < 0 || c.y < 0)) {
        f.push("Layout has negative positions: X11 games may put windows on the wrong display. Applying the layout from PivOS Settings moves it to 0,0.".into());
    }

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
            if primary.is_none() && xouts.iter().filter(|o| o.geometry.is_some()).count() > 1 {
                f.push("No X11 primary display: X11 games pick a display on their own. Set \"Primary display for games\" on the Displays page.".into());
            }
            if let (Some(want), Some(have)) = (&saved_primary, &primary) {
                if want != have {
                    f.push(format!("X11 primary is {have}, the saved layout wants {want}."));
                }
            }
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
            let mut now = confs.clone();
            displays::normalize(&mut now);
            let differs: Vec<&str> = matched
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
                .collect();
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
    let autostart = home().join(".config/labwc/autostart");
    let text = read(&autostart).unwrap_or_default();
    let mut applies_saved = false;
    let mut others = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.starts_with('#')) {
        let tool = ["pivos-settings", "wlr-randr", "kanshi", "xrandr", "pivos-xprimary", "wdisplays"]
            .iter()
            .find(|t| line.contains(*t));
        if let Some(t) = tool {
            let _ = writeln!(b, "{line}");
            if *t == "pivos-settings" {
                applies_saved = true;
            } else {
                others.push(*t);
            }
        }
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
    match run("journalctl", &["-k", "-b", "-o", "short-monotonic", "--no-pager", "-q"]) {
        Ok(log) => {
            let lines: Vec<&str> = log
                .lines()
                .filter(|l| {
                    let l = l.to_lowercase();
                    KLOG_WORDS.iter().any(|w| l.contains(w))
                })
                .collect();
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

fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}
