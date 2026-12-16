//! Packages page: update this app, remove applications, unused dependencies and the
//! package cache.
//! Each action opens a terminal where pacman shows what it will do and asks first;
//! the lists reload when this window gets the focus back.

use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::Page;
use crate::packages::{self, Package, State};
use crate::update::{self, Source};
use crate::files::size_text;
use crate::{search, ui};

pub const PAGE: Page = Page {
    id: "packages",
    title: "Packages",
    section: super::Section::System,
    icon: "package-x-generic-symbolic",
    keywords: &[
        "Packages", "Applications", "Uninstall", "Remove apps", "Unused dependencies", "Orphans",
        "Package cache", "Clean up", "Disk space", "pacman", "Update", "Version",
        "Balíčky", "Aplikace", "Odinstalovat", "Odebrat aplikaci", "Nepoužívané závislosti",
        "Mezipaměť", "Vyčistit", "Místo na disku", "Aktualizace", "Verze",
    ],
    available: super::always,
    build,
};

/// The widgets and the state that functions other than `build` use, shared through `Rc`.
struct Ui {
    /// what is shown, None before the first load
    shown: RefCell<Option<State>>,
    /// pacman is being asked: another load waits for it
    loading: Cell<bool>,
    filter: gtk::SearchEntry,
    /// Applications only, or all installed packages.
    kind: gtk::DropDown,
    /// The packages that match the filter (`show_list`).
    list: gtk::Box,
    /// How many packages the list shows.
    count: gtk::Label,
    /// The version of this app.
    version: gtk::Label,
    /// What Check for updates found (`note`).
    update_note: gtk::Label,
    check: gtk::Button,
    /// Installs the update found; its label says how.
    update: gtk::Button,
    /// Where this app came from (repository, GitHub package, a build of its sources).
    source: RefCell<Source>,
    /// what the update button runs
    script: RefCell<Option<String>>,
    /// an update was started in a terminal: look at the result when the window is used again
    updating: Cell<bool>,
    /// Count and size of the unused dependencies.
    unused: gtk::Label,
    /// Their names.
    unused_names: gtk::Label,
    remove_unused: gtk::Button,
    /// Count and size of the package cache.
    cache: gtk::Label,
    /// Deletes old versions from the cache.
    clean: gtk::Button,
    /// Deletes the whole cache.
    empty: gtk::Button,
    /// Reads the packages again (`load`).
    reload: gtk::Button,
    status: ui::Status,
}

/// Builds the page: this app's version and updates, unused dependencies, the package
/// cache, the installed packages, the footer.
fn build(win: &gtk::ApplicationWindow) -> gtk::Widget {
    let (scroll, page, _) = ui::page(
        "Packages",
        "Remove applications and free disk space. Each action opens a terminal, where pacman \
         lists what it will do and asks before doing it.",
    );
    let ui = Rc::new(Ui {
        shown: RefCell::new(None),
        loading: Cell::new(false),
        filter: gtk::SearchEntry::builder().placeholder_text("Filter by name").hexpand(true).build(),
        kind: gtk::DropDown::from_strings(&["Applications", "All installed packages"]),
        list: gtk::Box::new(gtk::Orientation::Vertical, 8),
        count: ui::value(),
        version: ui::value(),
        update_note: ui::dim(""),
        check: gtk::Button::with_label("Check for updates"),
        update: gtk::Button::builder().css_classes(["suggested-action"]).visible(false).build(),
        source: RefCell::new(Source::Unknown),
        script: RefCell::new(None),
        updating: Cell::new(false),
        unused: ui::value(),
        unused_names: ui::dim(""),
        remove_unused: gtk::Button::builder().label("Remove unused…").halign(gtk::Align::Start).build(),
        cache: ui::value(),
        clean: gtk::Button::with_label("Delete old packages…"),
        empty: gtk::Button::builder().label("Delete everything…").css_classes(["destructive-action"]).margin_start(24).build(),
        reload: gtk::Button::with_mnemonic("_Reload"),
        status: ui::Status::new(),
    });

    let (g, inner) = ui::group("PivOS Settings");
    inner.append(&ui::row("Version", &ui.version));
    ui.version.set_text(update::VERSION);
    ui.update_note.set_visible(false);
    inner.append(&ui.update_note);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    buttons.append(&ui.check);
    buttons.append(&ui.update);
    inner.append(&buttons);
    page.append(&g);

    let (g, inner) = ui::group("Unused dependencies");
    inner.append(&ui::row("Installed for something that is gone", &ui.unused));
    ui.unused_names.set_selectable(true);
    inner.append(&ui.unused_names);
    inner.append(&ui.remove_unused);
    page.append(&g);

    let (g, inner) = ui::group("Package cache");
    inner.append(&ui::row("Downloaded packages kept on the disk", &ui.cache));
    inner.append(&ui::dim(
        "Old packages are versions that are not installed. Deleting everything also removes \
         the installed versions, so reinstalling one downloads it again.",
    ));
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    buttons.append(&ui.clean);
    buttons.append(&ui.empty);
    inner.append(&buttons);
    page.append(&g);

    let (g, inner) = ui::group("Installed");
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    bar.append(&ui.filter);
    bar.append(&ui.kind);
    inner.append(&bar);
    inner.append(&ui::row("Shown", &ui.count));
    inner.append(&ui.list);
    page.append(&g);

    let footer = ui::footer();
    footer.append(&ui.reload);
    footer.append(ui.status.widget());

    connect(&ui, &scroll, win);
    ui::with_footer(&scroll, &footer)
}

/// What the page does: reads the packages when shown, on Reload and after a terminal;
/// the filter, updates and the remove buttons.
fn connect(ui: &Rc<Ui>, scroll: &gtk::ScrolledWindow, win: &gtk::ApplicationWindow) {
    let u = ui.clone();
    scroll.connect_map(move |_| load(&u));
    let u = ui.clone();
    ui.reload.connect_clicked(move |_| load(&u));
    let u = ui.clone();
    ui.filter.connect_search_changed(move |_| show_list(&u));
    let u = ui.clone();
    ui.kind.connect_selected_notify(move |_| show_list(&u));
    let u = ui.clone();
    ui.check.connect_clicked(move |_| check_updates(&u));
    let u = ui.clone();
    ui.update.connect_clicked(move |_| {
        let Some(script) = u.script.borrow().clone() else { return };
        if u.status.terminal(&script, "install the update") {
            u.updating.set(true);
        }
    });
    let u = ui.clone();
    ui.remove_unused.connect_clicked(move |_| {
        let names = u.shown.borrow().as_ref().map(|s| s.unused.iter().map(|p| p.name.clone()).collect::<Vec<_>>());
        run(&u, names.and_then(|n| packages::remove_script(&n)), "unused dependencies");
    });
    let u = ui.clone();
    ui.clean.connect_clicked(move |_| run(&u, Some(packages::CLEAN_CACHE.into()), "old cached packages"));
    let u = ui.clone();
    ui.empty.connect_clicked(move |_| run(&u, Some(packages::EMPTY_CACHE.into()), "the package cache"));
    // back from the terminal: was the update installed, what is left
    let (u, scroll) = (ui.clone(), scroll.clone());
    ui::on_return(win, move || {
        if u.updating.get() {
            let uu = u.clone();
            ui::bg(update::source, move |s| show_source(&uu, s));
        }
        if scroll.is_mapped() {
            load(&u);
        }
    });
}

/// Opens a terminal that removes `what`; None: the names were not valid package names.
fn run(ui: &Ui, script: Option<String>, what: &str) {
    match script {
        Some(s) => {
            ui.status.terminal(&s, &format!("remove {what}"));
        }
        None => ui.status.error("Nothing to remove"),
    }
}

/// The line under the version (hidden while empty).
fn note(ui: &Ui, text: &str) {
    ui.update_note.set_text(text);
    ui.update_note.set_visible(!text.is_empty());
}

/// After an update from the terminal the new version is on disk, the old one is running.
fn show_source(ui: &Ui, source: Source) {
    let installed = match &source {
        Source::Repo(v) | Source::NoRepo(v) if update::newer(v, update::VERSION) => Some(format!("Version {v}")),
        Source::Checkout(_) | Source::Unknown if update::replaced() => Some("A new build".to_string()),
        _ => None,
    };
    if let Some(what) = installed {
        let text = format!("{what} is installed. Close and open Settings to use it.");
        note(ui, &text);
        ui.update.set_visible(false);
        // the note may be scrolled out of sight
        if ui.updating.replace(false) {
            ui.status.info(&text);
        }
    }
    ui.source.replace(source);
}

/// Check for updates: asks GitHub for the newest version (off the GUI thread) and offers
/// the way to install it that fits where this app came from.
fn check_updates(ui: &Rc<Ui>) {
    // a button that is made insensitive loses the keyboard focus: give it back afterwards
    let focused = ui.check.has_focus();
    ui.check.set_sensitive(false);
    note(ui, "Checking…");
    let ui = ui.clone();
    ui::bg(update::latest, move |r| {
        ui.check.set_sensitive(true);
        ui.update.set_visible(false);
        let text = match r {
            Err(e) => e,
            Ok(v) if !update::newer(&v, update::VERSION) => "This is the newest version.".to_string(),
            Ok(v) => {
                let source = ui.source.borrow();
                let script = update::script(&source, &v);
                ui.update.set_visible(script.is_some());
                ui.update.set_label(match &*source {
                    Source::Repo(_) | Source::NoRepo(_) => "Update the system…",
                    _ => "Install the update…",
                });
                *ui.script.borrow_mut() = script;
                let how = match &*source {
                    Source::Repo(_) => "It is installed together with all other system updates.".to_string(),
                    Source::NoRepo(_) => "The [pivos] repository is not in /etc/pacman.conf, so the system is updated and \
                         then the package from GitHub is installed."
                        .to_string(),
                    Source::Checkout(dir) => format!("It is pulled into {dir}, built there and installed for your user."),
                    Source::Unknown => "This one is not a package and its sources are not known: install it as the README says.".to_string(),
                };
                format!("Version {v} is available. {how}")
            }
        };
        note(&ui, &text);
        ui::log(ui::Event::Info, &text);
        if focused {
            if ui.update.is_visible() { ui.update.grab_focus() } else { ui.check.grab_focus() };
        }
    });
}

/// Reads where this app came from and the packages (off the GUI thread) and shows them.
fn load(ui: &Rc<Ui>) {
    if ui.loading.replace(true) {
        return;
    }
    let ui = ui.clone();
    {
        let ui = ui.clone();
        ui::bg(update::source, move |s| show_source(&ui, s));
    }
    ui::bg(packages::query, move |r| {
        ui.loading.set(false);
        match r {
            // an unchanged list is left alone, it keeps its scroll position
            Ok(s) if ui.shown.borrow().as_ref() == Some(&s) => {}
            Ok(s) => {
                show_summary(&ui, &s);
                *ui.shown.borrow_mut() = Some(s);
                show_list(&ui);
            }
            Err(e) => ui.status.error(&e),
        }
    });
}

/// The unused dependencies and the cache, with their buttons on or off.
fn show_summary(ui: &Ui, s: &State) {
    let bytes = s.unused.iter().map(|p| p.bytes).sum();
    ui.unused.set_text(&if s.unused.is_empty() {
        "none".to_string()
    } else {
        format!(
            "{} package{}, {}",
            s.unused.len(),
            if s.unused.len() == 1 { "" } else { "s" },
            size_text(bytes)
        )
    });
    ui.unused_names.set_text(&s.unused.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", "));
    ui.unused_names.set_visible(!s.unused.is_empty());
    ui.remove_unused.set_sensitive(!s.unused.is_empty());
    ui.cache.set_text(&format!("{} packages, {}", s.cache_files, size_text(s.cache_bytes)));
    ui.clean.set_sensitive(s.cache_files > 0);
    ui.empty.set_sensitive(s.cache_files > 0);
}

/// Lists the packages that match the filter and the kind.
fn show_list(ui: &Rc<Ui>) {
    ui::clear(&ui.list);
    let shown = ui.shown.borrow();
    let Some(s) = shown.as_ref() else { return };
    let apps_only = ui.kind.selected() == 0;
    let query = search::fold(ui.filter.text().trim());
    let mut n = 0;
    for p in &s.packages {
        if (apps_only && !p.app) || !search::fold(&p.name).contains(&query) {
            continue;
        }
        ui.list.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        ui.list.append(&package_row(ui, p));
        n += 1;
    }
    ui.count.set_text(&n.to_string());
}

/// A package: name, description, size, and Remove… or why it cannot be removed.
fn package_row(ui: &Rc<Ui>, p: &Package) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let blocked = packages::blocked(p);
    // one line per package: a long description ends with "…"
    let texts = ui::item_texts(&p.name, &[]);
    let desc = ui::note(&p.description);
    desc.set_wrap(false);
    desc.set_ellipsize(gtk::pango::EllipsizeMode::End);
    texts.append(&desc);
    let size = ui::value();
    size.set_text(&size_text(p.bytes));
    b.append(&texts);
    b.append(&size);
    // the same width with a button or a reason, so the sizes line up
    let end = gtk::Box::builder().width_request(140).hexpand(false).build();
    b.append(&end);
    match blocked {
        // the reason is written out: a tooltip does not show on a disabled button
        Some(why) => {
            let l = ui::note(&why);
            l.set_wrap(false);
            l.set_ellipsize(gtk::pango::EllipsizeMode::End);
            l.set_tooltip_text(Some(&why));
            l.set_max_width_chars(18);
            l.set_hexpand(true);
            l.set_xalign(1.0);
            end.append(&l);
        }
        None => {
            let btn = gtk::Button::builder().label("Remove…").valign(gtk::Align::Center).halign(gtk::Align::End).hexpand(true).build();
            let (ui, name) = (ui.clone(), p.name.clone());
            btn.connect_clicked(move |_| run(&ui, packages::remove_script(std::slice::from_ref(&name)), &name));
            end.append(&btn);
        }
    }
    b
}
