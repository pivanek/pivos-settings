//! Registry of settings pages. A new page = a new module with a `PAGE` constant
//! plus one line in `all()`; the window builds the sidebar and the search from this list.

mod about;
mod appearance;
mod diagnostics;
mod displays;
mod keyboard;
mod language;
mod network;
mod sound;

pub struct Page {
    /// stable name, used by `pivos-settings --page NAME`
    pub id: &'static str,
    /// shown in the sidebar
    pub title: &'static str,
    /// what the search finds this page by: the settings and values on it, in English
    /// and Czech (matching ignores case and diacritics)
    pub keywords: &'static [&'static str],
    /// builds the page; called once when the window opens
    pub build: fn(&gtk::ApplicationWindow) -> gtk::Widget,
}

pub fn all() -> Vec<Page> {
    vec![about::PAGE, displays::PAGE, appearance::PAGE, keyboard::PAGE, language::PAGE, network::PAGE, sound::PAGE, diagnostics::PAGE]
}
