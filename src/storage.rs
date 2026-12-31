//! Storage: free space of the mounted disks, and what takes the space in a folder
//! (like `du -x`, sorted). No root: the home folder is read as the user.
//!
//! Sizes are the space allocated on the disk (`st_blocks`, what `du` shows), not the
//! apparent size, so sparse files and small files count as what they really hold. On
//! btrfs with compression the kernel tells a user only the size before compression:
//! deleting can free less than shown (the compressed size needs root, as compsize does).

use std::collections::HashSet;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// One filesystem with its mount points (a btrfs filesystem is mounted once per
/// subvolume: /, /home, /var/log, ... all share its space).
#[derive(Debug, Clone, PartialEq)]
pub struct Disk {
    /// "/dev/sda3"
    pub device: String,
    pub fstype: String,
    /// mount points, shortest first ("/" before "/home")
    pub mounts: Vec<String>,
    pub total: u64,
    pub used: u64,
    /// free for the user (without the space reserved for root)
    pub avail: u64,
    /// mounted with compress= / compress-force= (btrfs): sizes in folders are before compression
    pub compressed: bool,
}

impl Disk {
    /// Share of the disk in use, 0.0 to 1.0.
    pub fn fraction(&self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            (self.used as f64 / self.total as f64).clamp(0.0, 1.0)
        }
    }
}

/// A line of /proc/self/mounts.
#[derive(Debug, Clone, PartialEq)]
pub struct Mount {
    pub device: String,
    pub path: String,
    pub fstype: String,
    pub options: String,
}

/// Mounts from the text of /proc/self/mounts (spaces in paths are written `\040`).
pub fn parse_mounts(text: &str) -> Vec<Mount> {
    text.lines()
        .filter_map(|l| {
            let mut p = l.split_whitespace();
            Some(Mount {
                device: unescape(p.next()?),
                path: unescape(p.next()?),
                fstype: p.next()?.to_string(),
                options: p.next().unwrap_or("").to_string(),
            })
        })
        .collect()
}

/// `\040` -> ' ' (octal escapes of /proc/self/mounts).
fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 3 < b.len() && b[i + 1..i + 4].iter().all(|c| (b'0'..=b'7').contains(c)) {
            out.push((b[i + 1] - b'0') * 64 + (b[i + 2] - b'0') * 8 + (b[i + 3] - b'0'));
            i += 4;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Mounts of real disks: a block device, not a loop device, not a read-only image.
fn is_disk(m: &Mount) -> bool {
    m.device.starts_with("/dev/")
        && !m.device.starts_with("/dev/loop")
        && !["squashfs", "iso9660", "erofs", "udf"].contains(&m.fstype.as_str())
}

/// Space of a mounted filesystem: (total, used, available) in bytes.
pub type Space = (u64, u64, u64);

/// The disks from `mounts`, one per device, sizes from `space` (statvfs of a mount
/// point; None when it cannot be read, e.g. a mount point the user may not enter).
pub fn group_disks(mounts: &[Mount], space: impl Fn(&str) -> Option<Space>) -> Vec<Disk> {
    let mut disks: Vec<Disk> = Vec::new();
    for m in mounts.iter().filter(|m| is_disk(m)) {
        let compressed = m.options.split(',').any(|o| o.starts_with("compress"));
        if let Some(d) = disks.iter_mut().find(|d| d.device == m.device) {
            if !d.mounts.contains(&m.path) {
                d.mounts.push(m.path.clone());
            }
            d.compressed |= compressed;
            continue;
        }
        let Some((total, used, avail)) = space(&m.path) else { continue };
        disks.push(Disk {
            device: m.device.clone(),
            fstype: m.fstype.clone(),
            mounts: vec![m.path.clone()],
            total,
            used,
            avail,
            compressed,
        });
    }
    for d in &mut disks {
        d.mounts.sort_by_key(|p| (p.len(), p.clone()));
    }
    // the system disk first, then by mount point
    disks.sort_by_key(|d| (!d.mounts.iter().any(|p| p == "/"), d.mounts[0].clone()));
    disks
}

/// statvfs of `path`.
fn statvfs(path: &str) -> Option<Space> {
    let c = std::ffi::CString::new(path).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
        return None;
    }
    let f = s.f_frsize as u64;
    Some((s.f_blocks as u64 * f, (s.f_blocks as u64 - s.f_bfree as u64) * f, s.f_bavail as u64 * f))
}

/// The mounted disks with their space.
pub fn disks() -> Result<Vec<Disk>, String> {
    let text = std::fs::read_to_string("/proc/self/mounts").map_err(|e| format!("/proc/self/mounts: {e}"))?;
    Ok(group_disks(&parse_mounts(&text), statvfs))
}

/// Text for `pivos-settings storage`.
pub fn as_text(disks: &[Disk]) -> String {
    let mut s = String::new();
    for d in disks {
        s += &format!(
            "{:<16} {:<6} {:>10} used {:>10} free {:>10} total{}  {}\n",
            d.device,
            d.fstype,
            crate::files::size_text(d.used),
            crate::files::size_text(d.avail),
            crate::files::size_text(d.total),
            if d.compressed { "  compressed" } else { "" },
            d.mounts.join(" ")
        );
    }
    s
}

// ---- what takes the space ----

/// What an entry of a folder is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File,
    /// a folder: click to go deeper
    Folder,
    /// a folder that could not be opened (no permission): its size is unknown
    Unreadable,
    /// another filesystem or btrfs subvolume mounted here: not counted (`du -x`)
    OtherDisk,
}

/// An entry of the scanned folder with everything under it.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub name: String,
    pub kind: Kind,
    /// space allocated on the disk
    pub bytes: u64,
    /// folders under it that could not be read (their size is missing in `bytes`)
    pub unreadable: u64,
}

/// A scanned folder: its entries, biggest first.
#[derive(Debug, Clone, PartialEq)]
pub struct Listing {
    pub path: PathBuf,
    pub entries: Vec<Entry>,
}

impl Listing {
    pub fn total(&self) -> u64 {
        self.entries.iter().map(|e| e.bytes).sum()
    }

    /// Folders that could not be read, anywhere under this one.
    pub fn unreadable(&self) -> u64 {
        self.entries.iter().map(|e| e.unreadable + u64::from(e.kind == Kind::Unreadable)).sum()
    }

    /// The folder `name` of this listing, to go deeper.
    pub fn child(&self, name: &str) -> Option<PathBuf> {
        self.entries
            .iter()
            .find(|e| e.name == name && e.kind == Kind::Folder)
            .map(|_| self.path.join(name))
    }
}

/// Shared between a scan and the page: how far it got, and a way to stop it.
#[derive(Default)]
pub struct Progress {
    /// files and folders read so far
    pub items: AtomicU64,
    cancelled: AtomicBool,
}

impl Progress {
    /// Stops the scan (the page was left, or another folder was opened).
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
}

/// The error of a scan that was cancelled.
pub const CANCELLED: &str = "cancelled";

/// Scans `dir`: every entry with the space everything under it takes, on the same
/// filesystem only, without following symbolic links, hard links counted once. Err
/// when `dir` cannot be read, or `CANCELLED`.
pub fn scan(dir: &Path, progress: &Progress) -> Result<Listing, String> {
    let meta = std::fs::symlink_metadata(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let dev = meta.dev();
    let read = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    for e in read.flatten() {
        if progress.is_cancelled() {
            return Err(CANCELLED.into());
        }
        progress.items.fetch_add(1, Ordering::Relaxed);
        let name = e.file_name().to_string_lossy().into_owned();
        let path = e.path();
        let Ok(m) = std::fs::symlink_metadata(&path) else { continue };
        let entry = if m.dev() != dev {
            Entry { name, kind: Kind::OtherDisk, bytes: 0, unreadable: 0 }
        } else if m.is_dir() {
            match folder_size(&path, dev, &mut seen, progress)? {
                Some((bytes, unreadable)) => Entry { name, kind: Kind::Folder, bytes: bytes + allocated(&m), unreadable },
                None => Entry { name, kind: Kind::Unreadable, bytes: allocated(&m), unreadable: 0 },
            }
        } else {
            Entry { name, kind: Kind::File, bytes: once(&m, &mut seen), unreadable: 0 }
        };
        entries.push(entry);
    }
    sort_entries(&mut entries);
    Ok(Listing { path: dir.to_path_buf(), entries })
}

/// Space `path` and everything under it take (on its filesystem, hard links once);
/// 0 when it does not exist. Err only when cancelled.
pub fn size(path: &Path, progress: &Progress) -> Result<u64, String> {
    let Ok(m) = std::fs::symlink_metadata(path) else { return Ok(0) };
    let mut seen = HashSet::new();
    let own = once(&m, &mut seen);
    if !m.is_dir() {
        return Ok(own);
    }
    Ok(own + folder_size(path, m.dev(), &mut seen, progress)?.map_or(0, |(bytes, _)| bytes))
}

/// Biggest first; equal sizes by name.
pub fn sort_entries(entries: &mut [Entry]) {
    entries.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
}

/// Space a file or folder entry itself takes on the disk.
fn allocated(m: &std::fs::Metadata) -> u64 {
    m.blocks() * 512
}

/// `allocated`, but 0 for a hard link already counted.
fn once(m: &std::fs::Metadata, seen: &mut HashSet<(u64, u64)>) -> u64 {
    if m.nlink() > 1 && !m.is_dir() && !seen.insert((m.dev(), m.ino())) {
        return 0;
    }
    allocated(m)
}

/// Space under `dir` (without `dir` itself) and how many folders under it could not
/// be read. None when `dir` itself cannot be read. Folders on another device are skipped.
fn folder_size(
    dir: &Path,
    dev: u64,
    seen: &mut HashSet<(u64, u64)>,
    progress: &Progress,
) -> Result<Option<(u64, u64)>, String> {
    let Ok(first) = std::fs::read_dir(dir) else { return Ok(None) };
    let (mut bytes, mut unreadable) = (0, 0);
    // folders still to read, as paths: an open ReadDir holds a file descriptor and a
    // 32 KB buffer, too much for each folder waiting in a wide tree
    let mut todo: Vec<PathBuf> = Vec::new();
    let mut next = Some(first);
    while let Some(read) = next.take().or_else(|| {
        while let Some(p) = todo.pop() {
            match std::fs::read_dir(&p) {
                Ok(r) => return Some(r),
                Err(_) => unreadable += 1,
            }
        }
        None
    }) {
        for e in read.flatten() {
            if progress.is_cancelled() {
                return Err(CANCELLED.into());
            }
            progress.items.fetch_add(1, Ordering::Relaxed);
            let path = e.path();
            let Ok(m) = std::fs::symlink_metadata(&path) else { continue };
            if m.dev() != dev {
                continue;
            }
            bytes += once(&m, seen);
            if m.is_dir() {
                todo.push(path);
            }
        }
    }
    Ok(Some((bytes, unreadable)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn mounts_and_disks() {
        let text = "/dev/sda3 / btrfs rw,noatime,compress=zstd:3,subvol=/@ 0 0\n\
proc /proc proc rw 0 0\n\
/dev/sda3 /home btrfs rw,noatime,compress=zstd:3,subvol=/@home 0 0\n\
tmpfs /tmp tmpfs rw 0 0\n\
/dev/sda2 /efi vfat rw,relatime 0 0\n\
/dev/loop0 /snap/x squashfs ro 0 0\n\
/dev/nvme0n1p1 /mnt/Steam\\040Library btrfs rw,noatime 0 0\n\
/dev/sda3 /var/log btrfs rw,noatime,compress=zstd:3,subvol=/@log 0 0\n";
        let mounts = parse_mounts(text);
        assert_eq!(mounts.len(), 8);
        assert_eq!(mounts[6].path, "/mnt/Steam Library");
        let disks = group_disks(&mounts, |p| (p != "/efi").then_some((100, 60, 30)));
        // /efi could not be read: left out; the loop device and tmpfs are not disks
        assert_eq!(disks.len(), 2);
        assert_eq!(disks[0].device, "/dev/sda3");
        assert_eq!(disks[0].mounts, vec!["/", "/home", "/var/log"]);
        assert!(disks[0].compressed);
        assert_eq!(disks[1].mounts, vec!["/mnt/Steam Library"]);
        assert!(!disks[1].compressed);
        assert!((disks[0].fraction() - 0.6).abs() < 1e-9);
        assert_eq!(Disk { total: 0, ..disks[0].clone() }.fraction(), 0.0);
    }

    #[test]
    fn unescape_octal() {
        assert_eq!(unescape("/a\\040b\\011c"), "/a b\tc");
        assert_eq!(unescape("/plain\\"), "/plain\\");
        assert_eq!(unescape("/x\\04"), "/x\\04");
    }

    /// A fresh temporary directory for one test.
    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pivos-storage-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn write(path: &Path, bytes: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        // not zeros: no filesystem may store them as a hole
        fs::write(path, vec![7u8; bytes]).unwrap();
    }

    #[test]
    fn biggest_first_and_deeper() {
        let d = tmp("tree");
        write(&d.join("big/a/one.bin"), 300_000);
        write(&d.join("big/two.bin"), 200_000);
        write(&d.join("small/x.bin"), 10_000);
        write(&d.join("file.bin"), 100_000);
        fs::create_dir_all(d.join("empty")).unwrap();
        std::os::unix::fs::symlink(d.join("big"), d.join("link")).unwrap();

        let p = Progress::default();
        let l = scan(&d, &p).unwrap();
        let names: Vec<&str> = l.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names[..3], ["big", "file.bin", "small"]);
        let big = &l.entries[0];
        assert_eq!(big.kind, Kind::Folder);
        assert!(big.bytes >= 500_000, "{}", big.bytes);
        // a symbolic link counts as itself, not as the folder it points to
        let link = l.entries.iter().find(|e| e.name == "link").unwrap();
        assert_eq!(link.kind, Kind::File);
        assert!(link.bytes < 10_000);
        assert!(p.items.load(Ordering::Relaxed) >= 8);
        assert_eq!(l.unreadable(), 0);
        assert_eq!(l.total(), l.entries.iter().map(|e| e.bytes).sum::<u64>());

        // going deeper: the folder's own listing adds up to what its parent showed
        let deeper = scan(&l.child("big").unwrap(), &p).unwrap();
        assert_eq!(deeper.entries[0].name, "a");
        let dir_itself = fs::symlink_metadata(d.join("big")).unwrap().blocks() * 512;
        assert_eq!(deeper.total() + dir_itself, big.bytes);
        assert_eq!(l.child("file.bin"), None, "a file has no listing");
        assert_eq!(l.child("missing"), None);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn hard_links_count_once() {
        let d = tmp("links");
        write(&d.join("a/data.bin"), 400_000);
        fs::create_dir_all(d.join("b")).unwrap();
        fs::hard_link(d.join("a/data.bin"), d.join("b/same.bin")).unwrap();
        let l = scan(&d, &Progress::default()).unwrap();
        let a = l.entries.iter().find(|e| e.name == "a").unwrap().bytes;
        let b = l.entries.iter().find(|e| e.name == "b").unwrap().bytes;
        assert!(a.max(b) >= 400_000 && a.min(b) < 100_000, "a {a} b {b}");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn unreadable_folders_are_shown() {
        use std::os::unix::fs::PermissionsExt;
        let d = tmp("perm");
        write(&d.join("open/locked/secret.bin"), 50_000);
        write(&d.join("closed/x.bin"), 50_000);
        fs::set_permissions(d.join("open/locked"), fs::Permissions::from_mode(0o000)).unwrap();
        fs::set_permissions(d.join("closed"), fs::Permissions::from_mode(0o000)).unwrap();
        // root reads everything: nothing to test then
        if fs::read_dir(d.join("closed")).is_err() {
            let l = scan(&d, &Progress::default()).unwrap();
            let closed = l.entries.iter().find(|e| e.name == "closed").unwrap();
            assert_eq!(closed.kind, Kind::Unreadable);
            let open = l.entries.iter().find(|e| e.name == "open").unwrap();
            assert_eq!((open.kind, open.unreadable), (Kind::Folder, 1));
            assert_eq!(l.unreadable(), 2);
        }
        fs::set_permissions(d.join("open/locked"), fs::Permissions::from_mode(0o755)).unwrap();
        fs::set_permissions(d.join("closed"), fs::Permissions::from_mode(0o755)).unwrap();
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn cancelled_scan_stops() {
        let d = tmp("cancel");
        write(&d.join("a/b.bin"), 1000);
        let p = Progress::default();
        p.cancel();
        assert_eq!(scan(&d, &p), Err(CANCELLED.to_string()));
        assert!(scan(&d.join("missing"), &Progress::default()).is_err());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn sorting() {
        let e = |name: &str, bytes| Entry { name: name.into(), kind: Kind::File, bytes, unreadable: 0 };
        let mut v = vec![e("b", 5), e("a", 5), e("c", 9), e("d", 0)];
        sort_entries(&mut v);
        let names: Vec<&str> = v.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["c", "a", "b", "d"]);
    }
}
