//! The status line in a page's footer: what the last action did or why it failed.

use gtk::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

use super::activity::{log, Event};
use super::tasks::{bg, open_terminal};

/// The status line of a page: says what the last action did ("Chromium starts after
/// login") or why it failed (in red), hidden while there is nothing to say. Finished
/// results also go to the activity column. A clone is the same line, so a closure can
/// keep its own clone.
#[derive(Clone)]
pub struct Status {
    label: gtk::Label,
    /// an action of `run` is running: another one waits for it
    busy: Rc<Cell<bool>>,
}

impl Status {
    pub fn new() -> Self {
        let label = gtk::Label::builder().xalign(0.0).wrap(true).hexpand(true).visible(false).build();
        Status { label, busy: Rc::default() }
    }

    /// The line itself, to put it in the footer.
    pub fn widget(&self) -> &gtk::Label {
        &self.label
    }

    /// A result or a note, e.g. "Saved. Log out and back in to use it everywhere." Text
    /// that ends with "…" is work in progress ("Checking…"): shown, not logged.
    pub fn info(&self, text: &str) {
        self.show(text, false);
    }

    /// Why something failed: shown in red and logged as an error.
    pub fn error(&self, text: &str) {
        self.show(text, true);
    }

    /// Nothing to say any more: hides the line (and an old error with it).
    pub fn clear(&self) {
        self.show("", false);
    }

    /// Something worked and needs no words here (Apply): the line is cleared and `text`
    /// goes to the activity column with a green dot.
    pub fn done(&self, text: &str) {
        self.clear();
        log(Event::Ok, text);
    }

    /// `done(text)` when `result` is Ok, otherwise its error.
    pub fn result(&self, result: Result<(), String>, text: &str) {
        match result {
            Ok(()) => self.done(text),
            Err(e) => self.error(&e),
        }
    }

    /// Runs `work` off the GUI thread (a NetworkManager or password store action) while
    /// the line says `doing`; afterwards `result(.., done)`, then `then` (the page reads
    /// its state again). One at a time: a click while one runs is ignored.
    pub fn run(
        &self,
        doing: &str,
        done: &str,
        work: impl FnOnce() -> Result<(), String> + Send + 'static,
        then: impl FnOnce() + 'static,
    ) {
        if self.busy.replace(true) {
            return;
        }
        self.info(doing);
        let (status, done) = (self.clone(), done.to_string());
        bg(work, move |r| {
            status.busy.set(false);
            status.result(r, &done);
            then();
        });
    }

    /// Opens a terminal that runs `script` (steps that need sudo) and says so: "Opened a
    /// terminal to `what`". False when no terminal could be opened (the error is shown).
    pub fn terminal(&self, script: &str, what: &str) -> bool {
        match open_terminal(script) {
            Ok(()) => {
                self.info(&format!("Opened a terminal to {what}"));
                true
            }
            Err(e) => {
                self.error(&e);
                false
            }
        }
    }

    /// After `terminal`, once the page has read the state again: says whether the change
    /// happened (the terminal may be closed already, with what it printed).
    pub fn terminal_done(&self, changed: bool) {
        if changed {
            self.info("Done");
        } else {
            self.error("Nothing changed: the terminal was closed early, or sudo or pacman stopped it");
        }
    }

    fn show(&self, text: &str, error: bool) {
        self.label.set_text(text);
        self.label.set_visible(!text.is_empty());
        // finished results go to the activity column; "…" marks work in progress
        if !text.is_empty() && !text.ends_with('…') {
            log(if error { Event::Error } else { Event::Info }, text);
        }
        if error {
            self.label.add_css_class("error-text");
        } else {
            self.label.remove_css_class("error-text");
        }
    }
}
