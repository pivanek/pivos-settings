//! Startup Apps page: what starts after login (freedesktop autostart, see autostart.rs).
//! A switch applies at once; nothing here changes the running session.

use gtk::gio;
use gtk::prelude::*;
use std::rc::Rc;

use super::Page;
use crate::autostart::{self, Entry};
use crate::ui;

pub const PAGE: Page = Page {
    id: "startup",
    title: "Startup Apps",
    section: super::Section::System,
    icon: "system-run-symbolic",
    keywords: &[
        "Startup", "Autostart", "Login items", "Start at login", "Start with the computer",
        "Steam", "Discord", "Background apps",
        "Po spuštění", "Po přihlášení", "Automatické spuštění", "Spouštění",
    ],
    available: super::always,
    build,
};

struct Ui {
    hook: gtk::Box,
    list: gtk::Box,
    status: gtk::Label,
}

fn build(win: &gtk::ApplicationWindow) -> gtk::Widget {
    let (scroll, page) = ui::page("Startup Apps", "Apps that start after you log in.");
    let ui = Rc::new(Ui {
        hook: gtk::Box::new(gtk::Orientation::Vertical, 8),
        list: gtk::Box::new(gtk::Orientation::Vertical, 8),
        status: gtk::Label::builder().xalign(0.0).wrap(true).hexpand(true).build(),
    });

    // systems installed before this page: labwc's autostart does not run the entries yet
    let (g, inner) = ui::group("Not active");
    let text = gtk::Label::builder()
        .label("These apps do not start yet: ~/.config/labwc/autostart does not run them. Turning it on adds one line there.")
        .xalign(0.0)
        .wrap(true)
        .build();
    let turn_on = gtk::Button::builder().label("Turn on").halign(gtk::Align::Start).build();
    turn_on.add_css_class("suggested-action");
    inner.append(&text);
    inner.append(&turn_on);
    ui.hook.append(&g);
    page.append(&ui.hook);

    let (g, inner) = ui::group("After login");
    inner.append(&ui.list);
    let add = gtk::Button::builder().label("Add app…").halign(gtk::Align::Start).build();
    inner.append(&add);
    page.append(&g);
    let note = gtk::Label::builder()
        .label(
            "Apps that offer \"start with the computer\" (Steam, Discord, …) add themselves here. \
             The desktop itself (panel, background) starts from ~/.config/labwc/autostart.",
        )
        .xalign(0.0)
        .wrap(true)
        .build();
    note.add_css_class("dim-label");
    note.add_css_class("caption");
    page.append(&note);

    let footer = ui::footer();
    footer.append(&ui.status);

    {
        let ui = ui.clone();
        scroll.connect_map(move |_| fill(&ui));
    }
    {
        let ui = ui.clone();
        let add = add.clone();
        turn_on.connect_clicked(move |_| match autostart::hook() {
            Ok(()) => {
                ui::set_status(&ui.status, "Startup apps start at the next login", false);
                fill(&ui);
                // the button is gone with its box: keep the keyboard focus on the page
                add.grab_focus();
            }
            Err(e) => ui::set_status(&ui.status, &e, true),
        });
    }
    {
        let ui = ui.clone();
        let win = win.clone();
        add.connect_clicked(move |_| add_dialog(&ui, &win));
    }
    ui::with_footer(&scroll, &footer)
}

fn fill(ui: &Rc<Ui>) {
    ui.hook.set_visible(!autostart::hooked());
    while let Some(c) = ui.list.first_child() {
        ui.list.remove(&c);
    }
    let entries = autostart::list();
    if entries.is_empty() {
        let l = gtk::Label::builder().label("Nothing starts after login.").xalign(0.0).build();
        l.add_css_class("dim-label");
        ui.list.append(&l);
    }
    for (i, e) in entries.into_iter().enumerate() {
        if i > 0 {
            ui.list.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        }
        ui.list.append(&entry_row(ui, e));
    }
}

fn entry_row(ui: &Rc<Ui>, e: Entry) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let icon = gtk::Image::builder().pixel_size(24).valign(gtk::Align::Center).build();
    if e.icon.starts_with('/') {
        icon.set_from_file(Some(&e.icon));
    } else if !e.icon.is_empty() {
        icon.set_icon_name(Some(&e.icon));
    } else {
        icon.set_icon_name(Some("application-x-executable-symbolic"));
    }
    row.append(&icon);
    let text = gtk::Box::new(gtk::Orientation::Vertical, 2);
    text.set_hexpand(true);
    text.append(&gtk::Label::builder().label(&e.name).xalign(0.0).build());
    let from = if e.system { "from a package" } else { "added by you or the app" };
    let sub = if e.comment.is_empty() { from.to_string() } else { format!("{} · {from}", e.comment) };
    let sub = gtk::Label::builder().label(sub).xalign(0.0).wrap(true).build();
    sub.add_css_class("dim-label");
    sub.add_css_class("caption");
    text.append(&sub);
    row.append(&text);

    if e.user && !e.system {
        let remove = gtk::Button::from_icon_name("user-trash-symbolic");
        remove.set_tooltip_text(Some("Remove from startup"));
        remove.add_css_class("flat");
        remove.set_valign(gtk::Align::Center);
        let ui2 = ui.clone();
        let e2 = e.clone();
        remove.connect_clicked(move |_| match autostart::remove(&e2) {
            Ok(()) => {
                ui::set_status(&ui2.status, &format!("{} removed from startup", e2.name), false);
                fill(&ui2);
            }
            Err(err) => ui::set_status(&ui2.status, &err, true),
        });
        row.append(&remove);
    }
    let switch = gtk::Switch::builder().active(e.enabled).valign(gtk::Align::Center).build();
    {
        let ui = ui.clone();
        switch.connect_active_notify(move |s| match autostart::set_enabled(&e, s.is_active()) {
            Ok(()) => {
                let what = if s.is_active() { "starts" } else { "does not start" };
                ui::set_status(&ui.status, &format!("{} {what} after login", e.name), false);
            }
            Err(err) => ui::set_status(&ui.status, &err, true),
        });
    }
    row.append(&switch);
    row
}

/// Installed apps to pick from; built when opened (like the other pickers).
fn add_dialog(ui: &Rc<Ui>, win: &gtk::ApplicationWindow) {
    let dialog = gtk::Window::builder()
        .title("Start after login")
        .transient_for(win)
        .modal(true)
        .default_width(400)
        .default_height(520)
        .build();
    let b = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(8)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(12)
        .margin_end(12)
        .build();
    let search = gtk::SearchEntry::builder().placeholder_text("Search apps").build();
    let mut apps: Vec<gio_unix::DesktopAppInfo> = gio::AppInfo::all()
        .into_iter()
        .filter(|a| a.should_show())
        .filter_map(|a| a.downcast::<gio_unix::DesktopAppInfo>().ok())
        .collect();
    apps.sort_by_key(|a| a.display_name().to_lowercase());
    let apps = Rc::new(apps);
    let list = gtk::ListBox::new();
    for a in apps.iter() {
        let r = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let img = gtk::Image::builder().pixel_size(20).build();
        if let Some(icon) = a.icon() {
            img.set_from_gicon(&icon);
        }
        r.append(&img);
        r.append(&gtk::Label::builder().label(a.display_name()).xalign(0.0).build());
        list.append(&gtk::ListBoxRow::builder().child(&r).build());
    }
    {
        let apps = apps.clone();
        let search = search.clone();
        list.set_filter_func(move |row| {
            let q = crate::search::fold(&search.text());
            crate::search::fold(&apps[row.index() as usize].display_name()).contains(q.trim())
        });
    }
    {
        let list = list.clone();
        search.connect_search_changed(move |_| list.invalidate_filter());
    }
    let pick = {
        let ui = ui.clone();
        let dialog = dialog.clone();
        move |a: &gio_unix::DesktopAppInfo| {
            let result = match (a.id(), a.filename()) {
                (Some(id), Some(path)) => autostart::add(&id, &path),
                _ => Err("this app has no .desktop file".into()),
            };
            match result {
                Ok(()) => {
                    ui::set_status(&ui.status, &format!("{} starts after login", a.display_name()), false);
                    fill(&ui);
                }
                Err(e) => ui::set_status(&ui.status, &e, true),
            }
            dialog.close();
        }
    };
    {
        let apps = apps.clone();
        let pick = pick.clone();
        list.connect_row_activated(move |_, row| pick(&apps[row.index() as usize]));
    }
    {
        // Enter in the search takes the first match
        let list = list.clone();
        search.connect_activate(move |_| {
            let mut i = 0;
            while let Some(row) = list.row_at_index(i) {
                if row.is_child_visible() {
                    pick(&apps[i as usize]);
                    return;
                }
                i += 1;
            }
        });
    }
    {
        let dialog = dialog.clone();
        search.connect_stop_search(move |_| dialog.close());
    }
    let scroll = gtk::ScrolledWindow::builder().child(&list).vexpand(true).build();
    b.append(&search);
    b.append(&scroll);
    dialog.set_child(Some(&b));
    dialog.present();
    search.grab_focus();
}
