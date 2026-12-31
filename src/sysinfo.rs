//! Information about this computer for the About page and `pivos-settings about`.
//! Everything is read without root: /proc, /sys, /etc/os-release, pci.ids and a few
//! quick commands (labwc --version, df, ip).

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use crate::{command, displays, files};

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

pub fn collect() -> Info {
    let pci = PciIds(fs::read_to_string("/usr/share/hwdata/pci.ids").unwrap_or_default());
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
    if let Some(kind) = dmi("chassis_type").as_deref().and_then(chassis_kind) {
        rows.push(("Type".into(), kind.into()));
    }
    if let Some(v) = command::output("systemd-detect-virt", &[]) {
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

/// SMBIOS chassis type (/sys/class/dmi/id/chassis_type) as a word, None when unknown.
fn chassis_kind(t: &str) -> Option<&'static str> {
    match t {
        "3" | "4" | "6" | "7" | "13" | "35" => Some("Desktop"),
        "8" | "9" | "10" | "14" | "31" | "32" => Some("Laptop"),
        "30" => Some("Tablet"),
        "17" | "23" | "28" => Some("Server"),
        _ => None,
    }
}

fn system() -> Vec<(String, String)> {
    let mut rows = Vec::new();
    rows.push((
        "Operating system".into(),
        os_name(&read("/etc/os-release").unwrap_or_default(), read("/etc/pivos-release")),
    ));
    if let Some(k) = read("/proc/sys/kernel/osrelease") {
        rows.push(("Kernel".into(), k));
    }
    if let Some(v) = command::output("labwc", &["--version"]) {
        rows.push(("Desktop".into(), labwc_desktop(&v)));
    }
    let session = std::env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| "-".into());
    rows.push(("Session".into(), session));
    if let Some(up) = read("/proc/uptime").and_then(|u| u.split_whitespace().next()?.parse::<f64>().ok()) {
        rows.push(("Uptime".into(), uptime_text(up)));
    }
    rows
}

/// /etc/pivos-release when there is one, else PRETTY_NAME from os-release.
fn os_name(os_release: &str, pivos: Option<String>) -> String {
    let os: HashMap<&str, &str> = os_release
        .lines()
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k, v.trim_matches('"')))
        .collect();
    pivos.unwrap_or_else(|| os.get("PRETTY_NAME").map_or("Linux", |v| v).to_string())
}

/// "labwc 0.20.3 (+xwayland ...) wlroots-0.20.2" -> "labwc 0.20.3 wlroots-0.20.2"
fn labwc_desktop(version: &str) -> String {
    let ver = version.split_whitespace().nth(1).unwrap_or("");
    let wlr = version.split_whitespace().find(|p| p.starts_with("wlroots")).unwrap_or("");
    format!("labwc {ver} {wlr}").trim().to_string()
}

/// Seconds since boot as "2 d 3 h 4 min" (or "3 h 4 min" under a day).
fn uptime_text(seconds: f64) -> String {
    let m = (seconds / 60.0) as u64;
    if m >= 1440 {
        format!("{} d {} h {} min", m / 1440, m / 60 % 24, m % 60)
    } else {
        format!("{} h {} min", m / 60, m % 60)
    }
}

fn cpu() -> Vec<(String, String)> {
    cpu_rows(
        &read("/proc/cpuinfo").unwrap_or_default(),
        read("/sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_max_freq"),
        read("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor"),
    )
}

/// Rows from /proc/cpuinfo, the maximum frequency in kHz and the cpufreq governor.
fn cpu_rows(info: &str, max_khz: Option<String>, governor: Option<String>) -> Vec<(String, String)> {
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
    if let Some(khz) = max_khz.and_then(|f| f.parse::<f64>().ok()) {
        rows.push(("Max frequency".into(), format!("{:.2} GHz", khz / 1e6)));
    }
    if let Some(g) = governor {
        rows.push(("Governor".into(), g));
    }
    if let Some(flags) = field("flags") {
        rows.push(("Architecture level".into(), arch_level(&flags).into()));
    }
    rows
}

/// x86-64 micro-architecture level from the CPU flags: which optimized CachyOS repo fits.
fn arch_level(flags: &str) -> &'static str {
    let f: std::collections::HashSet<&str> = flags.split_whitespace().collect();
    let has = |list: &[&str]| list.iter().all(|x| f.contains(x));
    if has(&["avx512f", "avx512bw", "avx512cd", "avx512dq", "avx512vl"]) && has(&["avx2", "bmi2", "fma"]) {
        "x86-64-v4"
    } else if has(&["avx2", "bmi1", "bmi2", "fma", "movbe", "f16c", "abm", "xsave"]) {
        "x86-64-v3"
    } else if has(&["sse4_2", "popcnt", "ssse3", "cx16"]) {
        "x86-64-v2"
    } else {
        "x86-64"
    }
}

fn memory() -> Vec<(String, String)> {
    memory_rows(&read("/proc/meminfo").unwrap_or_default(), &read("/proc/swaps").unwrap_or_default())
}

/// Rows from /proc/meminfo and /proc/swaps.
fn memory_rows(meminfo: &str, swaps: &str) -> Vec<(String, String)> {
    let mi: HashMap<&str, f64> = meminfo
        .lines()
        .filter_map(|l| {
            let (k, v) = l.split_once(':')?;
            Some((k, v.split_whitespace().next()?.parse::<f64>().ok()? * 1024.0))
        })
        .collect();
    let g = |k: &str| mi.get(k).copied().unwrap_or(0.0);
    let mut rows = Vec::new();
    if g("MemTotal") > 0.0 {
        let used = g("MemTotal") - g("MemAvailable");
        rows.push(("Total".into(), files::size_text(g("MemTotal") as u64)));
        rows.push((
            "In use".into(),
            format!("{} ({:.0} %)", files::size_text(used as u64), used / g("MemTotal") * 100.0),
        ));
        rows.push(("Available".into(), files::size_text(g("MemAvailable") as u64)));
    }
    // swap devices: zram is compressed RAM, the rest is disk
    let devs: Vec<String> = swaps
        .lines()
        .skip(1)
        .filter_map(|l| {
            let mut p = l.split_whitespace();
            let name = p.next()?;
            let size_kib: f64 = p.nth(1)?.parse().ok()?;
            let kind = if name.contains("zram") { "zram" } else { "disk" };
            Some(format!("{} {kind}", files::size_text((size_kib * 1024.0) as u64)))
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
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
        let version = driver.as_ref().and_then(|d| read(format!("/sys/module/{d}/version")));
        let label = if cards.len() > 1 { format!("GPU {}", i + 1) } else { "GPU".into() };
        rows.push((label, gpu_value(&name, driver, version, read(dev.join("mem_info_vram_total")))));
    }
    if let Ok(outs) = displays::query() {
        rows.extend(display_rows(&outs));
    }
    rows
}

/// "NAME\ndriver: DRIVER VERSION, 8 GB VRAM"; VRAM in bytes as AMD reports it in sysfs.
fn gpu_value(name: &str, driver: Option<String>, version: Option<String>, vram: Option<String>) -> String {
    let driver = driver.unwrap_or_else(|| "no driver".into());
    let version = version.map(|v| format!(" {v}")).unwrap_or_default();
    let mut value = format!("{name}\ndriver: {driver}{version}");
    if let Some(b) = vram.and_then(|b| b.parse::<f64>().ok()) {
        value += &format!(", {} VRAM", files::size_text(b as u64));
    }
    value
}

/// One row per turned-on monitor: its name and current mode.
fn display_rows(outs: &[displays::Output]) -> Vec<(String, String)> {
    outs.iter()
        .filter(|o| o.enabled)
        .map(|o| {
            let c = o.to_conf();
            (
                format!("Display {}", o.name),
                format!("{}\n{}×{} @ {:.0} Hz", o.label(), c.width, c.height, c.refresh),
            )
        })
        .collect()
}

fn storage() -> Vec<(String, String)> {
    let mut rows = Vec::new();
    if let Some(row) = command::output("df", &["-B1", "--output=source,fstype,size,used,avail", "/"])
        .and_then(|df| root_row(&df))
    {
        rows.push(row);
    }
    let mut disks: Vec<_> = fs::read_dir("/sys/block").into_iter().flatten().flatten().map(|e| e.path()).collect();
    disks.sort();
    for d in disks {
        let name = d.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let disk = Disk {
            sectors: read(d.join("size")),
            model: read(d.join("device/model")),
            rotational: read(d.join("queue/rotational")),
            removable: read(d.join("removable")),
        };
        if let Some(row) = disk_row(name, disk) {
            rows.push(row);
        }
    }
    rows
}

/// The root filesystem from `df -B1 --output=source,fstype,size,used,avail /`.
fn root_row(df: &str) -> Option<(String, String)> {
    let p: Vec<&str> = df.lines().nth(1)?.split_whitespace().collect();
    if p.len() != 5 {
        return None;
    }
    let n = |s: &str| s.parse::<f64>().unwrap_or(0.0);
    Some((
        "System (/)".into(),
        format!(
            "{} free of {} ({}, {})",
            files::size_text(n(p[4]) as u64),
            files::size_text(n(p[2]) as u64),
            p[1],
            p[0]
        ),
    ))
}

/// Files of a /sys/block entry.
struct Disk {
    /// size in 512 byte sectors
    sectors: Option<String>,
    model: Option<String>,
    rotational: Option<String>,
    removable: Option<String>,
}

/// A row for a real disk; None for virtual devices (loop, zram, device mapper, ...)
/// and empty ones (a card reader without a card).
fn disk_row(name: String, d: Disk) -> Option<(String, String)> {
    if ["loop", "ram", "zram", "sr", "dm-", "md"].iter().any(|p| name.starts_with(p)) {
        return None;
    }
    let sectors: f64 = d.sectors.and_then(|s| s.parse().ok()).unwrap_or(0.0);
    if sectors == 0.0 {
        return None;
    }
    let model = d.model.unwrap_or_else(|| "disk".into());
    let kind = if name.starts_with("nvme") {
        "NVMe SSD"
    } else if d.rotational.as_deref() == Some("1") {
        "HDD"
    } else {
        "SSD"
    };
    let removable = if d.removable.as_deref() == Some("1") { ", removable" } else { "" };
    let value = format!("{model}, {}, {kind}{removable}", files::size_text((sectors * 512.0) as u64));
    Some((name, value))
}

fn network() -> Vec<(String, String)> {
    let Some(out) = command::output("ip", &["-br", "addr"]) else { return Vec::new() };
    network_rows(&out, |name| Path::new(&format!("/sys/class/net/{name}/wireless")).exists())
}

/// Rows from `ip -br addr`, without loopback and container bridges.
fn network_rows(ip: &str, is_wifi: impl Fn(&str) -> bool) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    for line in ip.lines() {
        let p: Vec<&str> = line.split_whitespace().collect();
        let Some(&name) = p.first() else { continue };
        if name == "lo" || name.starts_with("docker") || name.starts_with("veth") || name.starts_with("br-") {
            continue;
        }
        let state = p.get(1).copied().unwrap_or("");
        let ipv4: Vec<&str> = p.iter().skip(2).copied().filter(|a| !a.contains(':')).collect();
        let kind = if is_wifi(name) { "WiFi" } else { "Ethernet" };
        let addr = if ipv4.is_empty() { "no address".to_string() } else { ipv4.join(", ") };
        rows.push((name.to_string(), format!("{kind}, {state}, {addr}")));
    }
    rows
}

/// Vendor and device names from the hwdata pci.ids database.
struct PciIds(String);

impl PciIds {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn row<'a>(rows: &'a [(String, String)], name: &str) -> Option<&'a str> {
        rows.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    #[test]
    fn firmware_placeholders_are_no_value() {
        assert_eq!(real(Some("ASUSTeK COMPUTER INC.".into())).as_deref(), Some("ASUSTeK COMPUTER INC."));
        for v in ["Default string", "To Be Filled By O.E.M.", "System Product Name", "0", "None"] {
            assert_eq!(real(Some(v.into())), None, "{v}");
        }
        assert_eq!(real(None), None);
        assert_eq!(chassis_kind("3"), Some("Desktop"));
        assert_eq!(chassis_kind("10"), Some("Laptop"));
        assert_eq!(chassis_kind("2"), None);
    }

    #[test]
    fn system_texts() {
        let os = "NAME=\"Arch Linux\"\nPRETTY_NAME=\"Arch Linux\"\nID=arch\n";
        assert_eq!(os_name(os, None), "Arch Linux");
        assert_eq!(os_name(os, Some("PivOS 0.2".into())), "PivOS 0.2");
        assert_eq!(os_name("", None), "Linux");
        assert_eq!(
            labwc_desktop("labwc 0.20.3 (+xwayland +nls +rsvg +libsfdo) wlroots-0.20.2"),
            "labwc 0.20.3 wlroots-0.20.2"
        );
        assert_eq!(labwc_desktop("labwc 0.8.1"), "labwc 0.8.1");
        assert_eq!(uptime_text(3725.4), "1 h 2 min");
        assert_eq!(uptime_text(2.0 * 86400.0 + 3.0 * 3600.0 + 240.0), "2 d 3 h 4 min");
    }

    const CPUINFO: &str = "processor\t: 0\nmodel name\t: AMD Ryzen 7 5800X3D 8-Core Processor\n\
physical id\t: 0\ncore id\t\t: 0\nflags\t\t: fpu sse4_2 popcnt ssse3 cx16 avx2 bmi1 bmi2 fma movbe f16c abm xsave\n\n\
processor\t: 1\nmodel name\t: AMD Ryzen 7 5800X3D 8-Core Processor\nphysical id\t: 0\ncore id\t\t: 0\n\n\
processor\t: 2\nmodel name\t: AMD Ryzen 7 5800X3D 8-Core Processor\nphysical id\t: 0\ncore id\t\t: 1\n";

    #[test]
    fn cpu_from_cpuinfo() {
        let rows = cpu_rows(CPUINFO, Some("4550000".into()), Some("schedutil".into()));
        assert_eq!(row(&rows, "Model"), Some("AMD Ryzen 7 5800X3D 8-Core Processor"));
        assert_eq!(row(&rows, "Cores / threads"), Some("2 / 3"));
        assert_eq!(row(&rows, "Max frequency"), Some("4.55 GHz"));
        assert_eq!(row(&rows, "Governor"), Some("schedutil"));
        assert_eq!(row(&rows, "Architecture level"), Some("x86-64-v3"));
        // a VM without core ids or cpufreq: threads count as cores, no frequency rows
        let rows = cpu_rows("processor : 0\nprocessor : 1\n", None, None);
        assert_eq!(row(&rows, "Cores / threads"), Some("2 / 2"));
        assert_eq!(row(&rows, "Max frequency"), None);
        assert!(cpu_rows("", None, Some("x".into())).iter().all(|(k, _)| k == "Governor"));
    }

    #[test]
    fn architecture_levels() {
        assert_eq!(arch_level("fpu sse2"), "x86-64");
        assert_eq!(arch_level("sse4_2 popcnt ssse3 cx16"), "x86-64-v2");
        assert_eq!(
            arch_level("avx2 bmi1 bmi2 fma movbe f16c abm xsave avx512f avx512bw avx512cd avx512dq avx512vl"),
            "x86-64-v4"
        );
    }

    #[test]
    fn memory_and_swap() {
        let mi = "MemTotal:       16384000 kB\nMemFree:         1000 kB\nMemAvailable:    8192000 kB\n";
        let swaps = "Filename\tType\tSize\tUsed\tPriority\n/dev/zram0 partition 8388604 0 100\n/swapfile file 4194300 0 -2\n";
        let rows = memory_rows(mi, swaps);
        assert_eq!(row(&rows, "Total"), Some(files::size_text(16384000 * 1024).as_str()));
        assert!(row(&rows, "In use").unwrap().ends_with("(50 %)"));
        let swap = row(&rows, "Swap").unwrap();
        assert!(swap.contains("zram") && swap.contains("disk"), "{swap}");
        // unreadable files: no memory rows, swap "none"
        assert_eq!(memory_rows("", ""), vec![("Swap".to_string(), "none".to_string())]);
    }

    #[test]
    fn gpu_and_displays() {
        assert_eq!(
            gpu_value("NVIDIA GP104", Some("nvidia".into()), Some("580.95".into()), None),
            "NVIDIA GP104\ndriver: nvidia 580.95"
        );
        let amd = gpu_value("AMD/ATI Navi", Some("amdgpu".into()), None, Some("8589934592".into()));
        assert!(amd.starts_with("AMD/ATI Navi\ndriver: amdgpu, ") && amd.ends_with(" VRAM"), "{amd}");
        assert_eq!(gpu_value("PCI 0x1234:0x5678", None, None, None), "PCI 0x1234:0x5678\ndriver: no driver");

        // two monitors with different modes, the second rotated, a third one off
        let json = r#"[
            {"name":"DP-2","make":"Samsung","model":"LS27","enabled":true,
             "modes":[{"width":1920,"height":1080,"refresh":179.998,"preferred":true,"current":true}],
             "position":{"x":0,"y":0},"transform":"normal"},
            {"name":"HDMI-A-1","enabled":true,
             "modes":[{"width":2560,"height":1080,"refresh":75.0,"preferred":false,"current":true},
                      {"width":2560,"height":1080,"refresh":60.0,"preferred":true,"current":false}],
             "position":{"x":1920,"y":0},"transform":"270"},
            {"name":"DP-3","enabled":false,"modes":[]}]"#;
        let outs: Vec<displays::Output> = serde_json::from_str(json).unwrap();
        let rows = display_rows(&outs);
        assert_eq!(rows.len(), 2);
        assert_eq!(row(&rows, "Display DP-2"), Some("Samsung LS27 (DP-2)\n1920×1080 @ 180 Hz"));
        // the mode as the monitor runs it, not the rotated logical size
        assert_eq!(row(&rows, "Display HDMI-A-1"), Some("HDMI-A-1\n2560×1080 @ 75 Hz"));
    }

    #[test]
    fn disks() {
        let df = "Filesystem      Type    1B-blocks         Used        Avail\n/dev/nvme0n1p2  btrfs 1000000000000 400000000000 600000000000\n";
        let (k, v) = root_row(df).unwrap();
        assert_eq!(k, "System (/)");
        assert!(v.ends_with("(btrfs, /dev/nvme0n1p2)"), "{v}");
        assert_eq!(root_row("Filesystem\n"), None);
        assert_eq!(root_row(""), None);

        let disk = |sectors: &str, rot: &str, rem: &str| Disk {
            sectors: Some(sectors.into()),
            model: Some("WDC WD20EZRZ".into()),
            rotational: Some(rot.into()),
            removable: Some(rem.into()),
        };
        let (_, v) = disk_row("sda".into(), disk("3907029168", "1", "0")).unwrap();
        assert!(v.starts_with("WDC WD20EZRZ, ") && v.ends_with(", HDD"), "{v}");
        let (_, v) = disk_row("nvme0n1".into(), disk("1000215216", "0", "0")).unwrap();
        assert!(v.ends_with(", NVMe SSD"), "{v}");
        let (_, v) = disk_row("sdb".into(), disk("60000000", "0", "1")).unwrap();
        assert!(v.ends_with(", SSD, removable"), "{v}");
        assert_eq!(disk_row("zram0".into(), disk("16000000", "0", "0")), None);
        assert_eq!(disk_row("loop3".into(), disk("1000", "0", "0")), None);
        assert_eq!(disk_row("sdc".into(), disk("0", "0", "1")), None, "card reader without a card");
        let unknown = Disk { sectors: Some("2048".into()), model: None, rotational: None, removable: None };
        assert!(disk_row("vda".into(), unknown).unwrap().1.starts_with("disk, "));
    }

    #[test]
    fn network_interfaces() {
        let ip = "lo               UNKNOWN        127.0.0.1/8 ::1/128\n\
enp5s0           UP             192.168.1.20/24 fe80::1/64\n\
wlan0            DOWN           \n\
docker0          DOWN           172.17.0.1/16\n\
veth12ab@if2     UP             \n";
        let rows = network_rows(ip, |n| n == "wlan0");
        assert_eq!(
            rows,
            vec![
                ("enp5s0".to_string(), "Ethernet, UP, 192.168.1.20/24".to_string()),
                ("wlan0".to_string(), "WiFi, DOWN, no address".to_string()),
            ]
        );
        assert!(network_rows("", |_| false).is_empty());
    }

    #[test]
    fn pci_names() {
        let ids = PciIds(
            "# comment\n10de  NVIDIA Corporation\n\t1b81  GP104 [GeForce GTX 1070]\n\t\t1043 8599  sub\n\
1002  Advanced Micro Devices, Inc. [AMD/ATI]\n\t73bf  Navi 21\n8086  Intel Corporation\n"
                .into(),
        );
        assert_eq!(ids.name("0x10de", "0x1b81").as_deref(), Some("NVIDIA GP104 [GeForce GTX 1070]"));
        assert_eq!(ids.name("0x1002", "0x73BF").as_deref(), Some("AMD/ATI Navi 21"));
        // device not listed: the vendor alone; vendor not listed: nothing
        assert_eq!(ids.name("0x10de", "0xffff").as_deref(), Some("NVIDIA"));
        assert_eq!(ids.name("0x1234", "0x0001"), None);
    }
}
