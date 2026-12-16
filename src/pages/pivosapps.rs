//! PivOS Apps page: install, update and remove PivOS's own apps (the [pivos] repository,
//! see repo.rs). The list shows at once from the last download and is downloaded again
//! when it is older than a few minutes. Each action opens a terminal where pacman shows
//! what it will do and asks; the list is read again when this window gets the focus back.

use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::Page;
use crate::repo::{self, App, State};
use crate::files::size_text;
use crate::{secrets, ui};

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

/// The widgets and the state that functions other than `build` use, shared through `Rc`.
struct Ui {
    /// The list shown, None before the first one.
    shown: RefCell<Option<State>>,
    /// The list is being downloaded: another Check waits for it.
    fetching: Cell<bool>,
    /// How many apps, how many installed, how old the list is.
    summary: gtk::Label,
    /// The "Repository not set up" notice and its button.
    setup: gtk::Box,
    setup_button: gtk::Button,
    /// The "Repository moved" notice and its button.
    moved: gtk::Box,
    move_button: gtk::Button,
    /// Updates every app that has an update; shown only then.
    update_all: gtk::Button,
    /// Downloads the list again (`fetch`).
    check: gtk::Button,
    /// The apps, each with Install, Update or Remove (`app_row`).
    list: gtk::Box,
    status: ui::Status,
    /// an action was started in a terminal: read the installed versions again afterwards
    pending: Cell<bool>,
    /// optional system components from the Arch repositories (Passwords = oo7)
    optional: gtk::Box,
    /// what fill_optional showed last
    optional_installed: Cell<Option<bool>>,
}

/// Builds the page: the repository notices, the apps, the optional components, the footer.
fn build(win: &gtk::ApplicationWindow) -> gtk::Widget {
    let (scroll, page, _) = ui::page(
        "PivOS Apps",
        "Apps made for PivOS. Each action opens a terminal, where pacman lists what it will \
         do and asks before doing it.",
    );
    // systems installed without the PivOS ISO: pacman does not know the repository
    let (setup, setup_button) = ui::notice(
        "Repository not set up",
        "Pacman does not know the PivOS repository, so these apps do not get updates with \
         the rest of the system. Setting it up adds [pivos] to /etc/pacman.conf. Without it \
         the apps can still be installed here, from downloaded files.",
        "Set up the repository…",
        ui::ButtonKind::Normal,
    );
    // systems from before the move: pacman.conf has the old address, which has only Settings
    let (moved, move_button) = ui::notice(
        "Repository moved",
        "The PivOS repository has a new address with more apps; /etc/pacman.conf still has \
         the old one, which is no longer updated. Until it is changed, apps are installed \
         here from downloaded files and do not get updates with the rest of the system.",
        "Use the new address…",
        ui::ButtonKind::Suggested,
    );
    let ui = Rc::new(Ui {
        shown: RefCell::new(None),
        fetching: Cell::new(false),
        summary: ui::dim(""),
        setup,
        setup_button,
        moved,
        move_button,
        update_all: gtk::Button::builder().label("Update all…").css_classes(["suggested-action"]).visible(false).build(),
        check: gtk::Button::with_mnemonic("_Check for updates"),
        list: gtk::Box::new(gtk::Orientation::Vertical, 8),
        status: ui::Status::new(),
        pending: Cell::new(false),
        optional: gtk::Box::new(gtk::Orientation::Vertical, 8),
        optional_installed: Cell::new(None),
    });
    ui.setup.set_visible(false);
    page.append(&ui.setup);
    ui.moved.set_visible(false);
    page.append(&ui.moved);

    let (g, inner) = ui::group("Apps");
    inner.append(&ui.summary);
    inner.append(&ui.list);
    page.append(&g);
    page.append(&ui::note(
        "Installing or updating an app updates the whole system too: Arch does not support \
         updating only a part of it.",
    ));

    let (g, inner) = ui::group("Optional components");
    inner.append(&ui::dim("Parts of the system PivOS leaves out to save memory and downloads. Each adds its page to Settings."));
    inner.append(&ui.optional);
    page.append(&g);
    fill_optional(&ui);

    let footer = ui::footer();
    footer.append(&ui.check);
    footer.append(&ui.update_all);
    footer.append(ui.status.widget());

    connect(&ui, &scroll, win);
    ui::with_footer(&scroll, &footer)
}

/// What the page does: the list when first shown, Check, the terminal actions, and
/// reading the installed versions again after the terminal.
fn connect(ui: &Rc<Ui>, scroll: &gtk::ScrolledWindow, win: &gtk::ApplicationWindow) {
    let u = ui.clone();
    scroll.connect_map(move |_| {
        if u.shown.borrow().is_none() {
            first_show(&u);
        }
    });
    let u = ui.clone();
    ui.check.connect_clicked(move |_| fetch(&u));
    let u = ui.clone();
    ui.update_all.connect_clicked(move |_| {
        let script = u.shown.borrow().as_ref().and_then(|s| repo::install_script(&s.updates(), s.pacman_knows(), &s.server));
        run(&u, script, "update the apps");
    });
    let u = ui.clone();
    ui.setup_button.connect_clicked(move |_| {
        let server = u.shown.borrow().as_ref().map(|s| s.server.clone()).unwrap_or_default();
        run(&u, Some(repo::setup_script(&server)), "set up the repository");
    });
    let u = ui.clone();
    ui.move_button.connect_clicked(move |_| run(&u, Some(repo::move_script()), "change the address of the repository"));
    let u = ui.clone();
    ui::on_return(win, move || {
        if u.pending.replace(false) {
            let optional_changed = fill_optional(&u);
            reread(&u, optional_changed);
        }
    });
}

/// The first time the page is shown: the list downloaded last time at once, and a new
/// one when that is older than `FRESH_SECS` (or there is none).
fn first_show(ui: &Rc<Ui>) {
    let ui = ui.clone();
    ui::bg(repo::cached, move |c| {
        let stale = c.as_ref().and_then(|s| s.age).is_none_or(|a| a > FRESH_SECS);
        if let Some(s) = c {
            show(&ui, s);
        }
        if stale {
            fetch(&ui);
        }
    });
}

/// Opens a terminal to `what`; None: there is no safe way (no checksums, a bad server).
fn run(ui: &Ui, script: Option<String>, what: &str) {
    match script {
        Some(s) => {
            if ui.status.terminal(&s, what) {
                ui.pending.set(true);
            }
        }
        None => ui.status.error(&format!("Cannot {what}: the list has no checksums or a bad server")),
    }
}

/// Check for updates: downloads the list of apps (off the GUI thread) and shows it.
fn fetch(ui: &Rc<Ui>) {
    if ui.fetching.replace(true) {
        return;
    }
    // a button that is made insensitive loses the keyboard focus: give it back afterwards
    let focused = ui.check.has_focus();
    ui.check.set_sensitive(false);
    ui.status.info("Checking…");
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
                ui.status.info(&text);
            }
            Err(e) => {
                if ui.shown.borrow().is_none() {
                    ui.summary.set_text("The list of apps could not be downloaded.");
                }
                ui.status.error(&e);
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
            ui.status.terminal_done(changed > 0 || !same_repo || optional_changed);
        }
        show(&ui, s);
    });
}

/// Shows the list `s`: the notices that apply, the summary and a row per app.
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
    ui::clear(&ui.list);
    for a in &s.apps {
        ui.list.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        ui.list.append(&app_row(ui, a, &s));
    }
    *ui.shown.borrow_mut() = Some(s);
}

/// An app: name, description, version, and the buttons that fit its state.
fn app_row(ui: &Rc<Ui>, a: &App, s: &State) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let version = match (&a.installed, &a.elsewhere) {
        (None, Some(p)) => format!("{} available · not a package: {p} is installed", a.version),
        (None, None) => format!("{} · {}", a.version, size_text(a.bytes)),
        (Some(v), _) if a.has_update() => format!("Installed {v} · {} available", a.version),
        (Some(v), _) => format!("Installed {v}"),
    };
    b.append(&ui::item_texts(&a.name, &[&a.description, &version]));

    let buttons = gtk::Box::builder().spacing(8).valign(gtk::Align::Center).build();
    let ui2 = ui.clone();
    let install = |label: &str, what: String| {
        let btn = ui::styled_button(label, ui::ButtonKind::Suggested);
        let script = repo::install_script(&[a], s.pacman_knows(), &s.server);
        let ui = ui2.clone();
        btn.connect_clicked(move |_| run(&ui, script.clone(), &what));
        btn
    };
    match &a.installed {
        // a second copy as a package would only hide one of them in the PATH
        None if a.elsewhere.is_some() => {}
        None => {
            buttons.append(&install("Install…", format!("install {}", a.name)));
        }
        Some(_) => {
            if a.has_update() {
                buttons.append(&install("Update…", format!("update {}", a.name)));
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
    ui::clear(&ui.optional);
    let installed = secrets::installed();
    let changed = ui.optional_installed.replace(Some(installed)).is_some_and(|before| before != installed);
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    b.append(&ui::item_texts(
        "Passwords",
        &[
            "A password store for apps (oo7, about 24 MB, 8 MB of RAM while logged in): browsers, \
             VS Code and git keep passwords and tokens in it, encrypted with your login password \
             and unlocked when you log in. Adds the Passwords page.",
            if installed { "Installed" } else { "Not installed" },
        ],
    ));
    let btn = if installed {
        ui::styled_button("Remove…", ui::ButtonKind::Normal)
    } else {
        ui::styled_button("Install…", ui::ButtonKind::Suggested)
    };
    btn.set_valign(gtk::Align::Center);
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
