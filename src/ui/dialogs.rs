//! Windows over the main window: a plain dialog and a list with a search field to pick
//! an item from.

use gtk::prelude::*;

use crate::search;

/// A dialog window over `win`; returns it and its content box (with the usual margins).
/// The caller fills the box, then calls `present()`.
pub fn dialog(win: &gtk::ApplicationWindow, title: &str, width: i32, height: i32) -> (gtk::Window, gtk::Box) {
    let dialog = gtk::Window::builder()
        .title(title)
        .transient_for(win)
        .modal(true)
        .default_width(width)
        .default_height(height)
        .build();
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(8)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(12)
        .margin_end(12)
        .build();
    dialog.set_child(Some(&content));
    (dialog, content)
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
    let (dialog, content) = dialog(win, title, 420, 520);
    let search = gtk::SearchEntry::builder().placeholder_text(placeholder).build();
    let list = gtk::ListBox::new();
    for row in &rows {
        list.append(row);
    }
    {
        let search = search.clone();
        list.set_filter_func(move |row| matches(row.index() as usize, &search::fold(&search.text())));
    }
    {
        let list = list.clone();
        search.connect_search_changed(move |_| list.invalidate_filter());
    }

    // picking closes the dialog; Rc: both the list and the search field call it
    let pick = {
        let dialog = dialog.clone();
        std::rc::Rc::new(move |i: usize| {
            pick(i);
            dialog.close();
        })
    };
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
    {
        let dialog = dialog.clone();
        search.connect_stop_search(move |_| dialog.close());
    }

    let scroll = gtk::ScrolledWindow::builder().child(&list).vexpand(true).build();
    content.append(&search);
    content.append(&scroll);
    dialog.present();
    search.grab_focus();
}
