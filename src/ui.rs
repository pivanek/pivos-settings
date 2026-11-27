//! Main window: sidebar with the pages on the left, the page on the right.

use gtk::prelude::*;
use std::process::ExitCode;

use crate::pages;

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

    let sidebar = gtk::StackSidebar::builder().stack(&stack).width_request(170).build();
    let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    root.append(&sidebar);
    root.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    root.append(&stack);
    win.set_child(Some(&root));

    install_css();
    win.present();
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
