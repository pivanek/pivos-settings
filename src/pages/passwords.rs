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

/// The widgets and the state that functions other than `build` use, shared through `Rc`.
struct Ui {
    /// For the dialogs over it.
    win: gtk::ApplicationWindow,
    /// What the password service said last; the filter lists from it without asking again.
    shown: RefCell<Option<State>>,
    /// Problems with their fix (not installed, not running, …), above the groups.
    notices: gtk::Box,
    /// "Locked" or "Unlocked".
    state: gtk::Label,
    /// Lock now, or Unlock… while locked (`lock_or_unlock`).
    lock: gtk::Button,
    /// Opens the dialog that changes the keyring password.
    change: gtk::Button,
    filter: gtk::SearchEntry,
    /// The stored passwords that match the filter (`fill_list`).
    list: gtk::Box,
    /// How many are shown of how many.
    count: gtk::Label,
    /// A line with a dot for each protection (`show`).
    protection: gtk::Box,
    /// Reads everything again.
    refresh: gtk::Button,
    status: ui::Status,
    /// the label showing a password now, hidden again on a timer or when the page goes
    revealed: RefCell<Option<(gtk::Label, gtk::Button, glib::SourceId)>>,
    /// bumped on every copy: only the newest copy's timer clears the clipboard
    copies: Cell<u64>,
}

/// Builds the page: notices, the keyring, the stored passwords, protection, the footer.
fn build(win: &gtk::ApplicationWindow) -> gtk::Widget {
    let (scroll, page, _) = ui::page(
        "Passwords",
        "Passwords and tokens that apps such as browsers, VS Code and git keep in the system \
         password store. They are encrypted with your login password and unlocked when you log in.",
    );
    let ui = Rc::new(Ui {
        win: win.clone(),
        shown: RefCell::new(None),
        notices: gtk::Box::new(gtk::Orientation::Vertical, 12),
        state: gtk::Label::builder().xalign(0.0).build(),
        lock: gtk::Button::with_label("Lock now"),
        change: gtk::Button::with_label("Change…"),
        filter: gtk::SearchEntry::builder().placeholder_text("Filter by name or app").build(),
        list: gtk::Box::new(gtk::Orientation::Vertical, 8),
        count: ui::dim(""),
        protection: gtk::Box::new(gtk::Orientation::Vertical, 6),
        refresh: gtk::Button::with_mnemonic("_Refresh"),
        status: ui::Status::new(),
        revealed: RefCell::new(None),
        copies: Cell::new(0),
    });
    page.append(&ui.notices);

    let (g, inner) = ui::group("Keyring");
    let state = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    state.append(&ui.state);
    state.append(&ui.lock);
    inner.append(&ui::row("State", &state));
    inner.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    inner.append(&ui::row("Keyring password", &ui.change));
    inner.append(&ui::note(
        "The same as your login password, so the login can unlock it. Changing the login \
         password (passwd) changes this one too; change it here only when they no longer match.",
    ));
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
    footer.append(&ui.refresh);
    footer.append(ui.status.widget());

    connect(&ui, &scroll, win);
    ui::with_footer(&scroll, &footer)
}

/// What the page does: reads the state when shown, Refresh and after a terminal, hides a
/// shown password when the page goes; the filter, Lock and Change.
fn connect(ui: &Rc<Ui>, scroll: &gtk::ScrolledWindow, win: &gtk::ApplicationWindow) {
    let u = ui.clone();
    scroll.connect_map(move |_| refresh(&u));
    // a shown password does not stay on a page nobody looks at
    let u = ui.clone();
    scroll.connect_unmap(move |_| hide_revealed(&u));
    let u = ui.clone();
    ui.refresh.connect_clicked(move |_| refresh(&u));
    let u = ui.clone();
    ui::on_return(win, move || {
        if u.list.is_mapped() {
            refresh(&u);
        }
    });
    let u = ui.clone();
    ui.filter.connect_search_changed(move |_| {
        if let Some(s) = u.shown.borrow().clone() {
            fill_list(&u, &s);
        }
    });
    let u = ui.clone();
    ui.lock.connect_clicked(move |_| lock_or_unlock(&u));
    let u = ui.clone();
    ui.change.connect_clicked(move |_| {
        if let Some(c) = u.shown.borrow().as_ref().and_then(|s| s.collection.clone()) {
            change_dialog(&u, c);
        }
    });
}

/// Lock now (hides a shown password first), or the unlock dialog while locked.
fn lock_or_unlock(ui: &Rc<Ui>) {
    let Some(s) = ui.shown.borrow().clone() else { return };
    let Some(c) = s.collection.clone() else { return };
    if s.locked {
        unlock_dialog(ui, c);
    } else {
        hide_revealed(ui);
        action(ui, "Locking…", "Locked", move || secrets::lock(&c));
    }
}

/// Reads the state from the password service (off the GUI thread) and shows it.
fn refresh(ui: &Rc<Ui>) {
    let ui = ui.clone();
    ui::bg(secrets::query, move |r| match r {
        Ok(s) => show(&ui, s),
        Err(e) => ui.status.error(&e),
    });
}

/// Runs a password-store action off the GUI thread, then reads the state again.
fn action(ui: &Rc<Ui>, doing: &str, done: &str, f: impl FnOnce() -> Result<(), String> + Send + 'static) {
    let u = ui.clone();
    ui.status.run(doing, done, f, move || refresh(&u));
}

/// A group with a problem above the others (not installed, not running, …).
fn notice(ui: &Ui, title: &str, text: &str) {
    let (g, inner) = ui::group(title);
    inner.append(&ui::dim(text));
    ui.notices.append(&g);
}

/// Shows `s`: the notices, the keyring, the list and the protection (nothing when unchanged).
fn show(ui: &Rc<Ui>, s: State) {
    if ui.shown.borrow().as_ref() == Some(&s) {
        return;
    }
    ui::clear(&ui.notices);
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

    ui::clear(&ui.protection);
    let line = |ok: bool, text: &str| {
        let b = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        b.append(&ui::dot(if ok { ui::Event::Ok } else { ui::Event::Warn }));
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

/// Lists the stored passwords that match the filter.
fn fill_list(ui: &Rc<Ui>, s: &State) {
    hide_revealed(ui);
    ui::clear(&ui.list);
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

/// A stored password: name, app and attributes, with Show, Copy and Delete.
fn item_row(ui: &Rc<Ui>, item: &Item) -> gtk::Box {
    let outer = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let title = if item.label.is_empty() { "(no name)" } else { item.label.as_str() };
    let mut meta = item.app();
    if item.modified > 0 {
        if let Some(d) = glib::DateTime::from_unix_local(item.modified as i64).ok().and_then(|d| d.format("%Y-%m-%d").ok()) {
            meta = if meta.is_empty() { format!("changed {d}") } else { format!("{meta} · changed {d}") };
        }
    }
    let texts = ui::item_texts(title, &[&meta]);
    // the attributes the app stored it with (user name, server, ...): what tells items apart
    let attrs: Vec<String> = item
        .attributes
        .iter()
        .filter(|(k, _)| !k.starts_with("xdg:"))
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    if !attrs.is_empty() {
        let a = ui::note(&attrs.join("  "));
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
                Err(e) => ui.status.error(&e),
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
                Err(e) => ui.status.error(&e),
            });
        });
    }
    {
        let (ui, item) = (ui.clone(), item.clone());
        delete.connect_clicked(move |_| confirm_delete(&ui, &item));
    }
    outer
}

/// Shows a password in `label` for `REVEAL_SECS` (one at a time).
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
                conceal(&l, &b);
            }
        })
    };
    *ui.revealed.borrow_mut() = Some((label.clone(), btn.clone(), id));
}

/// Hides the shown password, if there is one.
fn hide_revealed(ui: &Ui) {
    if let Some((l, b, id)) = ui.revealed.borrow_mut().take() {
        id.remove();
        conceal(&l, &b);
    }
}

/// The password text gone from `label`, the button says Show again.
fn conceal(label: &gtk::Label, btn: &gtk::Button) {
    label.set_text("");
    label.set_visible(false);
    btn.set_label("Show");
}

/// Copies a password; after `REVEAL_SECS` the clipboard is cleared if it still holds it.
fn copy_secret(ui: &Rc<Ui>, text: String) {
    let clipboard = ui.win.clipboard();
    clipboard.set_text(&text);
    let n = ui.copies.get() + 1;
    ui.copies.set(n);
    ui.status.info(&format!("Copied. The clipboard is cleared in {REVEAL_SECS} seconds."));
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
                    ui.status.info("Clipboard cleared");
                }
            }
            secrets::wipe(text);
        });
    });
}

/// A password field with the eye icon; Enter runs the dialog's action.
fn password_entry(placeholder: &str) -> gtk::PasswordEntry {
    gtk::PasswordEntry::builder().show_peek_icon(true).placeholder_text(placeholder).activates_default(true).build()
}

/// Asks for the keyring password and unlocks it.
fn unlock_dialog(ui: &Rc<Ui>, collection: String) {
    let d = ui::Dialog::new(&ui.win, "Unlock passwords", 400);
    d.append(&ui::dim("Type the keyring password: your login password, unless it was changed here."));
    let pw = password_entry("Password");
    d.append(&pw);
    let ok = d.buttons("Cancel", "Unlock", ui::ButtonKind::Suggested);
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

/// Asks for the current and the new keyring password and changes it.
fn change_dialog(ui: &Rc<Ui>, collection: String) {
    let d = ui::Dialog::new(&ui.win, "Change the keyring password", 400);
    d.append(&ui::dim(
        "If it differs from your login password, the login can no longer unlock the \
         passwords and you unlock them here after every login.",
    ));
    let old = password_entry("Current keyring password");
    let new = password_entry("New password");
    let again = password_entry("New password again");
    d.append(&old);
    d.append(&new);
    d.append(&again);
    let ok = d.buttons("Cancel", "Change", ui::ButtonKind::Suggested);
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
                d.error(p);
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

/// Asks before deleting a stored password.
fn confirm_delete(ui: &Rc<Ui>, item: &Item) {
    let d = ui::Dialog::new(&ui.win, "Delete password", 400);
    let app = item.app();
    let what = if app.is_empty() { item.label.clone() } else { format!("{} ({app})", item.label) };
    d.append(&gtk::Label::builder().label(format!("Delete {what}?")).xalign(0.0).wrap(true).build());
    d.append(&ui::dim("The app that stored it asks for the password again next time. This cannot be undone."));
    let ok = d.buttons("Cancel", "Delete", ui::ButtonKind::Destructive);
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
