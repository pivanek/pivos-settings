//! The sidebar: the app's name, the search field and the list of pages, grouped by
//! section. The computer card at the top opens About.

use gtk::glib;
use gtk::prelude::*;

use crate::{pages, search};

/// Sidebar: search field above the list of pages. Typing anywhere in the window
/// (or Ctrl+F) searches; each matching page shows what matched under its title.
pub(super) fn sidebar(win: &gtk::ApplicationWindow, stack: &gtk::Stack, pages: &[pages::Page]) -> gtk::Box {
    let search = gtk::SearchEntry::builder()
        .placeholder_text("Search settings")
        .margin_top(8)
        .margin_bottom(4)
        .margin_start(8)
        .margin_end(8)
        .build();
    search.set_key_capture_widget(Some(win));
    let list = gtk::ListBox::builder().vexpand(true).build();
    list.add_css_class("navigation-sidebar");
    let empty = gtk::Label::builder().label("Nothing found").visible(false).margin_top(12).build();
    empty.add_css_class("dim-label");

    struct Row {
        row: gtk::ListBoxRow,
        sub: gtk::Label,
        title: &'static str,
        keywords: &'static [&'static str],
        available: fn() -> bool,
    }
    let mut rows = Vec::new();
    let mut sections = std::collections::HashMap::new();
    for page in pages {
        let sub = gtk::Label::builder()
            .xalign(0.0)
            .visible(false)
            .wrap(true)
            .max_width_chars(22)
            .build();
        sub.add_css_class("dim-label");
        sub.add_css_class("caption");
        let row = if page.id == pages::CARD {
            computer_card(&sub)
        } else {
            sections.insert(page.id.to_string(), page.section);
            page_row(page, &sub)
        };
        row.set_widget_name(page.id);
        row.set_visible((page.available)());
        list.append(&row);
        rows.push(Row { row, sub, title: page.title, keywords: page.keywords, available: page.available });
    }

    // a group title above the first shown row of each section (hidden rows are skipped,
    // so the titles stay right while searching)
    {
        let weak = list.downgrade();
        list.set_header_func(move |row, _| {
            let section = |r: &gtk::ListBoxRow| sections.get(r.widget_name().as_str()).copied();
            let Some(mine) = section(row) else {
                row.set_header(None::<&gtk::Widget>);
                return;
            };
            let mut prev = None;
            if let Some(list) = weak.upgrade() {
                let mut i = row.index() - 1;
                while i >= 0 {
                    match list.row_at_index(i) {
                        Some(r) if r.is_visible() => {
                            prev = Some(r);
                            break;
                        }
                        _ => i -= 1,
                    }
                }
            }
            if prev.as_ref().and_then(section) == Some(mine) {
                row.set_header(None::<&gtk::Widget>);
            } else {
                let h = gtk::Label::builder()
                    .label(mine.title().to_uppercase())
                    .xalign(0.0)
                    .margin_top(14)
                    .margin_bottom(4)
                    .margin_start(14)
                    .build();
                h.add_css_class("section-title");
                row.set_header(Some(&h));
            }
        });
    }
    let rows = std::rc::Rc::new(rows);

    // list <-> stack
    {
        let stack = stack.clone();
        list.connect_row_selected(move |_, row| {
            if let Some(row) = row {
                stack.set_visible_child_name(&row.widget_name());
            }
        });
    }
    if let Some(name) = stack.visible_child_name() {
        if let Some(r) = rows.iter().find(|r| r.row.widget_name() == name) {
            list.select_row(Some(&r.row));
        }
    }

    {
        let rows = rows.clone();
        let list = list.clone();
        let empty = empty.clone();
        search.connect_search_changed(move |s| {
            let query = s.text();
            let searching = !query.trim().is_empty();
            let mut first = None;
            for r in rows.iter() {
                let hit = if (r.available)() { search::matches(&query, r.title, r.keywords) } else { None };
                r.row.set_visible(hit.is_some());
                let hits = hit.unwrap_or_default();
                r.sub.set_visible(searching && !hits.is_empty());
                r.sub.set_text(&hits.join(", "));
                if r.row.is_visible() && first.is_none() {
                    first = Some(r.row.clone());
                }
            }
            empty.set_visible(first.is_none());
            list.invalidate_headers();
            // keep the shown page if it still matches, otherwise show the first match
            let selected_visible = list.selected_row().is_some_and(|r| r.is_visible());
            if !selected_visible {
                if let Some(f) = &first {
                    list.select_row(Some(f));
                }
            }
        });
    }
    {
        let rows = rows.clone();
        let list = list.clone();
        search.connect_activate(move |_| {
            if let Some(r) = rows.iter().find(|r| r.row.is_visible()) {
                list.select_row(Some(&r.row));
            }
        });
    }
    search.connect_stop_search(|s| s.set_text(""));
    // a page for an optional package comes or goes after a terminal installed or removed
    // it: check again whenever the window gets the focus back
    {
        let search = search.clone();
        win.connect_is_active_notify(move |w| {
            if w.is_active() {
                search.emit_by_name::<()>("search-changed", &[]);
            }
        });
    }

    // Tab leaves the list (arrows walk it): every row is focusable, and focusing a row
    // selects its page, so Tab used to switch pages one by one
    {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let (stack, search) = (stack.clone(), search.clone());
        keys.connect_key_pressed(move |_, key, _, mods| {
            use gtk::gdk::Key;
            let back = key == Key::ISO_Left_Tab || (key == Key::Tab && mods.contains(gtk::gdk::ModifierType::SHIFT_MASK));
            if back {
                search.grab_focus();
            } else if key == Key::Tab {
                if let Some(page) = stack.visible_child() {
                    page.child_focus(gtk::DirectionType::TabForward);
                }
            } else {
                return glib::Propagation::Proceed;
            }
            glib::Propagation::Stop
        });
        list.add_controller(keys);
    }

    // Ctrl+F
    let shortcuts = gtk::ShortcutController::new();
    shortcuts.set_scope(gtk::ShortcutScope::Global);
    {
        let search = search.clone();
        shortcuts.add_shortcut(gtk::Shortcut::new(
            gtk::ShortcutTrigger::parse_string("<Control>f"),
            Some(gtk::CallbackAction::new(move |_, _| {
                search.grab_focus();
                glib::Propagation::Stop
            })),
        ));
    }
    win.add_controller(shortcuts);

    let b = gtk::Box::builder().orientation(gtk::Orientation::Vertical).width_request(216).build();
    b.add_css_class("rail");
    b.append(&brand());
    b.append(&search);
    b.append(&list);
    b.append(&empty);
    b
}

/// A sidebar row: the page's icon and title, the search hits under the title.
fn page_row(page: &pages::Page, sub: &gtk::Label) -> gtk::ListBoxRow {
    let b = gtk::Box::builder()
        .spacing(10)
        .margin_top(5)
        .margin_bottom(5)
        .margin_start(6)
        .margin_end(6)
        .build();
    let icon = gtk::Image::from_icon_name(page.icon);
    icon.set_valign(gtk::Align::Start);
    icon.add_css_class("rail-icon");
    let texts = gtk::Box::new(gtk::Orientation::Vertical, 2);
    texts.append(&gtk::Label::builder().label(page.title).xalign(0.0).build());
    texts.append(sub);
    b.append(&icon);
    b.append(&texts);
    gtk::ListBoxRow::builder().child(&b).build()
}

/// The first row: this computer (host name, system, user); opens About.
fn computer_card(sub: &gtk::Label) -> gtk::ListBoxRow {
    let b = gtk::Box::builder()
        .spacing(10)
        .margin_top(8)
        .margin_bottom(8)
        .margin_start(6)
        .margin_end(6)
        .build();
    let tile = gtk::Image::from_icon_name("computer-symbolic");
    tile.set_pixel_size(20);
    tile.set_valign(gtk::Align::Center);
    tile.add_css_class("card-tile");
    let texts = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).valign(gtk::Align::Center).build();
    let host = glib::host_name().to_string();
    let name = gtk::Label::builder()
        .label(&host)
        .xalign(0.0)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .max_width_chars(18)
        .tooltip_text(&host)
        .build();
    name.add_css_class("heading");
    let meta = gtk::Label::builder()
        .label(format!("PivOS · {}", glib::user_name().to_string_lossy()))
        .xalign(0.0)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();
    meta.add_css_class("dim-label");
    meta.add_css_class("caption");
    texts.append(&name);
    texts.append(&meta);
    texts.append(sub);
    b.append(&tile);
    b.append(&texts);
    let row = gtk::ListBoxRow::builder().child(&b).build();
    row.add_css_class("computer-card");
    row.set_tooltip_text(Some("About this computer"));
    row
}

/// The app icon (a gear with a beer mug), rendered from org.pivos.Settings.svg at twice
/// the shown size. GTK decodes PNG itself; for SVG it starts a sandboxed helper (5 MB).
const ICON_PNG: &[u8] = include_bytes!("../../data/org.pivos.Settings-56.png");

/// Icon and name at the top of the rail.
fn brand() -> gtk::Box {
    let b = gtk::Box::builder()
        .spacing(10)
        .margin_top(14)
        .margin_bottom(6)
        .margin_start(12)
        .margin_end(8)
        .build();
    // from the embedded file, so it shows without an installed icon theme entry
    if let Ok(texture) = gtk::gdk::Texture::from_bytes(&glib::Bytes::from_static(ICON_PNG)) {
        let img = gtk::Image::from_paintable(Some(&texture));
        img.set_pixel_size(28);
        b.append(&img);
    }
    let name = gtk::Label::builder().label("PivOS Settings").xalign(0.0).build();
    name.add_css_class("brand");
    b.append(&name);
    b
}
