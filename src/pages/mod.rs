//! Registry of settings pages. A new page = a new module with a `PAGE` constant
//! plus one line in `all()`; the window builds the sidebar and the search from this list.

mod about;
mod apps;
mod appearance;
mod datetime;
mod diagnostics;
mod displays;
mod keyboard;
mod language;
mod mouse;
mod network;
mod packages;
mod passwords;
mod pivosapps;
mod sound;
mod startup;
mod storage;

pub struct Page {
    /// stable name, used by `pivos-settings --page NAME`
    pub id: &'static str,
    /// shown in the sidebar
    pub title: &'static str,
    /// the sidebar group it is listed in
    pub section: Section,
    /// symbolic icon name (Adwaita, which comes with gtk4). Only simple vector ones: some
    /// legacy icons embed large images (preferences-desktop-appearance: 29 MB of RAM)
    pub icon: &'static str,
    /// what the search finds this page by: the settings and values on it, in English
    /// and Czech (matching ignores case and diacritics)
    pub keywords: &'static [&'static str],
    /// whether the page is listed: a page for an optional package only when it is
    /// installed (checked again when the window gets the focus back)
    pub available: fn() -> bool,
    /// builds the page; called once, when the page is shown for the first time
    pub build: fn(&gtk::ApplicationWindow) -> gtk::Widget,
}

/// Sidebar groups, in the order they are listed. About is not in a group: it is the
/// computer card at the top of the sidebar.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    Network,
    Desktop,
    Input,
    System,
}

impl Section {
    pub fn title(self) -> &'static str {
        match self {
            Section::Network => "Network",
            Section::Desktop => "Desktop",
            Section::Input => "Input & Region",
            Section::System => "System",
        }
    }
}

/// `available` of the pages that are always listed.
pub fn always() -> bool {
    true
}

/// The id of the page shown as the computer card above the groups.
pub const CARD: &str = "about";

/// All pages in sidebar order: the card first, then by section.
pub fn all() -> Vec<Page> {
    vec![
        about::PAGE,
        network::PAGE,
        displays::PAGE,
        appearance::PAGE,
        sound::PAGE,
        keyboard::PAGE,
        mouse::PAGE,
        language::PAGE,
        datetime::PAGE,
        apps::PAGE,
        startup::PAGE,
        pivosapps::PAGE,
        packages::PAGE,
        storage::PAGE,
        passwords::PAGE,
        diagnostics::PAGE,
    ]
}

/// `pivos-settings pages`: one page per line, its id and whether it is listed
/// ("hidden": the optional component it is for is not installed). Used by
/// tools/test-headless.sh, so the page list is not kept in two places.
pub fn as_text() -> String {
    all()
        .iter()
        .map(|p| format!("{}\t{}\n", p.id, if (p.available)() { "listed" } else { "hidden" }))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_are_grouped_in_order() {
        let pages = all();
        assert_eq!(pages[0].id, CARD);
        let order = [Section::Network, Section::Desktop, Section::Input, Section::System];
        let idx: Vec<usize> = pages[1..].iter().map(|p| order.iter().position(|s| *s == p.section).unwrap()).collect();
        assert!(idx.windows(2).all(|w| w[0] <= w[1]), "pages of a section must be next to each other");
    }

    #[test]
    fn page_list_for_the_command_line() {
        let text = as_text();
        assert_eq!(text.lines().count(), all().len());
        assert!(text.starts_with("about\tlisted\n"));
        assert!(text.lines().all(|l| l.ends_with("\tlisted") || l.ends_with("\thidden")));
    }
}
