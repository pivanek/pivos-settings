//! Windows over the main window: a short form (`Dialog`), a list with a search field to
//! pick an item from (`search_dialog`, `picker`) and the file dialogs (`open_file`,
//! `save_file`).

use gtk::prelude::*;
use std::path::PathBuf;
use std::rc::Rc;

use super::widgets::{styled_button, ButtonKind};
use crate::search;

/// A dialog for a short form: fields, an error line and the buttons at the end. As high
/// as its content, not resizable. A clone is the same dialog, so a closure can keep one.
///
/// Errors: while the dialog stays open (a password too short, a name already used) they
/// go to its own error line (`error`); once it is closed, to the page's status line.
#[derive(Clone)]
pub struct Dialog {
    window: gtk::Window,
    content: gtk::Box,
    error: gtk::Label,
}

impl Dialog {
    /// An empty dialog over `win`; fill it with `append`, finish with `buttons`, then
    /// `present`.
    pub fn new(win: &gtk::ApplicationWindow, title: &str, width: i32) -> Self {
        let window = gtk::Window::builder()
            .title(title)
            .transient_for(win)
            .modal(true)
            .resizable(false)
            .default_width(width)
            .build();
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(10)
            .margin_top(16)
            .margin_bottom(16)
            .margin_start(16)
            .margin_end(16)
            .build();
        window.set_child(Some(&content));
        let error = gtk::Label::builder().xalign(0.0).wrap(true).visible(false).build();
        error.add_css_class("error-text");
        Dialog { window, content, error }
    }

    /// Adds `w` under what is already there.
    pub fn append(&self, w: &impl IsA<gtk::Widget>) {
        self.content.append(w);
    }

    /// The error line and the buttons, after the fields: `cancel` closes the dialog, the
    /// `action` button is returned to connect. It is the default, so Enter in a field
    /// runs it.
    pub fn buttons(&self, cancel: &str, action: &str, kind: ButtonKind) -> gtk::Button {
        let row = gtk::Box::builder().spacing(8).halign(gtk::Align::End).build();
        let cancel = gtk::Button::with_label(cancel);
        let ok = styled_button(action, kind);
        row.append(&cancel);
        row.append(&ok);
        self.content.append(&self.error);
        self.content.append(&row);
        self.window.set_default_widget(Some(&ok));
        let window = self.window.clone();
        cancel.connect_clicked(move |_| window.close());
        ok
    }

    /// Why the form cannot be used yet ("The new passwords differ."); the dialog stays
    /// open.
    pub fn error(&self, text: &str) {
        self.error.set_text(text);
        self.error.set_visible(true);
    }

    pub fn present(&self) {
        self.window.present();
    }

    pub fn close(&self) {
        self.window.close();
    }

    /// The window itself, e.g. to react to closing it.
    pub fn window(&self) -> &gtk::Window {
        &self.window
    }
}

/// A dialog with a search field over a scrolled `list` (apps, keyboard layouts, time
/// zones). It is shown at once, with the focus in the search field; Esc there closes it.
/// Returns the window (to close it after a pick) and the search field (to filter).
pub fn search_dialog(
    win: &gtk::ApplicationWindow,
    title: &str,
    placeholder: &str,
    list: &impl IsA<gtk::Widget>,
) -> (gtk::Window, gtk::SearchEntry) {
    let dialog = gtk::Window::builder()
        .title(title)
        .transient_for(win)
        .modal(true)
        .default_width(420)
        .default_height(520)
        .build();
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(8)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(12)
        .margin_end(12)
        .build();
    let search = gtk::SearchEntry::builder().placeholder_text(placeholder).build();
    {
        let dialog = dialog.clone();
        search.connect_stop_search(move |_| dialog.close());
    }
    content.append(&search);
    content.append(&gtk::ScrolledWindow::builder().child(list).vexpand(true).build());
    dialog.set_child(Some(&content));
    dialog.present();
    search.grab_focus();
    (dialog, search)
}

/// A dialog to pick one item from a list with a search field (installed apps, keyboard
/// layouts). `rows` are the items in order. `matches(index, query)` says whether an item
/// stays in the list; the query is folded like the settings search (`search::fold`:
/// lower case, no diacritics). A click, or Enter for the first item shown, calls
/// `pick(index)` and closes the dialog; Esc closes it.
pub fn picker(
    win: &gtk::ApplicationWindow,
    title: &str,
    placeholder: &str,
    rows: Vec<gtk::ListBoxRow>,
    matches: impl Fn(usize, &str) -> bool + 'static,
    pick: impl Fn(usize) + 'static,
) {
    let list = gtk::ListBox::new();
    for row in &rows {
        list.append(row);
    }
    let (dialog, search) = search_dialog(win, title, placeholder, &list);
    {
        let search = search.clone();
        list.set_filter_func(move |row| matches(row.index() as usize, &search::fold(&search.text())));
    }
    {
        let list = list.clone();
        search.connect_search_changed(move |_| list.invalidate_filter());
    }

    // picking closes the dialog; Rc: both the list and the search field call it
    let pick = Rc::new(move |i: usize| {
        pick(i);
        dialog.close();
    });
    {
        let pick = pick.clone();
        list.connect_row_activated(move |_, row| pick(row.index() as usize));
    }
    // Enter in the search takes the first item still shown
    search.connect_activate(move |_| {
        if let Some(i) = rows.iter().position(|r| r.is_child_visible()) {
            pick(i);
        }
    });
}

/// Which files a file dialog lists: a name for its filter and the patterns.
pub struct FileKind {
    /// e.g. "PivOS palette (*.json)"
    pub name: &'static str,
    /// e.g. ["*.json"]
    pub patterns: &'static [&'static str],
}

impl FileKind {
    fn filters(&self) -> gtk::gio::ListStore {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some(self.name));
        for p in self.patterns {
            filter.add_pattern(p);
        }
        let filters = gtk::gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        filters
    }
}

/// Asks for a file of `kind` to open; `opened` gets its path. Cancel does nothing.
pub fn open_file(win: &gtk::ApplicationWindow, title: &str, kind: &FileKind, opened: impl FnOnce(PathBuf) + 'static) {
    let dialog = gtk::FileDialog::builder().title(title).filters(&kind.filters()).build();
    dialog.open(Some(win), gtk::gio::Cancellable::NONE, move |r| {
        if let Some(path) = r.ok().and_then(|f| f.path()) {
            opened(path);
        }
    });
}

/// Asks where to save a file of `kind`, offering `file_name`; `chosen` gets the path.
/// Cancel does nothing.
pub fn save_file(
    win: &gtk::ApplicationWindow,
    title: &str,
    file_name: &str,
    kind: &FileKind,
    chosen: impl FnOnce(PathBuf) + 'static,
) {
    let dialog = gtk::FileDialog::builder().title(title).initial_name(file_name).filters(&kind.filters()).build();
    dialog.save(Some(win), gtk::gio::Cancellable::NONE, move |r| {
        if let Some(path) = r.ok().and_then(|f| f.path()) {
            chosen(path);
        }
    });
}
