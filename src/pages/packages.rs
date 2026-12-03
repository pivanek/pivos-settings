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

struct Ui {
    /// what is shown, None before the first load
    shown: RefCell<Option<State>>,
    loading: Cell<bool>,
    filter: gtk::SearchEntry,
    kind: gtk::DropDown,
    list: gtk::Box,
    count: gtk::Label,
    version: gtk::Label,
    update_note: gtk::Label,
    check: gtk::Button,
    update: gtk::Button,
    source: RefCell<Source>,
    /// what the update button runs
    script: RefCell<Option<String>>,
    /// an update was started in a terminal: look at the result when the window is used again
    updating: Cell<bool>,
    unused: gtk::Label,
    remove_unused: gtk::Button,
    cache: gtk::Label,
    clean: gtk::Button,
    empty: gtk::Button,
    status: gtk::Label,
}

fn dim(text: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(text).xalign(0.0).wrap(true).build();
    l.add_css_class("dim-label");
    l
}

fn value() -> gtk::Label {
    gtk::Label::builder().xalign(1.0).css_classes(["value"]).build()
}

fn build(win: &gtk::ApplicationWindow) -> gtk::Widget {
    let (scroll, page) = ui::page(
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
        count: value(),
        version: value(),
        update_note: dim(""),
        check: gtk::Button::with_label("Check for updates"),
        update: gtk::Button::builder().css_classes(["suggested-action"]).visible(false).build(),
        source: RefCell::new(Source::Unknown),
        script: RefCell::new(None),
        updating: Cell::new(false),
        unused: value(),
        remove_unused: gtk::Button::with_label("Remove unused…"),
        cache: value(),
        clean: gtk::Button::with_label("Delete old packages…"),
        empty: gtk::Button::builder().label("Delete everything…").css_classes(["destructive-action"]).margin_start(24).build(),
        status: gtk::Label::builder().xalign(0.0).wrap(true).hexpand(true).build(),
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
    let names = dim("");
    names.set_selectable(true);
    inner.append(&names);
    ui.remove_unused.set_halign(gtk::Align::Start);
    inner.append(&ui.remove_unused);
    page.append(&g);

    let (g, inner) = ui::group("Package cache");
    inner.append(&ui::row("Downloaded packages kept on the disk", &ui.cache));
    inner.append(&dim(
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
    let reload = gtk::Button::with_label("Reload");
    footer.append(&reload);
    footer.append(&ui.status);

    {
        let ui = ui.clone();
        ui.filter.clone().connect_search_changed(move |_| show_list(&ui));
    }
    {
        let ui = ui.clone();
        ui.kind.clone().connect_selected_notify(move |_| show_list(&ui));
    }
    {
        let ui = ui.clone();
        ui.check.clone().connect_clicked(move |_| check_updates(&ui));
    }
    {
        let ui = ui.clone();
        ui.update.clone().connect_clicked(move |_| {
            let Some(script) = ui.script.borrow().clone() else { return };
            match ui::open_terminal(&script) {
                Ok(()) => {
                    ui.updating.set(true);
                    ui::set_status(&ui.status, "Opened a terminal to install the update", false);
                }
                Err(e) => ui::set_status(&ui.status, &e, true),
            }
        });
    }
    {
        let ui = ui.clone();
        win.connect_is_active_notify(move |w| {
            if w.is_active() && ui.updating.get() {
                let ui = ui.clone();
                ui::bg(update::source, move |s| show_source(&ui, s));
            }
        });
    }
    {
        let ui = ui.clone();
        ui.remove_unused.clone().connect_clicked(move |_| {
            let names = ui.shown.borrow().as_ref().map(|s| s.unused.iter().map(|p| p.name.clone()).collect::<Vec<_>>());
            run(&ui, names.and_then(|n| packages::remove_script(&n)), "unused dependencies");
        });
    }
    {
        let ui = ui.clone();
        ui.clean.clone().connect_clicked(move |_| run(&ui, Some(packages::CLEAN_CACHE.into()), "old cached packages"));
    }
    {
        let ui = ui.clone();
        ui.empty.clone().connect_clicked(move |_| run(&ui, Some(packages::EMPTY_CACHE.into()), "the package cache"));
    }
    let load = {
        let ui = ui.clone();
        Rc::new(move || load(&ui, &names))
    };
    {
        let load = load.clone();
        reload.connect_clicked(move |_| load());
    }
    {
        let load = load.clone();
        scroll.connect_map(move |_| load());
    }
    // back from the terminal
    {
        let scroll = scroll.clone();
        win.connect_is_active_notify(move |w| {
            if w.is_active() && scroll.is_mapped() {
                load();
            }
        });
    }
    ui::with_footer(&scroll, &footer)
}

fn run(ui: &Ui, script: Option<String>, what: &str) {
    let result = script.ok_or_else(|| "nothing to remove".to_string()).and_then(|s| ui::open_terminal(&s));
    match result {
        Ok(()) => ui::set_status(&ui.status, &format!("Opened a terminal to remove {what}"), false),
        Err(e) => ui::set_status(&ui.status, &e, true),
    }
}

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
            ui::set_status(&ui.status, &text, false);
        }
    }
    ui.source.replace(source);
}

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

fn load(ui: &Rc<Ui>, names: &gtk::Label) {
    if ui.loading.replace(true) {
        return;
    }
    let (ui, names) = (ui.clone(), names.clone());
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
                show_summary(&ui, &names, &s);
                *ui.shown.borrow_mut() = Some(s);
                show_list(&ui);
            }
            Err(e) => ui::set_status(&ui.status, &e, true),
        }
    });
}

fn show_summary(ui: &Ui, names: &gtk::Label, s: &State) {
    let bytes = s.unused.iter().map(|p| p.bytes).sum();
    ui.unused.set_text(&if s.unused.is_empty() {
        "none".to_string()
    } else {
        format!(
            "{} package{}, {}",
            s.unused.len(),
            if s.unused.len() == 1 { "" } else { "s" },
            packages::size_text(bytes)
        )
    });
    names.set_text(&s.unused.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", "));
    names.set_visible(!s.unused.is_empty());
    ui.remove_unused.set_sensitive(!s.unused.is_empty());
    ui.cache.set_text(&format!("{} packages, {}", s.cache_files, packages::size_text(s.cache_bytes)));
    ui.clean.set_sensitive(s.cache_files > 0);
    ui.empty.set_sensitive(s.cache_files > 0);
}

fn show_list(ui: &Rc<Ui>) {
    while let Some(c) = ui.list.first_child() {
        ui.list.remove(&c);
    }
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

fn package_row(ui: &Rc<Ui>, p: &Package) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let texts = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).hexpand(true).build();
    texts.append(&gtk::Label::builder().label(&p.name).xalign(0.0).build());
    let blocked = packages::blocked(p);
    let desc = dim(&p.description);
    desc.set_wrap(false);
    desc.set_ellipsize(gtk::pango::EllipsizeMode::End);
    desc.add_css_class("caption");
    texts.append(&desc);
    let size = value();
    size.set_text(&packages::size_text(p.bytes));
    b.append(&texts);
    b.append(&size);
    // the same width with a button or a reason, so the sizes line up
    let end = gtk::Box::builder().width_request(140).hexpand(false).build();
    b.append(&end);
    match blocked {
        // the reason is written out: a tooltip does not show on a disabled button
        Some(why) => {
            let l = dim(&why);
            l.set_wrap(false);
            l.set_ellipsize(gtk::pango::EllipsizeMode::End);
            l.set_tooltip_text(Some(&why));
            l.set_max_width_chars(18);
            l.set_hexpand(true);
            l.set_xalign(1.0);
            l.add_css_class("caption");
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
