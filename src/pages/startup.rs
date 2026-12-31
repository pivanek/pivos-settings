//! Startup Apps page: what starts after login (freedesktop autostart, see autostart.rs).
//! A switch applies at once; nothing here changes the running session.

use gtk::{gio, glib};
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

/// The widgets of this page that functions other than `build` change later (on a click,
/// each time the page is shown). Shared by those functions through `Rc`.
struct Ui {
    /// The "Not active" notice: shown while ~/.config/labwc/autostart does not start the
    /// entries; `fill` shows or hides it.
    hook: gtk::Box,
    /// Its "Turn on" button: adds the line to labwc's autostart (`turn_on`).
    turn_on: gtk::Button,
    /// The list of entries in the "After login" group; `fill` empties it and fills it again.
    list: gtk::Box,
    /// "Add app…" under the list: opens the dialog (`add_dialog`); gets the keyboard focus
    /// after Turn on, when the notice with the focused button disappears.
    add: gtk::Button,
    /// The line in the footer that says what the last action did ("Chromium starts after
    /// login") or why it failed; also logged in the activity column (see `ui::Status`).
    status: ui::Status,
}

/// Builds the page: the notice, the list of entries with Add app…, the status footer.
fn build(win: &gtk::ApplicationWindow) -> gtk::Widget {
    let (scroll, page, _) = ui::page("Startup Apps", "Apps that start after you log in.");
    // systems installed before this page: labwc's autostart does not run the entries yet
    let (hook, turn_on) = ui::notice(
        "Not active",
        "These apps do not start yet: ~/.config/labwc/autostart does not run them. \
         Turning it on adds one line there.",
        "Turn on",
        ui::ButtonKind::Suggested,
    );
    let ui = Rc::new(Ui {
        hook,
        turn_on,
        list: gtk::Box::new(gtk::Orientation::Vertical, 8),
        add: gtk::Button::builder().label("Add app…").halign(gtk::Align::Start).build(),
        status: ui::Status::new(),
    });

    page.append(&ui.hook);
    let (g, inner) = ui::group("After login");
    inner.append(&ui.list);
    inner.append(&ui.add);
    page.append(&g);
    page.append(&ui::note(
        "Apps that offer \"start with the computer\" (Steam, Discord, …) add themselves here. \
         The desktop itself (panel, background) starts from ~/.config/labwc/autostart.",
    ));
    connect(&ui, &scroll, win);

    let footer = ui::footer();
    footer.append(ui.status.widget());
    ui::with_footer(&scroll, &footer)
}

/// What the page does: refill when shown, Turn on, Add app….
fn connect(ui: &Rc<Ui>, scroll: &gtk::ScrolledWindow, win: &gtk::ApplicationWindow) {
    // every time the page is shown: apps may have added themselves meanwhile
    let u = ui.clone();
    scroll.connect_map(move |_| fill(&u));
    let u = ui.clone();
    ui.turn_on.connect_clicked(move |_| turn_on(&u));
    let (u, win) = (ui.clone(), win.clone());
    ui.add.connect_clicked(move |_| add_dialog(&u, &win));
}

/// Turn on: adds the line that starts the entries to labwc's autostart.
fn turn_on(ui: &Rc<Ui>) {
    match autostart::hook() {
        Ok(()) => {
            ui.status.info("Startup apps start at the next login");
            fill(ui);
            // the button is gone with its notice: keep the keyboard focus on the page
            ui.add.grab_focus();
        }
        Err(e) => ui.status.error(&e),
    }
}

/// Shows the notice when needed and lists the entries again.
fn fill(ui: &Rc<Ui>) {
    ui.hook.set_visible(!autostart::hooked());
    ui::clear(&ui.list);
    let entries = autostart::list();
    if entries.is_empty() {
        ui.list.append(&ui::dim("Nothing starts after login."));
    }
    for (i, e) in entries.into_iter().enumerate() {
        if i > 0 {
            ui.list.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        }
        ui.list.append(&entry_row(ui, e));
    }
}

/// One entry: icon, name with where it comes from, Remove (only your own), on/off switch.
fn entry_row(ui: &Rc<Ui>, e: Entry) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    row.append(&entry_icon(&e));
    row.append(&entry_text(&e));
    // a package's entry cannot be removed, only turned off
    if e.user && !e.system {
        row.append(&remove_button(ui, &e));
    }
    row.append(&enabled_switch(ui, e));
    row
}

/// The app's icon: a file, an icon name, or a generic one.
fn entry_icon(e: &Entry) -> gtk::Image {
    let icon = gtk::Image::builder().pixel_size(24).valign(gtk::Align::Center).build();
    if e.icon.starts_with('/') {
        icon.set_from_file(Some(&e.icon));
    } else if !e.icon.is_empty() {
        icon.set_icon_name(Some(&e.icon));
    } else {
        icon.set_icon_name(Some("application-x-executable-symbolic"));
    }
    icon
}

/// The name, and under it the description and who added the entry.
fn entry_text(e: &Entry) -> gtk::Box {
    let from = if e.system { "from a package" } else { "added by you or the app" };
    let sub = if e.comment.is_empty() { from.to_string() } else { format!("{} · {from}", e.comment) };
    ui::item_texts(&e.name, &[&sub])
}

/// Removes your own entry from ~/.config/autostart.
fn remove_button(ui: &Rc<Ui>, e: &Entry) -> gtk::Button {
    let remove = ui::icon_button("user-trash-symbolic", "Remove from startup");
    let (ui, e) = (ui.clone(), e.clone());
    remove.connect_clicked(move |_| match autostart::remove(&e) {
        Ok(()) => {
            ui.status.info(&format!("{} removed from startup", e.name));
            fill(&ui);
        }
        Err(err) => ui.status.error(&err),
    });
    remove
}

/// Turns the entry on or off at once (a package's entry is turned off by a copy in your folder).
/// When that fails, the list is read again, so the switch shows what is really set.
fn enabled_switch(ui: &Rc<Ui>, e: Entry) -> gtk::Switch {
    let switch = gtk::Switch::builder().active(e.enabled).valign(gtk::Align::Center).build();
    let ui = ui.clone();
    switch.connect_active_notify(move |s| match autostart::set_enabled(&e, s.is_active()) {
        Ok(()) => {
            let what = if s.is_active() { "starts" } else { "does not start" };
            ui.status.info(&format!("{} {what} after login", e.name));
        }
        Err(err) => {
            ui.status.error(&err);
            // nothing changed on the disk, and the entry may be gone (the app was removed).
            // Later, not from inside the signal of this switch, which the new list replaces.
            let focused = s.is_focus();
            let ui = ui.clone();
            glib::idle_add_local_once(move || {
                fill(&ui);
                // the switch is gone with its row: keep the keyboard focus on the page
                if focused {
                    ui.add.grab_focus();
                }
            });
        }
    });
    switch
}

/// Add app…: picks an installed app (the list is read when the dialog opens).
fn add_dialog(ui: &Rc<Ui>, win: &gtk::ApplicationWindow) {
    let apps = Rc::new(installed_apps());
    let rows = apps.iter().map(app_row).collect();
    let names = apps.clone();
    let ui = ui.clone();
    ui::picker(
        win,
        "Start after login",
        "Search apps",
        rows,
        move |i, query| crate::search::fold(&names[i].display_name()).contains(query.trim()),
        move |i| add_app(&ui, &apps[i]),
    );
}

/// Apps the launcher shows, by name.
fn installed_apps() -> Vec<gio_unix::DesktopAppInfo> {
    let mut apps: Vec<gio_unix::DesktopAppInfo> = gio::AppInfo::all()
        .into_iter()
        .filter(|a| a.should_show())
        .filter_map(|a| a.downcast::<gio_unix::DesktopAppInfo>().ok())
        .collect();
    apps.sort_by_key(|a| a.display_name().to_lowercase());
    apps
}

/// A row of the dialog: the app's icon and name.
fn app_row(a: &gio_unix::DesktopAppInfo) -> gtk::ListBoxRow {
    let r = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let img = gtk::Image::builder().pixel_size(20).build();
    if let Some(icon) = a.icon() {
        img.set_from_gicon(&icon);
    }
    r.append(&img);
    r.append(&gtk::Label::builder().label(a.display_name()).xalign(0.0).build());
    gtk::ListBoxRow::builder().child(&r).build()
}

/// Adds the picked app to ~/.config/autostart.
fn add_app(ui: &Rc<Ui>, a: &gio_unix::DesktopAppInfo) {
    let result = match (a.id(), a.filename()) {
        (Some(id), Some(path)) => autostart::add(&id, &path),
        _ => Err("this app has no .desktop file".into()),
    };
    match result {
        Ok(()) => {
            ui.status.info(&format!("{} starts after login", a.display_name()));
            fill(ui);
        }
        Err(e) => ui.status.error(&e),
    }
}
