//! Passwords page: the system password store (oo7, see secrets.rs). Listed only when
//! oo7 is installed (PivOS Apps → Optional components installs it).
//! Stored passwords are never shown in the list: a click shows one for 30 s, a copied
//! one is cleared from the clipboard after 30 s.

use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::Page;
use crate::secrets::{self, Item, Provider, State};
use crate::ui;

pub const PAGE: Page = Page {
    id: "passwords",
    title: "Passwords",
    section: super::Section::System,
    icon: "dialog-password-symbolic",
    keywords: &[
        "Passwords", "Keyring", "Secrets", "Secret Service", "Tokens", "Credentials", "Lock",
        "Unlock", "oo7", "Wallet", "libsecret",
        "Hesla", "Klíčenka", "Úložiště hesel", "Přihlašovací údaje", "Zamknout", "Odemknout",
        "Peněženka",
    ],
    available: secrets::installed,
    build,
};

/// How long a shown password stays visible and a copied one stays in the clipboard.
const REVEAL_SECS: u32 = 30;

struct Ui {
    win: gtk::ApplicationWindow,
    shown: RefCell<Option<State>>,
    busy: Cell<bool>,
    notices: gtk::Box,
    state: gtk::Label,
    lock: gtk::Button,
    change: gtk::Button,
    filter: gtk::SearchEntry,
    list: gtk::Box,
    count: gtk::Label,
    protection: gtk::Box,
    status: gtk::Label,
    /// the label showing a password now, hidden again on a timer or when the page goes
    revealed: RefCell<Option<(gtk::Label, gtk::Button, glib::SourceId)>>,
    /// bumped on every copy: only the newest copy's timer clears the clipboard
    copies: Cell<u64>,
}

fn dim(text: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(text).xalign(0.0).wrap(true).build();
    l.add_css_class("dim-label");
    l
}

fn build(win: &gtk::ApplicationWindow) -> gtk::Widget {
    let (scroll, page) = ui::page(
        "Passwords",
        "Passwords and tokens that apps such as browsers, VS Code and git keep in the system \
         password store. They are encrypted with your login password and unlocked when you log in.",
    );
    let ui = Rc::new(Ui {
        win: win.clone(),
        shown: RefCell::new(None),
        busy: Cell::new(false),
        notices: gtk::Box::new(gtk::Orientation::Vertical, 12),
        state: gtk::Label::builder().xalign(0.0).build(),
        lock: gtk::Button::with_label("Lock now"),
        change: gtk::Button::with_label("Change…"),
        filter: gtk::SearchEntry::builder().placeholder_text("Filter by name or app").build(),
        list: gtk::Box::new(gtk::Orientation::Vertical, 8),
        count: dim(""),
        protection: gtk::Box::new(gtk::Orientation::Vertical, 6),
        status: gtk::Label::builder().xalign(0.0).wrap(true).hexpand(true).build(),
        revealed: RefCell::new(None),
        copies: Cell::new(0),
    });
    page.append(&ui.notices);

    let (g, inner) = ui::group("Keyring");
    let state_row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    state_row.append(&gtk::Label::builder().label("State").xalign(0.0).hexpand(true).build());
    state_row.append(&ui.state);
    state_row.append(&ui.lock);
    inner.append(&state_row);
    inner.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    inner.append(&ui::row("Keyring password", &ui.change));
    let note = dim(
        "The same as your login password, so the login can unlock it. Changing the login \
         password (passwd) changes this one too; change it here only when they no longer match.",
    );
    note.add_css_class("caption");
    inner.append(&note);
    page.append(&g);

    let (g, inner) = ui::group("Stored passwords");
    inner.append(&ui.filter);
    inner.append(&ui.count);
    inner.append(&ui.list);
    page.append(&g);

    let (g, inner) = ui::group("Protection");
    inner.append(&ui.protection);
    page.append(&g);

    let footer = ui::footer();
    let refresh_btn = gtk::Button::with_mnemonic("_Refresh");
    footer.append(&refresh_btn);
    footer.append(&ui.status);

    {
        let ui = ui.clone();
        scroll.connect_map(move |_| refresh(&ui));
    }
    {
        // a shown password does not stay on a page nobody looks at
        let ui = ui.clone();
        scroll.connect_unmap(move |_| hide_revealed(&ui));
    }
    {
        let ui = ui.clone();
        refresh_btn.connect_clicked(move |_| refresh(&ui));
    }
    {
        let ui = ui.clone();
        win.connect_is_active_notify(move |w| {
            if w.is_active() && w.is_visible() && ui.list.is_mapped() {
                refresh(&ui);
            }
        });
    }
    {
        let ui2 = ui.clone();
        ui.filter.connect_search_changed(move |_| {
            if let Some(s) = ui2.shown.borrow().clone() {
                fill_list(&ui2, &s);
            }
        });
    }
    {
        let ui2 = ui.clone();
        ui.lock.connect_clicked(move |_| {
            let Some(s) = ui2.shown.borrow().clone() else { return };
            let Some(c) = s.collection.clone() else { return };
            if s.locked {
                unlock_dialog(&ui2, c);
            } else {
                hide_revealed(&ui2);
                action(&ui2, "Locking…", "Locked", move || secrets::lock(&c));
            }
        });
    }
    {
        let ui2 = ui.clone();
        ui.change.connect_clicked(move |_| {
            if let Some(c) = ui2.shown.borrow().as_ref().and_then(|s| s.collection.clone()) {
                change_dialog(&ui2, c);
            }
        });
    }
    ui::with_footer(&scroll, &footer)
}

fn refresh(ui: &Rc<Ui>) {
    let ui = ui.clone();
    ui::bg(secrets::query, move |r| match r {
        Ok(s) => show(&ui, s),
        Err(e) => ui::set_status(&ui.status, &e, true),
    });
}

/// Runs a password-store action off the GUI thread, then reads the state again.
fn action(ui: &Rc<Ui>, doing: &str, done: &'static str, f: impl FnOnce() -> Result<(), String> + Send + 'static) {
    if ui.busy.replace(true) {
        return;
    }
    ui::set_status(&ui.status, doing, false);
    let u = ui.clone();
    ui::bg(f, move |r| {
        u.busy.set(false);
        match r {
            Ok(()) => {
                ui::set_status(&u.status, "", false);
                ui::log(ui::Event::Ok, done);
            }
            Err(e) => ui::set_status(&u.status, &e, true),
        }
        refresh(&u);
    });
}

fn clear(b: &gtk::Box) {
    while let Some(c) = b.first_child() {
        b.remove(&c);
    }
}

fn notice(ui: &Ui, title: &str, text: &str) {
    let (g, inner) = ui::group(title);
    inner.append(&dim(text));
    ui.notices.append(&g);
}

fn show(ui: &Rc<Ui>, s: State) {
    if ui.shown.borrow().as_ref() == Some(&s) {
        return;
    }
    clear(&ui.notices);
    match &s.provider {
        Provider::None => notice(
            ui,
            "Not running yet",
            "The password service starts when you log in. Log out and back in to finish the \
             setup: the login creates the keyring and unlocks it with your password.",
        ),
        Provider::Other(p) => notice(
            ui,
            "Another password service",
            &format!(
                "{p} answers apps instead of oo7, so this page cannot manage the passwords. \
                 Remove it on the Packages page, then log out and back in."
            ),
        ),
        Provider::Oo7 if s.collection.is_none() => notice(
            ui,
            "No keyring yet",
            "Log out and back in: the login creates the keyring with your password.",
        ),
        Provider::Oo7 => {}
    }
    if !s.conflicts.is_empty() && s.provider == Provider::Oo7 {
        notice(
            ui,
            "Two password services installed",
            &format!(
                "{} is installed next to oo7 and may take over after a restart. Remove it on \
                 the Packages page; passwords stored in it are not moved to oo7.",
                s.conflicts.join(" and ")
            ),
        );
    }

    let ready = s.provider == Provider::Oo7 && s.collection.is_some();
    ui.state.set_text(match (ready, s.locked) {
        (false, _) => "Not available",
        (true, true) => "Locked",
        (true, false) => "Unlocked",
    });
    ui.state.remove_css_class("error-text");
    ui.lock.set_visible(ready);
    ui.lock.set_label(if s.locked { "Unlock…" } else { "Lock now" });
    ui.change.set_sensitive(ready && !s.locked);
    ui.filter.set_sensitive(ready && !s.locked);

    clear(&ui.protection);
    let line = |ok: bool, text: &str| {
        let b = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        // the status dot of the activity column (an icon here rendered as a blank tile)
        let dot = gtk::Box::builder().valign(gtk::Align::Center).build();
        dot.add_css_class("dot");
        dot.add_css_class(if ok { "ok" } else { "warn" });
        b.append(&dot);
        let l = gtk::Label::builder().label(text).xalign(0.0).wrap(true).hexpand(true).build();
        if !ok {
            l.add_css_class("error-text");
        }
        b.append(&l);
        ui.protection.append(&b);
    };
    line(true, "Encrypted on disk with the keyring password");
    line(
        s.private_files,
        if s.private_files {
            "Keyring files are readable only by you"
        } else {
            "Other users can read the keyring files in ~/.local/share/keyrings"
        },
    );
    line(true, "A shown password hides again after 30 seconds or when you leave this page");
    line(true, "A copied password is removed from the clipboard after 30 seconds");

    fill_list(ui, &s);
    *ui.shown.borrow_mut() = Some(s);
}

fn fill_list(ui: &Rc<Ui>, s: &State) {
    hide_revealed(ui);
    clear(&ui.list);
    if s.provider != Provider::Oo7 || s.collection.is_none() {
        ui.count.set_text("");
        return;
    }
    if s.locked {
        ui.count.set_text("The keyring is locked. Unlock it to see what is stored.");
        return;
    }
    let query = ui.filter.text().to_lowercase();
    let items: Vec<&Item> = s.items.iter().filter(|i| query.trim().is_empty() || i.haystack().contains(query.trim())).collect();
    let n = s.items.len();
    ui.count.set_text(&match (n, items.len()) {
        (0, _) => "Nothing stored yet. Apps add their passwords here by themselves.".to_string(),
        (n, m) if m == n => format!("{n} stored"),
        (n, m) => format!("{m} of {n} shown"),
    });
    for (i, item) in items.into_iter().enumerate() {
        if i > 0 {
            ui.list.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        }
        ui.list.append(&item_row(ui, item));
    }
}

fn item_row(ui: &Rc<Ui>, item: &Item) -> gtk::Box {
    let outer = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let texts = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).hexpand(true).build();
    let title = if item.label.is_empty() { "(no name)" } else { item.label.as_str() };
    texts.append(&gtk::Label::builder().label(title).xalign(0.0).wrap(true).build());
    let mut meta = item.app();
    if item.modified > 0 {
        if let Some(d) = glib::DateTime::from_unix_local(item.modified as i64).ok().and_then(|d| d.format("%Y-%m-%d").ok()) {
            meta = if meta.is_empty() { format!("changed {d}") } else { format!("{meta} · changed {d}") };
        }
    }
    let m = dim(&meta);
    m.add_css_class("caption");
    texts.append(&m);
    // the attributes the app stored it with (user name, server, ...): what tells items apart
    let attrs: Vec<String> = item
        .attributes
        .iter()
        .filter(|(k, _)| !k.starts_with("xdg:"))
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    if !attrs.is_empty() {
        let a = dim(&attrs.join("  "));
        a.add_css_class("caption");
        a.add_css_class("mono");
        a.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        texts.append(&a);
    }
    b.append(&texts);

    let secret = gtk::Label::builder().xalign(0.0).selectable(true).wrap(true).visible(false).build();
    secret.set_wrap_mode(gtk::pango::WrapMode::Char);
    secret.add_css_class("mono");

    let buttons = gtk::Box::builder().spacing(8).valign(gtk::Align::Center).build();
    let show_btn = gtk::Button::with_label("Show");
    let copy = gtk::Button::with_label("Copy");
    let delete = gtk::Button::with_label("Delete…");
    buttons.append(&show_btn);
    buttons.append(&copy);
    buttons.append(&delete);
    b.append(&buttons);
    outer.append(&b);
    outer.append(&secret);

    {
        let (ui, path, secret) = (ui.clone(), item.path.clone(), secret.clone());
        show_btn.connect_clicked(move |btn| {
            if secret.is_visible() {
                hide_revealed(&ui);
                return;
            }
            let (ui, secret, btn) = (ui.clone(), secret.clone(), btn.clone());
            let path = path.clone();
            ui::bg(move || secrets::secret(&path), move |r| match r {
                Ok(text) => reveal(&ui, &secret, &btn, text),
                Err(e) => ui::set_status(&ui.status, &e, true),
            });
        });
    }
    {
        let (ui, path) = (ui.clone(), item.path.clone());
        copy.connect_clicked(move |_| {
            let ui = ui.clone();
            let path = path.clone();
            ui::bg(move || secrets::secret(&path), move |r| match r {
                Ok(text) => copy_secret(&ui, text),
                Err(e) => ui::set_status(&ui.status, &e, true),
            });
        });
    }
    {
        let (ui, item) = (ui.clone(), item.clone());
        delete.connect_clicked(move |_| confirm_delete(&ui, &item));
    }
    outer
}

fn reveal(ui: &Rc<Ui>, label: &gtk::Label, btn: &gtk::Button, text: String) {
    hide_revealed(ui);
    label.set_text(&text);
    secrets::wipe(text);
    label.set_visible(true);
    btn.set_label("Hide");
    let id = {
        let ui = ui.clone();
        glib::timeout_add_seconds_local_once(REVEAL_SECS, move || {
            // the timer is over: forget its id so hide_revealed does not remove it again
            if let Some((l, b, _)) = ui.revealed.borrow_mut().take() {
                l.set_text("");
                l.set_visible(false);
                b.set_label("Show");
            }
        })
    };
    *ui.revealed.borrow_mut() = Some((label.clone(), btn.clone(), id));
}

fn hide_revealed(ui: &Ui) {
    if let Some((l, b, id)) = ui.revealed.borrow_mut().take() {
        id.remove();
        l.set_text("");
        l.set_visible(false);
        b.set_label("Show");
    }
}

fn copy_secret(ui: &Rc<Ui>, text: String) {
    let clipboard = ui.win.clipboard();
    clipboard.set_text(&text);
    let n = ui.copies.get() + 1;
    ui.copies.set(n);
    ui::set_status(&ui.status, &format!("Copied. The clipboard is cleared in {REVEAL_SECS} seconds."), false);
    let ui = ui.clone();
    glib::timeout_add_seconds_local_once(REVEAL_SECS, move || {
        // only if nothing else was copied since: compare what the clipboard holds now
        if ui.copies.get() != n {
            secrets::wipe(text);
            return;
        }
        glib::spawn_future_local(async move {
            if let Ok(Some(now)) = clipboard.read_text_future().await {
                if now.as_str() == text {
                    clipboard.set_text("");
                    ui::set_status(&ui.status, "Clipboard cleared", false);
                }
            }
            secrets::wipe(text);
        });
    });
}

fn dialog(ui: &Ui, title: &str) -> (gtk::Window, gtk::Box) {
    let d = gtk::Window::builder()
        .title(title)
        .transient_for(&ui.win)
        .modal(true)
        .resizable(false)
        .default_width(400)
        .build();
    let b = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(10)
        .margin_top(16)
        .margin_bottom(16)
        .margin_start(16)
        .margin_end(16)
        .build();
    d.set_child(Some(&b));
    (d, b)
}

fn password_entry(placeholder: &str) -> gtk::PasswordEntry {
    gtk::PasswordEntry::builder().show_peek_icon(true).placeholder_text(placeholder).activates_default(true).build()
}

/// Cancel and the action button at the bottom of a dialog; the action is the default.
fn dialog_buttons(d: &gtk::Window, b: &gtk::Box, label: &str, destructive: bool) -> gtk::Button {
    let buttons = gtk::Box::builder().spacing(8).halign(gtk::Align::End).build();
    let cancel = gtk::Button::with_label("Cancel");
    let ok = gtk::Button::with_label(label);
    ok.add_css_class(if destructive { "destructive-action" } else { "suggested-action" });
    buttons.append(&cancel);
    buttons.append(&ok);
    b.append(&buttons);
    d.set_default_widget(Some(&ok));
    let d2 = d.clone();
    cancel.connect_clicked(move |_| d2.close());
    ok
}

fn unlock_dialog(ui: &Rc<Ui>, collection: String) {
    let (d, b) = dialog(ui, "Unlock passwords");
    b.append(&dim("Type the keyring password: your login password, unless it was changed here."));
    let pw = password_entry("Password");
    b.append(&pw);
    let ok = dialog_buttons(&d, &b, "Unlock", false);
    {
        let (ui, d, pw) = (ui.clone(), d.clone(), pw.clone());
        ok.connect_clicked(move |_| {
            let p = pw.text().to_string();
            pw.set_text("");
            if p.is_empty() {
                return;
            }
            d.close();
            let c = collection.clone();
            action(&ui, "Unlocking…", "Unlocked", move || secrets::unlock(&c, p));
        });
    }
    d.present();
    pw.grab_focus();
}

fn change_dialog(ui: &Rc<Ui>, collection: String) {
    let (d, b) = dialog(ui, "Change the keyring password");
    b.append(&dim(
        "If it differs from your login password, the login can no longer unlock the \
         passwords and you unlock them here after every login.",
    ));
    let old = password_entry("Current keyring password");
    let new = password_entry("New password");
    let again = password_entry("New password again");
    b.append(&old);
    b.append(&new);
    b.append(&again);
    let error = gtk::Label::builder().xalign(0.0).wrap(true).visible(false).build();
    error.add_css_class("error-text");
    b.append(&error);
    let ok = dialog_buttons(&d, &b, "Change", false);
    {
        let (ui, d, old) = (ui.clone(), d.clone(), old.clone());
        ok.connect_clicked(move |_| {
            let (o, n, a) = (old.text().to_string(), new.text().to_string(), again.text().to_string());
            let problem = if o.is_empty() || n.is_empty() {
                Some("Fill in both passwords.")
            } else if n != a {
                Some("The new passwords differ.")
            } else {
                None
            };
            secrets::wipe(a);
            if let Some(p) = problem {
                error.set_text(p);
                error.set_visible(true);
                secrets::wipe(o);
                secrets::wipe(n);
                return;
            }
            for e in [&old, &new, &again] {
                e.set_text("");
            }
            d.close();
            let c = collection.clone();
            action(&ui, "Changing the password…", "Keyring password changed", move || secrets::change_password(&c, o, n));
        });
    }
    d.present();
    old.grab_focus();
}

fn confirm_delete(ui: &Rc<Ui>, item: &Item) {
    let (d, b) = dialog(ui, "Delete password");
    let app = item.app();
    let what = if app.is_empty() { item.label.clone() } else { format!("{} ({app})", item.label) };
    b.append(&gtk::Label::builder().label(format!("Delete {what}?")).xalign(0.0).wrap(true).build());
    b.append(&dim("The app that stored it asks for the password again next time. This cannot be undone."));
    let ok = dialog_buttons(&d, &b, "Delete", true);
    {
        let (ui, d, path) = (ui.clone(), d.clone(), item.path.clone());
        ok.connect_clicked(move |_| {
            d.close();
            let p = path.clone();
            action(&ui, "Deleting…", "Password deleted", move || secrets::delete(&p));
        });
    }
    d.present();
}
