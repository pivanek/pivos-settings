//! Storage page: free space of each disk, and what takes the space in the home folder,
//! biggest first, with a click to go deeper (like `du -x` sorted).
//! The scans run off the GUI thread and stop when the page is left; nothing scanned is
//! kept after that.

use gtk::prelude::*;
use gtk::{gio, glib};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use super::Page;
use crate::files::{self, size_text};
use crate::storage::{self, Disk, Entry, Kind, Listing, Progress};
use crate::ui;

pub const PAGE: Page = Page {
    id: "storage",
    title: "Storage",
    section: super::Section::System,
    icon: "drive-harddisk-symbolic",
    keywords: &[
        "Storage", "Disk", "Disk space", "Free space", "Space", "Usage", "Biggest folders", "Large files",
        "du", "df", "Cache", "Clean", "btrfs",
        "Úložiště", "Disk", "Místo na disku", "Volné místo", "Největší složky", "Velké soubory",
        "Mezipaměť", "Vyčistit",
    ],
    available: super::always,
    build,
};

/// Rows shown for a folder; the smaller rest is one line.
const ROWS: usize = 60;

/// The widgets and the state that functions other than `build` use, shared through `Rc`.
struct Ui {
    win: gtk::ApplicationWindow,
    /// One row per filesystem (`show_disks`).
    disks: gtk::Box,
    /// The folder shown.
    path: gtk::Label,
    /// Back to the folder above (without scanning it again).
    up: gtk::Button,
    /// Opens the folder shown in the default file manager.
    open: gtk::Button,
    /// Opens a terminal in the folder shown.
    terminal: gtk::Button,
    /// Spinner and "Scanning… N items" while a scan runs.
    progress: gtk::Box,
    spinner: gtk::Spinner,
    progress_label: gtk::Label,
    /// Total of the folder, unreadable folders, the compression note.
    summary: gtk::Label,
    /// The entries of the folder shown.
    list: gtk::Box,
    /// The folders opened so far from home, the shown one last.
    levels: RefCell<Vec<Listing>>,
    /// The scan that runs now; cancelled when another starts or the page is left.
    scan: RefCell<Option<Arc<Progress>>>,
    /// The disks as last read (whether the folder shown is on compressed btrfs).
    disk_list: RefCell<Vec<Disk>>,
    /// Reads the disks and the folder shown again.
    reload: gtk::Button,
    status: ui::Status,
}

/// Builds the page: the disks, the folder view, the footer.
fn build(win: &gtk::ApplicationWindow) -> gtk::Widget {
    let (scroll, page, _) = ui::page(
        "Storage",
        "Free space on each disk, and what takes the space in your home folder. Click a folder to look inside.",
    );
    let ui = Rc::new(Ui {
        win: win.clone(),
        disks: gtk::Box::new(gtk::Orientation::Vertical, 8),
        path: gtk::Label::builder()
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(gtk::pango::EllipsizeMode::Start)
            .css_classes(["value"])
            .build(),
        up: ui::icon_button("go-up-symbolic", "Back to the folder above"),
        open: gtk::Button::with_label("Open in file manager"),
        terminal: gtk::Button::with_label("Open terminal here"),
        progress: gtk::Box::new(gtk::Orientation::Horizontal, 8),
        spinner: gtk::Spinner::new(),
        progress_label: ui::dim(""),
        summary: ui::note(""),
        list: gtk::Box::new(gtk::Orientation::Vertical, 4),
        levels: RefCell::new(Vec::new()),
        scan: RefCell::new(None),
        disk_list: RefCell::new(Vec::new()),
        reload: gtk::Button::with_mnemonic("_Reload"),
        status: ui::Status::new(),
    });

    let (g, inner) = ui::group("Disks");
    inner.append(&ui.disks);
    page.append(&g);

    let (g, inner) = ui::group("What takes the space");
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    bar.append(&ui.up);
    bar.append(&ui.path);
    bar.append(&ui.open);
    bar.append(&ui.terminal);
    inner.append(&bar);
    ui.progress.append(&ui.spinner);
    ui.progress.append(&ui.progress_label);
    ui.progress.set_visible(false);
    inner.append(&ui.progress);
    inner.append(&ui.summary);
    inner.append(&ui.list);
    page.append(&g);

    let footer = ui::footer();
    footer.append(&ui.reload);
    footer.append(ui.status.widget());

    connect(&ui, &scroll);
    ui::with_footer(&scroll, &footer)
}

/// What the page does: reads the disks and scans home when shown, stops and forgets
/// when left; Up, Reload and the folder buttons.
fn connect(ui: &Rc<Ui>, scroll: &gtk::ScrolledWindow) {
    let u = ui.clone();
    scroll.connect_map(move |_| {
        load_disks(&u);
        if u.levels.borrow().is_empty() {
            open(&u, files::home(), false);
        }
    });
    let u = ui.clone();
    scroll.connect_unmap(move |_| forget(&u));
    let u = ui.clone();
    ui.up.connect_clicked(move |_| up(&u));
    let u = ui.clone();
    ui.reload.connect_clicked(move |_| {
        load_disks(&u);
        let current = u.levels.borrow().last().map(|l| l.path.clone());
        open(&u, current.unwrap_or_else(files::home), true);
    });
    let u = ui.clone();
    ui.open.connect_clicked(move |_| {
        let Some(dir) = shown_path(&u) else { return };
        let uri = gio::File::for_path(&dir).uri();
        let ctx = gtk::prelude::WidgetExt::display(&u.win).app_launch_context();
        if let Err(e) = gio::AppInfo::launch_default_for_uri(&uri, Some(&ctx)) {
            u.status.error(&format!("Cannot open {}: {e}", dir.display()));
        }
    });
    let u = ui.clone();
    ui.terminal.connect_clicked(move |_| {
        let Some(dir) = shown_path(&u) else { return };
        if let Err(e) = ui::open_terminal_in(&dir) {
            u.status.error(&e);
        }
    });
}

/// The folder shown, if one is.
fn shown_path(ui: &Ui) -> Option<PathBuf> {
    ui.levels.borrow().last().map(|l| l.path.clone())
}

/// The page was left: stop the scan and drop everything scanned.
fn forget(ui: &Ui) {
    if let Some(p) = ui.scan.borrow_mut().take() {
        p.cancel();
    }
    ui.levels.borrow_mut().clear();
    ui::clear(&ui.list);
    ui.summary.set_text("");
    ui.progress.set_visible(false);
    ui.spinner.stop();
}

/// Reads the disks (off the GUI thread) and shows them.
fn load_disks(ui: &Rc<Ui>) {
    let ui = ui.clone();
    ui::bg(storage::disks, move |r| match r {
        Ok(d) => {
            show_disks(&ui, &d);
            *ui.disk_list.borrow_mut() = d;
            show_summary(&ui);
        }
        Err(e) => ui.status.error(&e),
    });
}

/// One row per filesystem: where it is mounted, a bar, free of total.
fn show_disks(ui: &Ui, disks: &[Disk]) {
    ui::clear(&ui.disks);
    if disks.is_empty() {
        ui.disks.append(&ui::dim("No disks found"));
    }
    for (i, d) in disks.iter().enumerate() {
        if i > 0 {
            ui.disks.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        }
        let b = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let detail = format!("{} · {}{}", d.device, d.fstype, if d.compressed { ", compressed" } else { "" });
        let texts = ui::item_texts(&d.mounts.join("  "), &[&detail]);
        b.append(&texts);
        let right = gtk::Box::new(gtk::Orientation::Vertical, 4);
        right.set_valign(gtk::Align::Center);
        let bar = level_bar(d.fraction(), 220);
        if d.fraction() >= 0.9 {
            bar.add_css_class("storage-full");
        }
        right.append(&bar);
        let numbers = ui::value();
        numbers.set_text(&format!(
            "{} used · {} free · {} total",
            size_text(d.used),
            size_text(d.avail),
            size_text(d.total)
        ));
        right.append(&numbers);
        b.append(&right);
        ui.disks.append(&b);
    }
}

/// A thin bar filled to `fraction` (0.0 to 1.0).
fn level_bar(fraction: f64, width: i32) -> gtk::LevelBar {
    let bar = gtk::LevelBar::builder().min_value(0.0).max_value(1.0).value(fraction).width_request(width).build();
    // one colour for any level (the CSS colours it), not GTK's low/high/full steps
    for name in [gtk::LEVEL_BAR_OFFSET_LOW, gtk::LEVEL_BAR_OFFSET_HIGH, gtk::LEVEL_BAR_OFFSET_FULL] {
        bar.remove_offset_value(Some(name));
    }
    bar.add_css_class("storage");
    bar.set_valign(gtk::Align::Center);
    bar
}

/// Scans `dir` off the GUI thread with a progress line, then shows it: as a new level
/// (a folder inside the one shown) or, with `replace`, instead of the shown one (Reload).
/// A scan that still runs is cancelled.
fn open(ui: &Rc<Ui>, dir: PathBuf, replace: bool) {
    if let Some(old) = ui.scan.borrow_mut().take() {
        old.cancel();
    }
    let progress = Arc::new(Progress::default());
    *ui.scan.borrow_mut() = Some(progress.clone());
    ui.status.clear();
    ui.progress_label.set_text(&format!("Scanning {}…", dir.display()));
    ui.progress.set_visible(true);
    ui.spinner.start();
    set_buttons(ui, false);

    // the count of items read, until this scan is no longer the current one
    {
        let (ui, progress) = (ui.clone(), progress.clone());
        glib::timeout_add_local(std::time::Duration::from_millis(200), move || {
            if !is_current(&ui, &progress) {
                return glib::ControlFlow::Break;
            }
            let n = progress.items.load(Ordering::Relaxed);
            ui.progress_label.set_text(&format!("Scanning… {n} items"));
            glib::ControlFlow::Continue
        });
    }

    let (u, p) = (ui.clone(), progress.clone());
    ui::bg(
        move || storage::scan(&dir, &p),
        move |r| {
            if !is_current(&u, &progress) {
                return; // cancelled, or another folder was opened meanwhile
            }
            u.scan.borrow_mut().take();
            u.progress.set_visible(false);
            u.spinner.stop();
            match r {
                Ok(listing) => {
                    let mut levels = u.levels.borrow_mut();
                    if replace {
                        levels.pop();
                    }
                    levels.push(listing);
                }
                Err(e) => u.status.error(&e),
            }
            show_level(&u);
        },
    );
}

/// Whether `progress` belongs to the scan that runs now.
fn is_current(ui: &Ui, progress: &Arc<Progress>) -> bool {
    ui.scan.borrow().as_ref().is_some_and(|p| Arc::ptr_eq(p, progress))
}

/// The folder buttons: off while scanning; Up only below home.
fn set_buttons(ui: &Ui, on: bool) {
    let levels = ui.levels.borrow().len();
    ui.up.set_sensitive(on && levels > 1);
    ui.open.set_sensitive(on && levels > 0);
    ui.terminal.set_sensitive(on && levels > 0);
}

/// Back to the folder above, as it was scanned.
fn up(ui: &Rc<Ui>) {
    if ui.levels.borrow().len() > 1 {
        ui.levels.borrow_mut().pop();
        show_level(ui);
    }
}

/// Shows the last level: its path, summary and the biggest entries.
fn show_level(ui: &Rc<Ui>) {
    set_buttons(ui, true);
    ui::clear(&ui.list);
    let levels = ui.levels.borrow();
    let Some(l) = levels.last() else {
        ui.path.set_text("");
        return;
    };
    ui.path.set_text(&display_path(&l.path));
    let max = l.entries.first().map_or(0, |e| e.bytes);
    for (i, e) in l.entries.iter().take(ROWS).enumerate() {
        if i > 0 {
            ui.list.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        }
        ui.list.append(&entry_row(ui, e, max));
    }
    let rest = &l.entries[l.entries.len().min(ROWS)..];
    if !rest.is_empty() {
        let bytes: u64 = rest.iter().map(|e| e.bytes).sum();
        ui.list.append(&ui::note(&format!("and {} smaller items, {} together", rest.len(), size_text(bytes))));
    }
    if l.entries.is_empty() {
        ui.list.append(&ui::dim("This folder is empty."));
    }
    drop(levels);
    show_summary(ui);
}

/// The line above the list: total, folders that could not be read, compression.
fn show_summary(ui: &Ui) {
    let levels = ui.levels.borrow();
    let Some(l) = levels.last() else { return };
    let mut text = format!("{} in {} items", size_text(l.total()), l.entries.len());
    let unreadable = l.unreadable();
    if unreadable > 0 {
        text += &format!(
            "; {unreadable} folder{} could not be read (not counted)",
            if unreadable == 1 { "" } else { "s" }
        );
    }
    if on_compressed_disk(&ui.disk_list.borrow(), &l.path) {
        text += ". This disk is compressed: sizes are before compression, deleting may free less.";
    }
    ui.summary.set_text(&text);
}

/// Whether `path` is on a disk mounted with compression (the longest mount point that
/// contains it decides).
fn on_compressed_disk(disks: &[Disk], path: &Path) -> bool {
    disks
        .iter()
        .flat_map(|d| d.mounts.iter().map(move |m| (m, d.compressed)))
        .filter(|(m, _)| path.starts_with(m))
        .max_by_key(|(m, _)| m.len())
        .is_some_and(|(_, c)| c)
}

/// `path` with the home folder as "~".
fn display_path(path: &Path) -> String {
    let home = files::home();
    match path.strip_prefix(&home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

/// An entry: icon, name, a bar relative to the biggest one, its size. A folder is a
/// button that opens it.
fn entry_row(ui: &Rc<Ui>, e: &Entry, max: u64) -> gtk::Widget {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let icon = match e.kind {
        Kind::Folder => "folder-symbolic",
        Kind::File => "text-x-generic-symbolic",
        Kind::Unreadable => "action-unavailable-symbolic",
        Kind::OtherDisk => "drive-harddisk-symbolic",
    };
    b.append(&gtk::Image::from_icon_name(icon));
    let note = match e.kind {
        Kind::Unreadable => Some("cannot be read".to_string()),
        Kind::OtherDisk => Some("another disk or subvolume, not counted".to_string()),
        Kind::Folder if e.unreadable > 0 => Some(format!("{} folders inside cannot be read", e.unreadable)),
        _ => None,
    };
    let texts = ui::item_texts(&e.name, &note.as_deref().into_iter().collect::<Vec<_>>());
    if let Some(name) = texts.first_child().and_downcast::<gtk::Label>() {
        name.set_wrap(false);
        name.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    }
    b.append(&texts);
    if !matches!(e.kind, Kind::OtherDisk | Kind::Unreadable) {
        let fraction = if max == 0 { 0.0 } else { e.bytes as f64 / max as f64 };
        b.append(&level_bar(fraction, 140));
    }
    let size = ui::value();
    size.set_width_chars(10);
    size.set_text(&match e.kind {
        Kind::OtherDisk | Kind::Unreadable => "–".to_string(),
        _ => size_text(e.bytes),
    });
    b.append(&size);
    if e.kind != Kind::Folder {
        b.set_margin_start(6);
        b.set_margin_end(6);
        return b.upcast();
    }
    let button = gtk::Button::builder().child(&b).css_classes(["flat"]).build();
    button.set_tooltip_text(Some("Look inside"));
    let (u, name) = (ui.clone(), e.name.clone());
    button.connect_clicked(move |_| {
        let child = u.levels.borrow().last().and_then(|l| l.child(&name));
        if let Some(dir) = child {
            open(&u, dir, false);
        }
    });
    button.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compression_of_the_disk_a_path_is_on() {
        let disk = |mounts: &[&str], compressed| Disk {
            device: "/dev/x".into(),
            fstype: "btrfs".into(),
            mounts: mounts.iter().map(|m| m.to_string()).collect(),
            total: 1,
            used: 0,
            avail: 1,
            compressed,
        };
        let disks = [disk(&["/", "/home"], true), disk(&["/mnt/data"], false)];
        assert!(on_compressed_disk(&disks, Path::new("/home/me/.cache")));
        assert!(!on_compressed_disk(&disks, Path::new("/mnt/data/films")));
        assert!(on_compressed_disk(&disks, Path::new("/mnt/database")), "/mnt/database is not under /mnt/data");
        assert!(!on_compressed_disk(&[], Path::new("/home")));
    }
}
