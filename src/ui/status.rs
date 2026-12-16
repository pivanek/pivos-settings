//! The status line in a page's footer: what the last action did or why it failed.

use gtk::prelude::*;

use super::activity::{log, Event};

/// The status line of a page, written by `set_status` (hidden while it is empty).
pub fn status_label() -> gtk::Label {
    gtk::Label::builder().xalign(0.0).wrap(true).hexpand(true).visible(false).build()
}

/// Status line under a page: plain or error.
pub fn set_status(label: &gtk::Label, text: &str, error: bool) {
    label.set_text(text);
    label.set_visible(!text.is_empty());
    // finished results go to the activity column; "…" marks work in progress
    if !text.is_empty() && !text.ends_with('…') {
        log(if error { Event::Error } else { Event::Info }, text);
    }
    if error {
        label.add_css_class("error-text");
    } else {
        label.remove_css_class("error-text");
    }
}
