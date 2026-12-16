//! Language page: display language, formats (date, numbers, currency, units)
//! and installing more languages. Takes effect after logging in again.

use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

use super::Page;
use crate::{labwc, locale, ui};

pub const PAGE: Page = Page {
    id: "language",
    title: "Language",
    section: super::Section::Input,
    icon: "preferences-desktop-locale-symbolic",
    keywords: &[
        "Language", "Region", "Locale", "Formats", "Date", "Time format", "Numbers", "Currency",
        "Units", "Install language", "Czech", "English",
        "Jazyk", "Čeština", "Angličtina", "Formát", "Datum", "Čas", "Čísla", "Měna", "Region",
    ],
    available: super::always,
    build,
};

/// The widgets and lists that functions other than `build` use, shared through `Rc`.
struct Ui {
    /// Installed locales (`locale -a`), in the order of `lang` and of `formats` after
    /// its first item.
    installed: RefCell<Vec<String>>,
    /// Locales that can be installed, in the order of `more`.
    available: RefCell<Vec<String>>,
    /// Display language (LANG).
    lang: gtk::DropDown,
    /// Formats (LC_TIME and the others): "Same as display language", then `installed`.
    formats: gtk::DropDown,
    /// A date, a number and an amount of money in the chosen formats.
    preview: gtk::Label,
    /// Languages that are not installed yet; the list can be searched.
    more: gtk::DropDown,
    /// Installs the language picked in `more`, in a terminal.
    install: gtk::Button,
    /// Reads the installed languages and the current choice again.
    reload: gtk::Button,
    /// Saves the choice (`apply`).
    apply: gtk::Button,
    /// Shown after Apply: the language changes at the next login.
    logout: gtk::Button,
    status: ui::Status,
}

/// Builds the page: language and formats with a preview, more languages, the footer.
fn build(_win: &gtk::ApplicationWindow) -> gtk::Widget {
    let (scroll, page, _) = ui::page(
        "Language",
        "Language of applications and how dates, numbers and currency look. \
         Takes effect after you log out and back in.",
    );
    let ui = Rc::new(Ui {
        installed: RefCell::new(Vec::new()),
        available: RefCell::new(Vec::new()),
        lang: gtk::DropDown::from_strings(&[]),
        formats: gtk::DropDown::from_strings(&[]),
        preview: gtk::Label::builder().xalign(0.0).wrap(true).selectable(true).css_classes(["dim-label"]).build(),
        more: gtk::DropDown::builder().enable_search(true).hexpand(true).build(),
        install: gtk::Button::with_label("Install…"),
        reload: gtk::Button::with_mnemonic("_Reload"),
        apply: ui::styled_button("_Apply", ui::ButtonKind::Suggested),
        logout: gtk::Button::builder().label("Log out now").visible(false).margin_start(24).css_classes(["destructive-action"]).build(),
        status: ui::Status::new(),
    });
    // the search in the long list matches the shown names
    ui.more.set_expression(Some(gtk::PropertyExpression::new(
        gtk::StringObject::static_type(),
        None::<gtk::Expression>,
        "string",
    )));

    let (g, inner) = ui::group("Language and region");
    inner.append(&ui::row("Display language", &ui.lang));
    inner.append(&ui::row("Formats (dates, numbers, currency, units)", &ui.formats));
    inner.append(&ui.preview);
    page.append(&g);

    let (g, inner) = ui::group("More languages");
    let more_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    more_row.append(&ui.more);
    more_row.append(&ui.install);
    inner.append(&more_row);
    inner.append(&ui::dim("Installing a language asks for your password in a terminal. Press Reload when it is done."));
    page.append(&g);

    let footer = ui::footer();
    footer.append(&ui.reload);
    footer.append(&ui.apply);
    footer.append(ui.status.widget());
    footer.append(&ui.logout);

    // before connect: filling the dropdowns would update the preview for each change
    load(&ui);
    connect(&ui);
    ui::with_footer(&scroll, &footer)
}

/// What the page does: the preview follows the dropdowns, Reload, Apply, Install, Log out.
fn connect(ui: &Rc<Ui>) {
    for dd in [&ui.lang, &ui.formats] {
        let u = ui.clone();
        dd.connect_selected_notify(move |_| update_preview(&u));
    }
    let u = ui.clone();
    ui.reload.connect_clicked(move |_| load(&u));
    let u = ui.clone();
    ui.apply.connect_clicked(move |_| apply(&u));
    let u = ui.clone();
    ui.install.connect_clicked(move |_| {
        let Some(l) = u.available.borrow().get(u.more.selected() as usize).cloned() else { return };
        u.status.terminal(&locale::install_script(&l), &format!("install {}", locale::name(&l)));
    });
    let u = ui.clone();
    ui.logout.connect_clicked(move |_| {
        if let Err(e) = labwc::log_out() {
            u.status.error(&e);
        }
    });
}

/// Apply: saves the language and formats to ~/.config/locale.conf.
fn apply(ui: &Ui) {
    let installed = ui.installed.borrow();
    let Some(lang) = installed.get(ui.lang.selected() as usize) else { return };
    let formats = (ui.formats.selected() as usize).checked_sub(1).and_then(|i| installed.get(i));
    match locale::save(lang, formats.map(String::as_str)) {
        Ok(()) => {
            ui.status.info("Saved. Log out and back in to use it everywhere.");
            ui.logout.set_visible(true);
        }
        Err(e) => ui.status.error(&e),
    }
}

/// Lists the installed and installable languages and selects the current ones.
fn load(ui: &Rc<Ui>) {
    let installed = locale::installed();
    let available = locale::available(&installed);
    let names: Vec<String> = installed.iter().map(|l| locale::name(l)).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    ui.lang.set_model(Some(&gtk::StringList::new(&names)));
    let mut fmt = vec!["Same as display language"];
    fmt.extend(names.iter());
    ui.formats.set_model(Some(&gtk::StringList::new(&fmt)));
    let more: Vec<String> = available.iter().map(|l| locale::name(l)).collect();
    let more: Vec<&str> = more.iter().map(String::as_str).collect();
    ui.more.set_model(Some(&gtk::StringList::new(&more)));
    ui.install.set_sensitive(!available.is_empty());

    let lang = locale::current("LANG").unwrap_or_else(|| "en_US.UTF-8".into());
    let time = locale::current("LC_TIME");
    if let Some(i) = installed.iter().position(|l| *l == lang) {
        ui.lang.set_selected(i as u32);
    }
    let f = time
        .filter(|t| *t != lang)
        .and_then(|t| installed.iter().position(|l| *l == t))
        .map_or(0, |i| i + 1);
    ui.formats.set_selected(f as u32);
    *ui.installed.borrow_mut() = installed;
    *ui.available.borrow_mut() = available;
    update_preview(ui);
}

/// Shows a date, a number and money in the chosen formats (off the GUI thread).
fn update_preview(ui: &Rc<Ui>) {
    let installed = ui.installed.borrow();
    let f = ui.formats.selected() as usize;
    let loc = if f == 0 { installed.get(ui.lang.selected() as usize) } else { installed.get(f - 1) };
    let Some(loc) = loc.cloned() else { return };
    let label = ui.preview.clone();
    ui::bg(move || locale::preview(&loc), move |text| label.set_text(&text));
}
