//! Storage page: free space of each disk, the caches (each with its own Clean button and
//! a confirmation that says what goes and whether it comes back), and what takes the
//! space in the home folder, biggest first, with a click to go deeper (like `du -x` sorted).
//! The scans run off the GUI thread and stop when the page is left; nothing scanned is
//! kept after that. System folders (/ and the other mount points) are read by a small
//! read-only helper of this program run through pkexec, so the GUI never runs as root.

use gtk::prelude::*;
use gtk::{gio, glib};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use super::Page;
use crate::caches::{self, Cache, Clean};
use crate::files::{self, size_text};
use crate::storage::{self, Disk, Entry, Kind, Listing, Progress};
use crate::{packages, ui};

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
    /// One row per cache (`show_caches`).
    caches: gtk::Box,
    /// Spinner and text while the caches are measured.
    caches_progress: gtk::Box,
    caches_label: gtk::Label,
    /// The search for caches that runs now.
    caches_scan: RefCell<Option<Arc<Progress>>>,
    /// Where the folder view starts: home, or a system mount point (read as root).
    place: gtk::DropDown,
    /// The places of `place`, same order: None is home.
    places: RefCell<Vec<Option<PathBuf>>>,
    /// Set while `place` is changed by the page itself, not by the user.
    updating_place: Cell<bool>,
    /// The home levels while a system place is shown, to come back without scanning.
    saved_home: RefCell<Vec<Listing>>,
    /// The root helper while a system place is shown.
    helper: RefCell<Option<storage::Helper>>,
    /// The folder asked from the helper: its path, whether it replaces the shown level,
    /// and the entries received so far.
    pending: RefCell<Option<(PathBuf, bool, Vec<Entry>)>>,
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
        "Free space on each disk, caches you can clean, and what takes the space in your home folder.",
    );
    let ui = Rc::new(Ui {
        win: win.clone(),
        disks: gtk::Box::new(gtk::Orientation::Vertical, 8),
        caches: gtk::Box::new(gtk::Orientation::Vertical, 8),
        caches_progress: gtk::Box::new(gtk::Orientation::Horizontal, 8),
        caches_label: ui::dim("Measuring the caches…"),
        caches_scan: RefCell::new(None),
        place: gtk::DropDown::from_strings(&["Home"]),
        places: RefCell::new(vec![None]),
        updating_place: Cell::new(false),
        saved_home: RefCell::new(Vec::new()),
        helper: RefCell::new(None),
        pending: RefCell::new(None),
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

    let (g, inner) = ui::group("Caches");
    let spinner = gtk::Spinner::builder().spinning(true).build();
    ui.caches_progress.append(&spinner);
    ui.caches_progress.append(&ui.caches_label);
    inner.append(&ui.caches_progress);
    inner.append(&ui.caches);
    page.append(&g);

    let (g, inner) = ui::group("What takes the space");
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    ui.place.set_tooltip_text(Some("Home, or a system disk (asks for the administrator password)"));
    bar.append(&ui.place);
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
    let (u, s) = (ui.clone(), scroll.clone());
    // back from a terminal that cleaned something: measure again
    ui::on_return(win, move || {
        if s.is_mapped() && u.caches_scan.borrow().is_none() {
            load_disks(&u);
            load_caches(&u);
        }
    });
    ui::with_footer(&scroll, &footer)
}

/// What the page does: reads the disks and scans home when shown, stops and forgets
/// when left; Up, Reload and the folder buttons.
fn connect(ui: &Rc<Ui>, scroll: &gtk::ScrolledWindow) {
    let u = ui.clone();
    scroll.connect_map(move |_| {
        load_disks(&u);
        load_caches(&u);
        if u.levels.borrow().is_empty() {
            open(&u, files::home(), false);
        }
    });
    let u = ui.clone();
    scroll.connect_unmap(move |_| forget(&u));
    let u = ui.clone();
    ui.up.connect_clicked(move |_| up(&u));
    let u = ui.clone();
    ui.place.connect_selected_notify(move |dd| {
        if u.updating_place.get() {
            return;
        }
        let place = u.places.borrow().get(dd.selected() as usize).cloned().flatten();
        switch_place(&u, place);
    });
    let u = ui.clone();
    ui.reload.connect_clicked(move |_| {
        load_disks(&u);
        load_caches(&u);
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
    if let Some(p) = ui.caches_scan.borrow_mut().take() {
        p.cancel();
    }
    ui::clear(&ui.caches);
    // dropping the helper closes its stdin: it ends, even as root
    ui.helper.borrow_mut().take();
    ui.pending.borrow_mut().take();
    ui.saved_home.borrow_mut().clear();
    select_place(ui, 0);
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
            update_places(&ui, &d);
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

/// Measures the caches off the GUI thread and shows them; a search that still runs is
/// cancelled.
fn load_caches(ui: &Rc<Ui>) {
    if let Some(old) = ui.caches_scan.borrow_mut().take() {
        old.cancel();
    }
    let progress = Arc::new(Progress::default());
    *ui.caches_scan.borrow_mut() = Some(progress.clone());
    ui.caches_progress.set_visible(true);
    ui.caches_label.set_text("Measuring the caches…");
    let (u, p) = (ui.clone(), progress.clone());
    ui::bg(
        move || caches::find_here(&p),
        move |r| {
            let current = u.caches_scan.borrow().as_ref().is_some_and(|p| Arc::ptr_eq(p, &progress));
            if !current {
                return;
            }
            u.caches_scan.borrow_mut().take();
            u.caches_progress.set_visible(false);
            match r {
                Ok(c) => show_caches(&u, c),
                Err(e) => u.status.error(&e),
            }
        },
    );
}

/// One row per cache: what it is, its size, Clean… (or why not now), and what is in it.
fn show_caches(ui: &Rc<Ui>, list: Vec<Cache>) {
    ui::clear(&ui.caches);
    if list.is_empty() {
        ui.caches.append(&ui::dim("No caches found"));
    }
    for (i, c) in list.into_iter().enumerate() {
        if i > 0 {
            ui.caches.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        }
        let b = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let texts = ui::item_texts(&c.title, &[&c.about]);
        // what is in it: the biggest parts (all of them are in the dialog)
        for (name, bytes) in c.items.iter().take(5) {
            texts.append(&ui::note(&format!("{}  {name}", size_text(*bytes))));
        }
        if c.items.len() > 5 {
            texts.append(&ui::note(&format!("and {} more", c.items.len() - 5)));
        }
        b.append(&texts);
        let size = ui::value();
        size.set_width_chars(10);
        size.set_text(&c.bytes.map_or_else(|| "?".to_string(), size_text));
        b.append(&size);
        // the same width with a button or a reason, so the sizes line up
        let end = gtk::Box::builder().width_request(150).hexpand(false).valign(gtk::Align::Center).build();
        match &c.blocked {
            // written out: a tooltip does not show on a disabled button
            Some(why) => {
                let l = ui::note(why);
                l.set_xalign(1.0);
                l.set_hexpand(true);
                end.append(&l);
            }
            None => {
                let btn = gtk::Button::builder().label("Clean…").halign(gtk::Align::End).hexpand(true).build();
                btn.set_sensitive(!c.is_empty());
                let (u, c) = (ui.clone(), Rc::new(c));
                btn.connect_clicked(move |_| confirm_clean(&u, &c));
                end.append(&btn);
            }
        }
        b.append(&end);
        ui.caches.append(&b);
    }
}

/// The confirmation for cleaning `c`: what goes and whether it comes back, the choice
/// it needs (which build folders, how much of the pacman cache), then the cleaning.
fn confirm_clean(ui: &Rc<Ui>, c: &Rc<Cache>) {
    let dialog = ui::Dialog::new(&ui.win, &format!("Clean: {}", c.title), 460);
    dialog.append(&ui::dim(&c.confirm));
    let size = c.bytes.map(|b| format!("Takes {} now.", size_text(b)));
    if let Some(s) = &size {
        dialog.append(&ui::note(s));
    }
    // the choices the dialog offers, read when the button is clicked
    let mut picks: Vec<(gtk::CheckButton, PathBuf)> = Vec::new();
    let mut keep_newest: Option<gtk::CheckButton> = None;
    let action = match &c.clean {
        Clean::Delete(_) | Clean::Command(_) => "_Delete",
        Clean::Terminal(script) => {
            dialog.append(&command_label(script));
            "_Open terminal"
        }
        Clean::Pacman { keep_newest: keep, all } => {
            let k = gtk::CheckButton::with_label(&format!("Keep the installed version of each package ({keep})"));
            let a = gtk::CheckButton::with_label(&format!("Delete every downloaded package ({all})"));
            a.set_group(Some(&k));
            k.set_active(true);
            dialog.append(&k);
            dialog.append(&a);
            keep_newest = Some(k);
            "_Open terminal"
        }
        Clean::Packages(names) => {
            let l = ui::note(&names.join(", "));
            l.set_selectable(true);
            dialog.append(&l);
            "_Open terminal"
        }
        Clean::Pick(paths) => {
            let list = gtk::Box::new(gtk::Orientation::Vertical, 4);
            for ((name, bytes), path) in c.items.iter().zip(paths) {
                let check = gtk::CheckButton::with_label(&format!("{name}  ({})", size_text(*bytes)));
                list.append(&check);
                picks.push((check, path.clone()));
            }
            let scroll = gtk::ScrolledWindow::builder()
                .child(&list)
                .hscrollbar_policy(gtk::PolicyType::Never)
                .propagate_natural_height(true)
                .max_content_height(320)
                .build();
            dialog.append(&scroll);
            "_Delete selected"
        }
    };
    let ok = dialog.buttons("Cancel", action, ui::ButtonKind::Destructive);
    let (u, c, d) = (ui.clone(), c.clone(), dialog.clone());
    ok.connect_clicked(move |_| {
        let title = c.title.clone();
        match &c.clean {
            Clean::Delete(paths) => delete(&u, &title, paths.clone()),
            Clean::Pick(_) => {
                let chosen: Vec<PathBuf> = picks.iter().filter(|(b, _)| b.is_active()).map(|(_, p)| p.clone()).collect();
                if chosen.is_empty() {
                    d.error("Pick at least one folder.");
                    return;
                }
                delete(&u, &title, chosen);
            }
            Clean::Command(argv) => {
                let argv = argv.clone();
                let u2 = u.clone();
                u.status.run(
                    &format!("Cleaning {title}…"),
                    &format!("{title}: cleaned"),
                    move || crate::command::run(&argv[0], &argv[1..].iter().map(String::as_str).collect::<Vec<_>>()).map(|_| ()),
                    move || after_clean(&u2),
                );
            }
            Clean::Terminal(script) => {
                u.status.terminal(script, &format!("clean {title}"));
            }
            Clean::Pacman { keep_newest: keep, all } => {
                let script = if keep_newest.as_ref().is_some_and(|k| k.is_active()) { keep } else { all };
                u.status.terminal(script, &format!("clean {title}"));
            }
            Clean::Packages(names) => match packages::remove_script(names) {
                Some(script) => {
                    u.status.terminal(&script, "remove the unused packages");
                }
                None => u.status.error("Nothing to remove"),
            },
        }
        d.close();
    });
    dialog.present();
}

/// The command a terminal will run, as selectable text.
fn command_label(script: &str) -> gtk::Label {
    gtk::Label::builder().label(script).xalign(0.0).wrap(true).selectable(true).css_classes(["mono"]).build()
}

/// Deletes `paths` off the GUI thread (only inside home and the Steam libraries), then
/// measures again.
fn delete(ui: &Rc<Ui>, title: &str, paths: Vec<PathBuf>) {
    let u = ui.clone();
    ui.status.run(
        &format!("Cleaning {title}…"),
        &format!("{title}: cleaned"),
        move || caches::delete(&paths, &caches::allowed(&files::home())).map(|_| ()),
        move || after_clean(&u),
    );
}

/// After cleaning: the disks and the caches again; the folder view is scanned again
/// when it is used (its sizes are old now).
fn after_clean(ui: &Rc<Ui>) {
    load_disks(ui);
    load_caches(ui);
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
    if ui.helper.borrow().is_some() {
        open_root(ui, dir, replace);
        return;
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

// ---- system places through the root helper ----

/// The places: home, then the mount points of the disks that are not inside home.
fn update_places(ui: &Ui, disks: &[Disk]) {
    let home = files::home();
    let mut places: Vec<Option<PathBuf>> = vec![None];
    for d in disks {
        for m in &d.mounts {
            let p = PathBuf::from(m);
            if !p.starts_with(&home) && !places.contains(&Some(p.clone())) {
                places.push(Some(p));
            }
        }
    }
    if *ui.places.borrow() == places {
        return;
    }
    let shown = ui.places.borrow().get(ui.place.selected() as usize).cloned().flatten();
    let names: Vec<String> = places
        .iter()
        .map(|p| match p {
            None => "Home".to_string(),
            Some(p) if p == Path::new("/") => "System (/)".to_string(),
            Some(p) => p.display().to_string(),
        })
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    ui.updating_place.set(true);
    ui.place.set_model(Some(&gtk::StringList::new(&names)));
    let index = places.iter().position(|p| *p == shown).unwrap_or(0);
    ui.place.set_selected(index as u32);
    ui.updating_place.set(false);
    *ui.places.borrow_mut() = places;
}

/// Selects place `index` without acting on it.
fn select_place(ui: &Ui, index: u32) {
    ui.updating_place.set(true);
    ui.place.set_selected(index);
    ui.updating_place.set(false);
}

/// Shows `place`: home (None) as before, or a system mount point, which starts the
/// root helper (pkexec asks for the password once per visit of the page).
fn switch_place(ui: &Rc<Ui>, place: Option<PathBuf>) {
    if let Some(old) = ui.scan.borrow_mut().take() {
        old.cancel();
    }
    ui.pending.borrow_mut().take();
    let was_home = ui.helper.borrow().is_none();
    if was_home {
        let home_levels = std::mem::take(&mut *ui.levels.borrow_mut());
        if !home_levels.is_empty() {
            *ui.saved_home.borrow_mut() = home_levels;
        }
    }
    let Some(root) = place else {
        back_home(ui);
        return;
    };
    ui.levels.borrow_mut().clear();
    if ui.helper.borrow().is_none() {
        match storage::Helper::start_root() {
            Ok(h) => {
                *ui.helper.borrow_mut() = Some(h);
                poll_helper(ui);
            }
            Err(e) => {
                ui.status.error(&format!("System folders cannot be read: {e}"));
                back_home(ui);
                return;
            }
        }
    }
    open(ui, root, false);
}

/// Home again: the helper ends, the home levels come back (or home is scanned).
fn back_home(ui: &Rc<Ui>) {
    ui.helper.borrow_mut().take();
    ui.pending.borrow_mut().take();
    select_place(ui, 0);
    let saved = std::mem::take(&mut *ui.saved_home.borrow_mut());
    if saved.is_empty() {
        ui.levels.borrow_mut().clear();
        open(ui, files::home(), false);
    } else {
        *ui.levels.borrow_mut() = saved;
        ui.progress.set_visible(false);
        ui.spinner.stop();
        show_level(ui);
    }
}

/// Asks the helper for `dir`; `poll_helper` shows the answer.
fn open_root(ui: &Rc<Ui>, dir: PathBuf, replace: bool) {
    ui.status.clear();
    ui.progress_label.set_text(&format!("Scanning {} as administrator…", dir.display()));
    ui.progress.set_visible(true);
    ui.spinner.start();
    set_buttons(ui, false);
    let sent = ui.helper.borrow_mut().as_mut().map(|h| h.scan(&dir));
    match sent {
        Some(Ok(())) => *ui.pending.borrow_mut() = Some((dir, replace, Vec::new())),
        Some(Err(e)) => {
            ui.status.error(&e);
            back_home(ui);
        }
        None => {}
    }
}

/// Reads what the helper sent, every 150 ms while it runs: progress, the entries of the
/// asked folder, its end; when the helper ends (pkexec refused), back to home.
fn poll_helper(ui: &Rc<Ui>) {
    let ui = ui.clone();
    glib::timeout_add_local(std::time::Duration::from_millis(150), move || {
        let events: Vec<storage::HelperEvent> = match ui.helper.borrow().as_ref() {
            Some(h) => h.events.try_iter().collect(),
            None => return glib::ControlFlow::Break,
        };
        for ev in events {
            match ev {
                storage::HelperEvent::Message(m) => helper_message(&ui, m),
                storage::HelperEvent::Exited(code, err) => {
                    ui.status.error(&storage::refusal_text(code, &err));
                    back_home(&ui);
                    return glib::ControlFlow::Break;
                }
            }
        }
        glib::ControlFlow::Continue
    });
}

/// One message of the helper about the folder asked for (older answers are ignored).
fn helper_message(ui: &Rc<Ui>, m: storage::Message) {
    use storage::Message;
    let mut pending = ui.pending.borrow_mut();
    let Some((path, _, entries)) = pending.as_mut() else { return };
    match m {
        Message::Progress(n) => ui.progress_label.set_text(&format!("Scanning as administrator… {n} items")),
        Message::Entry(e) => entries.push(e),
        Message::Done(p) if p == *path => {
            let (path, replace, mut entries) = pending.take().expect("pending");
            drop(pending);
            storage::sort_entries(&mut entries);
            let mut levels = ui.levels.borrow_mut();
            if replace {
                levels.pop();
            }
            levels.push(Listing { path, entries });
            drop(levels);
            ui.progress.set_visible(false);
            ui.spinner.stop();
            show_level(ui);
        }
        Message::Error(p, e) if p == *path => {
            pending.take();
            drop(pending);
            ui.progress.set_visible(false);
            ui.spinner.stop();
            ui.status.error(&format!("{}: {e}", p.display()));
            show_level(ui);
        }
        _ => {}
    }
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
