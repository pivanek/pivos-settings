//! Registry of settings pages. A new page = a new module with a `PAGE` constant
//! plus one line in `all()`; the window builds the sidebar from this list.

mod about;
mod diagnostics;
mod displays;

pub struct Page {
    /// stable name, used by `pivos-settings --page NAME`
    pub id: &'static str,
    /// shown in the sidebar
    pub title: &'static str,
    /// builds the page; called once when the window opens
    pub build: fn(&gtk::ApplicationWindow) -> gtk::Widget,
}

pub fn all() -> Vec<Page> {
    vec![about::PAGE, displays::PAGE, diagnostics::PAGE]
}
