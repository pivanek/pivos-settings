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

struct Ui {
    installed: RefCell<Vec<String>>,
    available: RefCell<Vec<String>>,
    lang: gtk::DropDown,
    formats: gtk::DropDown,
    preview: gtk::Label,
    more: gtk::DropDown,
    install: gtk::Button,
    status: gtk::Label,
    logout: gtk::Button,
}

fn build(_win: &gtk::ApplicationWindow) -> gtk::Widget {
    let (scroll, page) = ui::page(
        "Language",
        "Language of applications and how dates, numbers and currency look. \
         Takes effect after you log out and back in.",
    );
    let ui = Rc::new(Ui {
        installed: RefCell::new(Vec::new()),
        available: RefCell::new(Vec::new()),
        lang: gtk::DropDown::from_strings(&[]),
        formats: gtk::DropDown::from_strings(&[]),
        preview: gtk::Label::builder().xalign(0.0).wrap(true).selectable(true).build(),
        more: gtk::DropDown::builder().enable_search(true).build(),
        install: gtk::Button::with_label("Install…"),
        status: gtk::Label::builder().xalign(0.0).wrap(true).hexpand(true).build(),
        logout: gtk::Button::builder().label("Log out now").visible(false).margin_start(24).css_classes(["destructive-action"]).build(),
    });
    ui.preview.add_css_class("dim-label");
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
    let hint = gtk::Label::builder()
        .label("Installing a language asks for your password in a terminal. Press Reload when it is done.")
        .xalign(0.0)
        .wrap(true)
        .build();
    hint.add_css_class("dim-label");
    let more_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    ui.more.set_hexpand(true);
    more_row.append(&ui.more);
    more_row.append(&ui.install);
    inner.append(&more_row);
    inner.append(&hint);
    page.append(&g);

    let buttons = ui::footer();
    let reload = gtk::Button::with_label("Reload");
    let apply = gtk::Button::with_label("Apply");
    apply.add_css_class("suggested-action");
    buttons.append(&reload);
    buttons.append(&apply);
    buttons.append(&ui.status);
    buttons.append(&ui.logout);

    load(&ui);
    for dd in [&ui.lang, &ui.formats] {
        let ui = ui.clone();
        dd.connect_selected_notify(move |_| update_preview(&ui));
    }
    {
        let ui = ui.clone();
        reload.connect_clicked(move |_| load(&ui));
    }
    {
        let ui = ui.clone();
        apply.connect_clicked(move |_| {
            let installed = ui.installed.borrow();
            let Some(lang) = installed.get(ui.lang.selected() as usize) else { return };
            let formats = (ui.formats.selected() as usize).checked_sub(1).and_then(|i| installed.get(i));
            match locale::save(lang, formats.map(String::as_str)) {
                Ok(()) => {
                    ui::set_status(&ui.status, "Saved. Log out and back in to use it everywhere.", false);
                    ui.logout.set_visible(true);
                }
                Err(e) => ui::set_status(&ui.status, &e, true),
            }
        });
    }
    {
        let ui = ui.clone();
        ui.install.clone().connect_clicked(move |_| {
            let Some(l) = ui.available.borrow().get(ui.more.selected() as usize).cloned() else { return };
            if let Err(e) = ui::open_terminal(&locale::install_script(&l)) {
                ui::set_status(&ui.status, &e, true);
            }
        });
    }
    {
        let ui = ui.clone();
        ui.logout.clone().connect_clicked(move |_| {
            if let Err(e) = labwc::log_out() {
                ui::set_status(&ui.status, &e, true);
            }
        });
    }
    ui::with_footer(&scroll, &buttons)
}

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

fn update_preview(ui: &Rc<Ui>) {
    let installed = ui.installed.borrow();
    let f = ui.formats.selected() as usize;
    let loc = if f == 0 { installed.get(ui.lang.selected() as usize) } else { installed.get(f - 1) };
    let Some(loc) = loc.cloned() else { return };
    let label = ui.preview.clone();
    ui::bg(move || locale::preview(&loc), move |text| label.set_text(&text));
}
