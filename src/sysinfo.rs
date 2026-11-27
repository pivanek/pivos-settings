//! Information about this computer for the About page and `pivos-settings about`.
//! Everything is read without root: /proc, /sys, /etc/os-release, pci.ids and a few
//! quick commands (labwc --version, df, ip).

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::process::Command;

use crate::displays;

/// (group title, rows of (name, value))
pub type Info = Vec<(String, Vec<(String, String)>)>;

fn read(p: impl AsRef<Path>) -> Option<String> {
    fs::read_to_string(p)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Firmware placeholders that mean "no value".
fn real(v: Option<String>) -> Option<String> {
    v.filter(|s| {
        let l = s.to_lowercase();
        !["default string", "to be filled by o.e.m.", "system product name", "not applicable", "none", "0"]
            .contains(&l.as_str())
    })
}

fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(cmd).args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn gib(bytes: f64) -> String {
    if bytes >= 1024f64.powi(4) {
        format!("{:.1} TiB", bytes / 1024f64.powi(4))
    } else if bytes >= 1024f64.powi(3) {
        format!("{:.1} GiB", bytes / 1024f64.powi(3))
    } else {
        format!("{:.0} MiB", bytes / 1024f64.powi(2))
    }
}

pub fn collect() -> Info {
    let pci = PciIds::load();
    vec![
        ("Device".into(), device()),
        ("System".into(), system()),
        ("Processor".into(), cpu()),
        ("Memory".into(), memory()),
        ("Graphics".into(), graphics(&pci)),
        ("Storage".into(), storage()),
        ("Network".into(), network()),
    ]
    .into_iter()
    .filter(|(_, rows)| !rows.is_empty())
    .collect()
}

pub fn as_text(info: &Info) -> String {
    let mut out = String::new();
    for (group, rows) in info {
        out += &format!("== {group} ==\n");
        for (k, v) in rows {
            // values with several lines: continue under the value column
            out += &format!("{k:<18} {}\n", v.replace('\n', &format!("\n{:<18} ", "")));
        }
        out.push('\n');
    }
    out
}

fn device() -> Vec<(String, String)> {
    let dmi = |f: &str| real(read(format!("/sys/class/dmi/id/{f}")));
    let mut rows = Vec::new();
    if let Some(h) = read("/proc/sys/kernel/hostname") {
        rows.push(("Name".into(), h));
    }
    let model: Vec<String> = [dmi("sys_vendor"), dmi("product_name"), dmi("product_version")]
        .into_iter()
        .flatten()
        .collect();
    if !model.is_empty() {
        rows.push(("Model".into(), model.join(" ")));
    }
    let board: Vec<String> = [dmi("board_vendor"), dmi("board_name")].into_iter().flatten().collect();
    if !board.is_empty() {
        rows.push(("Motherboard".into(), board.join(" ")));
    }
    if let Some(v) = dmi("bios_version") {
        let date = dmi("bios_date").map(|d| format!(" ({d})")).unwrap_or_default();
        rows.push(("Firmware (BIOS)".into(), format!("{v}{date}")));
    }
    let boot = if Path::new("/sys/firmware/efi").exists() { "UEFI" } else { "BIOS (legacy)" };
    rows.push(("Boot mode".into(), boot.into()));
    if let Some(t) = dmi("chassis_type") {
        let kind = match t.as_str() {
            "3" | "4" | "6" | "7" | "13" | "35" => "Desktop",
            "8" | "9" | "10" | "14" | "31" | "32" => "Laptop",
            "30" => "Tablet",
            "17" | "23" | "28" => "Server",
            _ => "",
        };
        if !kind.is_empty() {
            rows.push(("Type".into(), kind.into()));
        }
    }
    if let Some(v) = run("systemd-detect-virt", &[]) {
        if v != "none" {
            rows.push(("Virtual machine".into(), v));
        }
    }
    for b in fs::read_dir("/sys/class/power_supply").into_iter().flatten().flatten() {
        let p = b.path();
        if read(p.join("type")).as_deref() == Some("Battery") {
            let cap = read(p.join("capacity")).unwrap_or_default();
            let status = read(p.join("status")).unwrap_or_default();
            rows.push(("Battery".into(), format!("{cap} % ({status})")));
        }
    }
    rows
}

fn system() -> Vec<(String, String)> {
    let mut rows = Vec::new();
    let os: HashMap<String, String> = read("/etc/os-release")
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.to_string(), v.trim_matches('"').to_string()))
        .collect();
    let pivos = read("/etc/pivos-release");
    rows.push((
        "Operating system".into(),
        pivos.unwrap_or_else(|| os.get("PRETTY_NAME").cloned().unwrap_or_else(|| "Linux".into())),
    ));
    if let Some(k) = read("/proc/sys/kernel/osrelease") {
        rows.push(("Kernel".into(), k));
    }
    if let Some(v) = run("labwc", &["--version"]) {
        // "labwc 0.20.3 (+xwayland ...) wlroots-0.20.2"
        let mut parts = v.split_whitespace();
        let ver = parts.nth(1).unwrap_or("");
        let wlr = v.split_whitespace().find(|p| p.starts_with("wlroots")).unwrap_or("");
        rows.push(("Desktop".into(), format!("labwc {ver} {wlr}").trim().to_string()));
    }
    let session = std::env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| "-".into());
    rows.push(("Session".into(), session));
    if let Some(up) = read("/proc/uptime").and_then(|u| u.split_whitespace().next()?.parse::<f64>().ok()) {
        let m = (up / 60.0) as u64;
        let text = if m >= 1440 {
            format!("{} d {} h {} min", m / 1440, m / 60 % 24, m % 60)
        } else {
            format!("{} h {} min", m / 60, m % 60)
        };
        rows.push(("Uptime".into(), text));
    }
    rows
}

fn cpu() -> Vec<(String, String)> {
    let info = read("/proc/cpuinfo").unwrap_or_default();
    let field = |name: &str| {
        info.lines()
            .find(|l| l.starts_with(name))
            .and_then(|l| l.split_once(':'))
            .map(|(_, v)| v.trim().to_string())
    };
    let mut rows = Vec::new();
    if let Some(m) = field("model name") {
        rows.push(("Model".into(), m));
    }
    let threads = info.lines().filter(|l| l.starts_with("processor")).count();
    // physical cores: unique (physical id, core id) pairs
    let mut cores = std::collections::HashSet::new();
    let mut phys = String::new();
    for l in info.lines() {
        if let Some((k, v)) = l.split_once(':') {
            match k.trim() {
                "physical id" => phys = v.trim().into(),
                "core id" => {
                    cores.insert((phys.clone(), v.trim().to_string()));
                }
                _ => {}
            }
        }
    }
    if threads > 0 {
        let c = if cores.is_empty() { threads } else { cores.len() };
        rows.push(("Cores / threads".into(), format!("{c} / {threads}")));
    }
    if let Some(khz) = read("/sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_max_freq")
        .and_then(|f| f.parse::<f64>().ok())
    {
        rows.push(("Max frequency".into(), format!("{:.2} GHz", khz / 1e6)));
    }
    if let Some(g) = read("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor") {
        rows.push(("Governor".into(), g));
    }
    if let Some(flags) = field("flags") {
        let f: std::collections::HashSet<&str> = flags.split_whitespace().collect();
        let has = |list: &[&str]| list.iter().all(|x| f.contains(x));
        // x86-64 micro-architecture levels: which optimized CachyOS repo fits this CPU
        let level = if has(&["avx512f", "avx512bw", "avx512cd", "avx512dq", "avx512vl"])
            && has(&["avx2", "bmi2", "fma"])
        {
            "x86-64-v4"
        } else if has(&["avx2", "bmi1", "bmi2", "fma", "movbe", "f16c", "abm", "xsave"]) {
            "x86-64-v3"
        } else if has(&["sse4_2", "popcnt", "ssse3", "cx16"]) {
            "x86-64-v2"
        } else {
            "x86-64"
        };
        rows.push(("Architecture level".into(), level.into()));
    }
    rows
}

fn memory() -> Vec<(String, String)> {
    let mi: HashMap<String, f64> = read("/proc/meminfo")
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let (k, v) = l.split_once(':')?;
            Some((k.to_string(), v.split_whitespace().next()?.parse::<f64>().ok()? * 1024.0))
        })
        .collect();
    let g = |k: &str| mi.get(k).copied().unwrap_or(0.0);
    let mut rows = Vec::new();
    if g("MemTotal") > 0.0 {
        let used = g("MemTotal") - g("MemAvailable");
        rows.push(("Total".into(), gib(g("MemTotal"))));
        rows.push((
            "In use".into(),
            format!("{} ({:.0} %)", gib(used), used / g("MemTotal") * 100.0),
        ));
        rows.push(("Available".into(), gib(g("MemAvailable"))));
    }
    // swap devices: zram is compressed RAM, the rest is disk
    let swaps = read("/proc/swaps").unwrap_or_default();
    let devs: Vec<String> = swaps
        .lines()
        .skip(1)
        .filter_map(|l| {
            let mut p = l.split_whitespace();
            let name = p.next()?;
            let size_kib: f64 = p.nth(1)?.parse().ok()?;
            let kind = if name.contains("zram") { "zram" } else { "disk" };
            Some(format!("{} {kind}", gib(size_kib * 1024.0)))
        })
        .collect();
    rows.push((
        "Swap".into(),
        if devs.is_empty() { "none".into() } else { devs.join(", ") },
    ));
    rows
}

fn graphics(pci: &PciIds) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    let mut cards: Vec<_> = fs::read_dir("/sys/class/drm")
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let n = p.file_name().unwrap_or_default().to_string_lossy();
            n.starts_with("card") && !n.contains('-')
        })
        .collect();
    cards.sort();
    for (i, card) in cards.iter().enumerate() {
        let dev = card.join("device");
        let v = read(dev.join("vendor")).unwrap_or_default();
        let d = read(dev.join("device")).unwrap_or_default();
        let name = pci.name(&v, &d).unwrap_or_else(|| format!("PCI {v}:{d}"));
        let driver = fs::read_link(dev.join("driver"))
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "no driver".into());
        let version = read(format!("/sys/module/{driver}/version"))
            .map(|v| format!(" {v}"))
            .unwrap_or_default();
        let mut value = format!("{name}\ndriver: {driver}{version}");
        // VRAM: AMD reports it in sysfs
        if let Some(b) = read(dev.join("mem_info_vram_total")).and_then(|b| b.parse::<f64>().ok()) {
            value += &format!(", {} VRAM", gib(b));
        }
        let label = if cards.len() > 1 { format!("GPU {}", i + 1) } else { "GPU".into() };
        rows.push((label, value));
    }
    match displays::query() {
        Ok(outs) => {
            for o in outs.iter().filter(|o| o.enabled) {
                let c = o.to_conf();
                rows.push((
                    format!("Display {}", o.name),
                    format!("{}\n{}×{} @ {:.0} Hz", o.label(), c.width, c.height, c.refresh),
                ));
            }
        }
        Err(_) => {}
    }
    rows
}

fn storage() -> Vec<(String, String)> {
    let mut rows = Vec::new();
    // root filesystem: device, type, size, used
    if let Some(df) = run("df", &["-B1", "--output=source,fstype,size,used,avail", "/"]) {
        if let Some(line) = df.lines().nth(1) {
            let p: Vec<&str> = line.split_whitespace().collect();
            if p.len() == 5 {
                let n = |s: &str| s.parse::<f64>().unwrap_or(0.0);
                rows.push((
                    "System (/)".into(),
                    format!(
                        "{} free of {} ({}, {})",
                        gib(n(p[4])),
                        gib(n(p[2])),
                        p[1],
                        p[0]
                    ),
                ));
            }
        }
    }
    let mut disks: Vec<_> = fs::read_dir("/sys/block").into_iter().flatten().flatten().map(|e| e.path()).collect();
    disks.sort();
    for d in disks {
        let name = d.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if ["loop", "ram", "zram", "sr", "dm-", "md"].iter().any(|p| name.starts_with(p)) {
            continue;
        }
        let sectors: f64 = read(d.join("size")).and_then(|s| s.parse().ok()).unwrap_or(0.0);
        if sectors == 0.0 {
            continue;
        }
        let model = read(d.join("device/model")).unwrap_or_else(|| "disk".into());
        let kind = if name.starts_with("nvme") {
            "NVMe SSD"
        } else if read(d.join("queue/rotational")).as_deref() == Some("1") {
            "HDD"
        } else {
            "SSD"
        };
        let removable = if read(d.join("removable")).as_deref() == Some("1") { ", removable" } else { "" };
        rows.push((
            name,
            format!("{model}, {}, {kind}{removable}", gib(sectors * 512.0)),
        ));
    }
    rows
}

fn network() -> Vec<(String, String)> {
    let mut rows = Vec::new();
    let Some(out) = run("ip", &["-br", "addr"]) else { return rows };
    for line in out.lines() {
        let p: Vec<&str> = line.split_whitespace().collect();
        let Some(&name) = p.first() else { continue };
        if name == "lo" || name.starts_with("docker") || name.starts_with("veth") || name.starts_with("br-") {
            continue;
        }
        let state = p.get(1).copied().unwrap_or("");
        let ipv4: Vec<&str> = p.iter().skip(2).copied().filter(|a| !a.contains(':')).collect();
        let kind = if Path::new(&format!("/sys/class/net/{name}/wireless")).exists() {
            "WiFi"
        } else {
            "Ethernet"
        };
        let addr = if ipv4.is_empty() { "no address".to_string() } else { ipv4.join(", ") };
        rows.push((name.to_string(), format!("{kind}, {state}, {addr}")));
    }
    rows
}

/// Vendor and device names from the hwdata pci.ids database.
struct PciIds(String);

impl PciIds {
    fn load() -> Self {
        Self(fs::read_to_string("/usr/share/hwdata/pci.ids").unwrap_or_default())
    }

    /// `vendor`/`device` as in sysfs ("0x10de"). Returns "NVIDIA GP104 [GeForce GTX 1070]".
    fn name(&self, vendor: &str, device: &str) -> Option<String> {
        let v = vendor.trim_start_matches("0x").to_lowercase();
        let d = device.trim_start_matches("0x").to_lowercase();
        let mut vendor_name = None;
        for line in self.0.lines() {
            if let Some(vn) = &vendor_name {
                if !line.starts_with('\t') && !line.starts_with('#') && !line.is_empty() {
                    break; // next vendor: device not listed
                }
                if let Some(rest) = line.strip_prefix('\t') {
                    if !rest.starts_with('\t') && rest.starts_with(&d) {
                        return Some(format!("{vn} {}", rest[d.len()..].trim()));
                    }
                }
            } else if line.starts_with(&v) && line.as_bytes().get(4) == Some(&b' ') {
                let full = line[4..].trim();
                // "NVIDIA Corporation" -> "NVIDIA", "Advanced Micro Devices, Inc. [AMD/ATI]" -> "AMD/ATI"
                let short = full
                    .split_once('[')
                    .map(|(_, b)| b.trim_end_matches(']').to_string())
                    .unwrap_or_else(|| full.trim_end_matches(" Corporation").to_string());
                vendor_name = Some(short);
            }
        }
        vendor_name
    }
}
