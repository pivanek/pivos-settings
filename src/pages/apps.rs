//! Default Apps page: which app opens web links, folders, code, images, ... and which
//! terminal Super+Enter starts. A choice applies at once (nothing here can break the
//! screen), like the other per-item pickers.

use gtk::prelude::*;
use std::rc::Rc;

use super::Page;
use crate::defapps::{self, App, Kind};
use crate::ui;

pub const PAGE: Page = Page {
    id: "apps",
    title: "Default Apps",
    section: super::Section::System,
    icon: "view-app-grid-symbolic",
    keywords: &[
        "Default applications", "Browser", "Web browser", "Terminal", "Console", "Editor",
        "Code editor", "IDE", "File manager", "Files", "Mail", "Email", "Images", "Photos",
        "Video", "Music", "PDF", "Open with", "mimeapps",
        "Výchozí aplikace", "Prohlížeč", "Terminál", "Konzole", "Editor", "Správce souborů",
        "Soubory", "Pošta", "Obrázky", "Fotky", "Hudba", "Otevřít v",
    ],
    available: super::always,
    build,
};

fn build(_win: &gtk::ApplicationWindow) -> gtk::Widget {
    let (scroll, page) = ui::page("Default Apps", "Which app opens links, folders and files of each kind.");
    let (g, inner) = ui::group("Open with");
    page.append(&g);
    let note = gtk::Label::builder()
        .label("Saved in ~/.config/mimeapps.list; the terminal in ~/.config/xdg-terminals.list.")
        .xalign(0.0)
        .wrap(true)
        .build();
    note.add_css_class("dim-label");
    note.add_css_class("caption");
    page.append(&note);

    // rebuilt each time the page is shown, so newly installed apps appear
    scroll.connect_map(move |_| {
        while let Some(c) = inner.first_child() {
            inner.remove(&c);
        }
        for (i, k) in defapps::KINDS.iter().enumerate() {
            if i > 0 {
                inner.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
            }
            inner.append(&kind_row(k));
        }
    });
    scroll.upcast()
}

fn kind_row(k: &'static Kind) -> gtk::Box {
    let mut apps = defapps::candidates(k);
    let current = defapps::current(k);
    match &current {
        // a default the app does not declare itself still counts
        Some(id) if !apps.iter().any(|a| &a.id == id) => {
            if let Some(info) = gio_unix::DesktopAppInfo::new(id) {
                apps.insert(0, App { id: id.clone(), name: info.display_name().to_string(), icon: info.icon() });
            }
        }
        _ => {}
    }
    let unset = current.as_ref().is_none_or(|c| !apps.iter().any(|a| &a.id == c));
    if unset && !apps.is_empty() {
        apps.insert(0, App { id: String::new(), name: "Not set".into(), icon: None });
    }
    let apps = Rc::new(apps);

    let control: gtk::Widget = if apps.is_empty() {
        let l = gtk::Label::new(Some("No app installed"));
        l.add_css_class("dim-label");
        l.upcast()
    } else {
        let ids: Vec<&str> = apps.iter().map(|a| a.id.as_str()).collect();
        let dd = gtk::DropDown::builder()
            .model(&gtk::StringList::new(&ids))
            .factory(&app_factory(apps.clone()))
            .width_request(260)
            .build();
        let pos = current.as_ref().and_then(|c| apps.iter().position(|a| &a.id == c)).unwrap_or(0);
        dd.set_selected(pos as u32);
        let apps = apps.clone();
        dd.connect_selected_notify(move |dd| {
            let Some(a) = apps.get(dd.selected() as usize) else { return };
            if a.id.is_empty() {
                return;
            }
            match defapps::set(k, &a.id) {
                Ok(()) => ui::log(ui::Event::Ok, &format!("{}: {}", k.title, a.name)),
                Err(e) => ui::log(ui::Event::Error, &format!("{}: {e}", k.title)),
            }
        });
        dd.upcast()
    };
    let r = ui::row(k.title, &control);
    r.set_margin_top(2);
    r.set_margin_bottom(2);
    r
}

/// Dropdown items: the app's icon and name.
fn app_factory(apps: Rc<Vec<App>>) -> gtk::SignalListItemFactory {
    let f = gtk::SignalListItemFactory::new();
    f.connect_setup(|_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().expect("list item");
        let b = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let img = gtk::Image::builder().pixel_size(16).build();
        b.append(&img);
        b.append(&gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build());
        item.set_child(Some(&b));
    });
    f.connect_bind(move |_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().expect("list item");
        let Some(a) = apps.get(item.position() as usize) else { return };
        let Some(b) = item.child() else { return };
        let Some(img) = b.first_child().and_downcast::<gtk::Image>() else { return };
        let Some(label) = img.next_sibling().and_downcast::<gtk::Label>() else { return };
        match &a.icon {
            Some(icon) => img.set_from_gicon(icon),
            None => img.set_icon_name(None),
        }
        label.set_text(&a.name);
        if a.id.is_empty() {
            label.add_css_class("dim-label");
        } else {
            label.remove_css_class("dim-label");
        }
    });
    f
}
