//! PivOS Apps page: install, update and remove PivOS's own apps (the [pivos] repository,
//! see repo.rs). The list shows at once from the last download and is downloaded again
//! when it is older than a few minutes. Each action opens a terminal where pacman shows
//! what it will do and asks; the list is read again when this window gets the focus back.

use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::Page;
use crate::repo::{self, App, State};
use crate::{packages, secrets, ui};

pub const PAGE: Page = Page {
    id: "pivos-apps",
    title: "PivOS Apps",
    section: super::Section::System,
    icon: "system-software-install-symbolic",
    keywords: &[
        "PivOS apps", "Install", "Update", "Updates", "Store", "Software", "Repository", "pivos",
        "pivos-shot", "Screenshot", "pacman",
        "Aplikace PivOS", "Instalovat", "Nainstalovat", "Aktualizace", "Aktualizovat", "Obchod",
        "Software", "Repozitář",
    ],
    available: super::always,
    build,
};

/// The list is downloaded again when the page is opened and it is older than this.
const FRESH_SECS: u64 = 10 * 60;

struct Ui {
    shown: RefCell<Option<State>>,
    fetching: Cell<bool>,
    summary: gtk::Label,
    setup: gtk::Box,
    moved: gtk::Box,
    update_all: gtk::Button,
    check: gtk::Button,
    list: gtk::Box,
    status: gtk::Label,
    /// an action was started in a terminal: read the installed versions again afterwards
    pending: Cell<bool>,
    /// optional system components from the Arch repositories (Passwords = oo7)
    optional: gtk::Box,
    /// what fill_optional showed last
    optional_installed: Cell<Option<bool>>,
}

fn dim(text: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(text).xalign(0.0).wrap(true).build();
    l.add_css_class("dim-label");
    l
}

fn build(win: &gtk::ApplicationWindow) -> gtk::Widget {
    let (scroll, page) = ui::page(
        "PivOS Apps",
        "Apps made for PivOS. Each action opens a terminal, where pacman lists what it will \
         do and asks before doing it.",
    );
    let ui = Rc::new(Ui {
        shown: RefCell::new(None),
        fetching: Cell::new(false),
        summary: dim(""),
        setup: gtk::Box::new(gtk::Orientation::Vertical, 8),
        moved: gtk::Box::new(gtk::Orientation::Vertical, 8),
        update_all: gtk::Button::builder().label("Update all…").css_classes(["suggested-action"]).visible(false).build(),
        check: gtk::Button::with_mnemonic("_Check for updates"),
        list: gtk::Box::new(gtk::Orientation::Vertical, 8),
        status: gtk::Label::builder().xalign(0.0).wrap(true).hexpand(true).build(),
        pending: Cell::new(false),
        optional: gtk::Box::new(gtk::Orientation::Vertical, 8),
        optional_installed: Cell::new(None),
    });

    // systems installed without the PivOS ISO: pacman does not know the repository
    let (g, inner) = ui::group("Repository not set up");
    inner.append(&dim(
        "Pacman does not know the PivOS repository, so these apps do not get updates with \
         the rest of the system. Setting it up adds [pivos] to /etc/pacman.conf. Without it \
         the apps can still be installed here, from downloaded files.",
    ));
    let setup = gtk::Button::builder().label("Set up the repository…").halign(gtk::Align::Start).build();
    inner.append(&setup);
    ui.setup.append(&g);
    ui.setup.set_visible(false);
    page.append(&ui.setup);

    // systems from before the move: pacman.conf has the old address, which has only Settings
    let (g, inner) = ui::group("Repository moved");
    inner.append(&dim(
        "The PivOS repository has a new address with more apps; /etc/pacman.conf still has \
         the old one, which is no longer updated. Until it is changed, apps are installed \
         here from downloaded files and do not get updates with the rest of the system.",
    ));
    let move_btn = gtk::Button::builder().label("Use the new address…").halign(gtk::Align::Start).build();
    move_btn.add_css_class("suggested-action");
    inner.append(&move_btn);
    ui.moved.append(&g);
    ui.moved.set_visible(false);
    page.append(&ui.moved);

    let (g, inner) = ui::group("Apps");
    inner.append(&ui.summary);
    inner.append(&ui.list);
    page.append(&g);
    let note = dim(
        "Installing or updating an app updates the whole system too: Arch does not support \
         updating only a part of it.",
    );
    note.add_css_class("caption");
    page.append(&note);

    let (g, inner) = ui::group("Optional components");
    inner.append(&dim("Parts of the system PivOS leaves out to save memory and downloads. Each adds its page to Settings."));
    inner.append(&ui.optional);
    page.append(&g);
    fill_optional(&ui);

    let footer = ui::footer();
    footer.append(&ui.check);
    footer.append(&ui.update_all);
    footer.append(&ui.status);

    {
        let ui = ui.clone();
        scroll.connect_map(move |_| {
            if ui.shown.borrow().is_none() {
                let ui2 = ui.clone();
                ui::bg(repo::cached, move |c| {
                    let stale = c.as_ref().and_then(|s| s.age).is_none_or(|a| a > FRESH_SECS);
                    if let Some(s) = c {
                        show(&ui2, s);
                    }
                    if stale {
                        fetch(&ui2);
                    }
                });
            }
        });
    }
    {
        let ui = ui.clone();
        ui.check.clone().connect_clicked(move |_| fetch(&ui));
    }
    {
        let ui = ui.clone();
        ui.update_all.clone().connect_clicked(move |_| {
            let script = ui.shown.borrow().as_ref().and_then(|s| repo::install_script(&s.updates(), s.pacman_knows(), &s.server));
            run(&ui, script, "update the apps");
        });
    }
    {
        let ui = ui.clone();
        setup.connect_clicked(move |_| {
            let server = ui.shown.borrow().as_ref().map(|s| s.server.clone()).unwrap_or_default();
            run(&ui, Some(repo::setup_script(&server)), "set up the repository");
        });
    }
    {
        let ui = ui.clone();
        move_btn.connect_clicked(move |_| run(&ui, Some(repo::move_script()), "change the address of the repository"));
    }
    {
        let ui = ui.clone();
        win.connect_is_active_notify(move |w| {
            if w.is_active() && ui.pending.replace(false) {
                let optional_changed = fill_optional(&ui);
                reread(&ui, optional_changed);
            }
        });
    }
    ui::with_footer(&scroll, &footer)
}

fn run(ui: &Ui, script: Option<String>, what: &str) {
    let result = script.ok_or_else(|| format!("Cannot {what}: the list has no checksums or a bad server")).and_then(|s| ui::open_terminal(&s));
    match result {
        Ok(()) => {
            ui.pending.set(true);
            ui::set_status(&ui.status, &format!("Opened a terminal to {what}"), false);
        }
        Err(e) => ui::set_status(&ui.status, &e, true),
    }
}

fn fetch(ui: &Rc<Ui>) {
    if ui.fetching.replace(true) {
        return;
    }
    // a button that is made insensitive loses the keyboard focus: give it back afterwards
    let focused = ui.check.has_focus();
    ui.check.set_sensitive(false);
    ui::set_status(&ui.status, "Checking…", false);
    let ui = ui.clone();
    ui::bg(repo::fetch, move |r| {
        ui.fetching.set(false);
        ui.check.set_sensitive(true);
        if focused {
            ui.check.grab_focus();
        }
        match r {
            Ok(s) => {
                let n = s.updates().len();
                let text = match n {
                    0 if s.apps.iter().all(|a| a.installed.is_none()) => "List of apps downloaded".to_string(),
                    0 => "Everything is up to date".to_string(),
                    1 => "1 update available".to_string(),
                    _ => format!("{n} updates available"),
                };
                show(&ui, s);
                ui::set_status(&ui.status, &text, false);
            }
            Err(e) => {
                if ui.shown.borrow().is_none() {
                    ui.summary.set_text("The list of apps could not be downloaded.");
                }
                ui::set_status(&ui.status, &e, true);
            }
        }
    });
}

/// After the terminal: the same list, installed versions read again.
/// `optional_changed`: an optional component was installed or removed meanwhile.
fn reread(ui: &Rc<Ui>, optional_changed: bool) {
    let ui = ui.clone();
    ui::bg(repo::cached, move |c| {
        let Some(s) = c else { return };
        let before = ui.shown.borrow().clone();
        // say what happened: the terminal shows it, but it may be closed already
        if let Some(b) = before {
            let changed = s.apps.iter().filter(|a| b.apps.iter().any(|o| o.name == a.name && o.installed != a.installed)).count();
            let same_repo = s.configured == b.configured && s.moved == b.moved;
            let done = changed > 0 || !same_repo || optional_changed;
            let text = if done {
                "Done"
            } else {
                "Nothing changed: the terminal was closed, pacman was stopped or sudo refused"
            };
            ui::set_status(&ui.status, text, !done);
        }
        show(&ui, s);
    });
}

fn show(ui: &Rc<Ui>, s: State) {
    if ui.shown.borrow().as_ref() == Some(&s) {
        return;
    }
    ui.setup.set_visible(!s.configured);
    ui.moved.set_visible(s.moved);
    let installed = s.apps.iter().filter(|a| a.installed.is_some() || a.elsewhere.is_some()).count();
    let updates = s.updates().len();
    let n = s.apps.len();
    let mut text = format!("{n} app{}, {installed} installed", if n == 1 { "" } else { "s" });
    if updates > 0 {
        text += &format!(", {updates} with an update");
    }
    text += &match s.age {
        Some(a) if a < 120 => ". Checked just now.".to_string(),
        Some(a) if a < 2 * 3600 => format!(". Checked {} minutes ago.", a / 60),
        Some(a) if a < 2 * 86400 => format!(". Checked {} hours ago.", a / 3600),
        Some(a) => format!(". Checked {} days ago.", a / 86400),
        None => ". From pacman's database.".to_string(),
    };
    ui.summary.set_text(&text);
    ui.update_all.set_visible(updates > 0);
    ui.update_all.set_label(if updates == 1 { "Update…" } else { "Update all…" });
    while let Some(c) = ui.list.first_child() {
        ui.list.remove(&c);
    }
    for a in &s.apps {
        ui.list.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        ui.list.append(&app_row(ui, a, &s));
    }
    *ui.shown.borrow_mut() = Some(s);
}

fn app_row(ui: &Rc<Ui>, a: &App, s: &State) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let texts = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).hexpand(true).build();
    texts.append(&gtk::Label::builder().label(&a.name).xalign(0.0).build());
    let desc = dim(&a.description);
    desc.add_css_class("caption");
    texts.append(&desc);
    let version = match (&a.installed, &a.elsewhere) {
        (None, Some(p)) => format!("{} available · not a package: {p} is installed", a.version),
        (None, None) => format!("{} · {}", a.version, packages::size_text(a.bytes)),
        (Some(v), _) if a.has_update() => format!("Installed {v} · {} available", a.version),
        (Some(v), _) => format!("Installed {v}"),
    };
    let v = dim(&version);
    v.add_css_class("caption");
    texts.append(&v);
    b.append(&texts);

    let buttons = gtk::Box::builder().spacing(8).valign(gtk::Align::Center).build();
    let ui2 = ui.clone();
    let install = |label: &str, what: String| {
        let btn = gtk::Button::with_label(label);
        let script = repo::install_script(&[a], s.pacman_knows(), &s.server);
        let ui = ui2.clone();
        btn.connect_clicked(move |_| run(&ui, script.clone(), &what));
        btn
    };
    match &a.installed {
        // a second copy as a package would only hide one of them in the PATH
        None if a.elsewhere.is_some() => {}
        None => {
            let btn = install("Install…", format!("install {}", a.name));
            btn.add_css_class("suggested-action");
            buttons.append(&btn);
        }
        Some(_) => {
            if a.has_update() {
                let btn = install("Update…", format!("update {}", a.name));
                btn.add_css_class("suggested-action");
                buttons.append(&btn);
            }
            // not the app the user is in
            if a.name != "pivos-settings" {
                let btn = gtk::Button::with_label("Remove…");
                let script = repo::remove_script(a);
                let (ui, what) = (ui.clone(), format!("remove {}", a.name));
                btn.connect_clicked(move |_| run(&ui, script.clone(), &what));
                buttons.append(&btn);
            }
        }
    }
    b.append(&buttons);
    b
}

/// Optional components: installed or not, with the button that changes it. Returns
/// whether that changed since the last call.
fn fill_optional(ui: &Rc<Ui>) -> bool {
    while let Some(c) = ui.optional.first_child() {
        ui.optional.remove(&c);
    }
    let installed = secrets::installed();
    let changed = ui.optional_installed.replace(Some(installed)).is_some_and(|before| before != installed);
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let texts = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).hexpand(true).build();
    texts.append(&gtk::Label::builder().label("Passwords").xalign(0.0).build());
    let desc = dim(
        "A password store for apps (oo7, about 24 MB, 8 MB of RAM while logged in): browsers, \
         VS Code and git keep passwords and tokens in it, encrypted with your login password \
         and unlocked when you log in. Adds the Passwords page.",
    );
    desc.add_css_class("caption");
    texts.append(&desc);
    let state = dim(if installed { "Installed" } else { "Not installed" });
    state.add_css_class("caption");
    texts.append(&state);
    b.append(&texts);
    let btn = gtk::Button::builder().label(if installed { "Remove…" } else { "Install…" }).valign(gtk::Align::Center).build();
    if !installed {
        btn.add_css_class("suggested-action");
    }
    {
        let ui = ui.clone();
        btn.connect_clicked(move |_| {
            if installed {
                run(&ui, Some(secrets::remove_script()), "remove Passwords (oo7)");
            } else {
                run(&ui, Some(secrets::install_script()), "install Passwords (oo7)");
            }
        });
    }
    b.append(&btn);
    ui.optional.append(&b);
    changed
}
