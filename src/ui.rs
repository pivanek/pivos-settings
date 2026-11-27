//! Main window: sidebar with the pages on the left, the page on the right.

use gtk::glib;
use gtk::prelude::*;
use std::process::ExitCode;

use crate::{pages, search};

pub fn run(start_page: Option<String>) -> ExitCode {
    // software rendering: ~25 MB instead of 75-130 MB with Vulkan/GL, plenty fast for
    // forms, and the app keeps working when the GPU driver is what is being debugged
    if std::env::var_os("GSK_RENDERER").is_none() {
        std::env::set_var("GSK_RENDERER", "cairo");
    }
    let app = gtk::Application::builder()
        .application_id("org.pivos.Settings")
        .build();
    app.connect_activate(move |app| {
        // a second launch only raises the window that is already open
        if let Some(win) = app.active_window() {
            win.present();
            return;
        }
        build_window(app, start_page.as_deref());
    });
    // GTK must not parse our arguments (they were handled in main)
    let code = app.run_with_args(&["pivos-settings"]);
    ExitCode::from(code.get() as u8)
}

fn build_window(app: &gtk::Application, start_page: Option<&str>) {
    let win = gtk::ApplicationWindow::builder()
        .application(app)
        .title("PivOS Settings")
        .default_width(980)
        .default_height(720)
        .build();

    let stack = gtk::Stack::builder()
        .transition_type(gtk::StackTransitionType::None)
        .hexpand(true)
        .vexpand(true)
        .build();
    let pages = pages::all();
    for page in &pages {
        let widget = (page.build)(&win);
        stack.add_titled(&widget, Some(page.id), page.title);
    }
    if let Some(id) = start_page {
        if stack.child_by_name(id).is_some() {
            stack.set_visible_child_name(id);
        } else {
            eprintln!("pivos-settings: unknown page {id}");
        }
    }

    let sidebar = sidebar(&win, &stack, &pages);
    let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    root.append(&sidebar);
    root.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    root.append(&stack);
    win.set_child(Some(&root));

    install_css();
    win.present();
}

/// Sidebar: search field above the list of pages. Typing anywhere in the window
/// (or Ctrl+F) searches; each matching page shows what matched under its title.
fn sidebar(win: &gtk::ApplicationWindow, stack: &gtk::Stack, pages: &[pages::Page]) -> gtk::Box {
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
    }
    let mut rows = Vec::new();
    for page in pages {
        let b = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .margin_top(6)
            .margin_bottom(6)
            .margin_start(6)
            .margin_end(6)
            .build();
        b.append(&gtk::Label::builder().label(page.title).xalign(0.0).build());
        let sub = gtk::Label::builder()
            .xalign(0.0)
            .visible(false)
            .wrap(true)
            .max_width_chars(22)
            .build();
        sub.add_css_class("dim-label");
        sub.add_css_class("caption");
        b.append(&sub);
        let row = gtk::ListBoxRow::builder().child(&b).name(page.id).build();
        list.append(&row);
        rows.push(Row { row, sub, title: page.title, keywords: page.keywords });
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
                let hit = search::matches(&query, r.title, r.keywords);
                r.row.set_visible(hit.is_some());
                let hits = hit.unwrap_or_default();
                r.sub.set_visible(searching && !hits.is_empty());
                r.sub.set_text(&hits.join(", "));
                if r.row.is_visible() && first.is_none() {
                    first = Some(r.row.clone());
                }
            }
            empty.set_visible(first.is_none());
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

    let b = gtk::Box::builder().orientation(gtk::Orientation::Vertical).width_request(200).build();
    b.append(&search);
    b.append(&list);
    b.append(&empty);
    b
}

fn install_css() {
    let css = gtk::CssProvider::new();
    css.load_from_string(
        ".page-title { font-size: 1.4em; font-weight: bold; }
         .warning-text { color: #e5a50a; }
         .error-text { color: #e01b24; }
         .mono { font-family: monospace; }",
    );
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

/// Page header used by all pages.
pub fn page_header(title: &str, subtitle: &str) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 2);
    let t = gtk::Label::builder().label(title).xalign(0.0).build();
    t.add_css_class("page-title");
    let s = gtk::Label::builder().label(subtitle).xalign(0.0).wrap(true).build();
    s.add_css_class("dim-label");
    b.append(&t);
    b.append(&s);
    b
}
