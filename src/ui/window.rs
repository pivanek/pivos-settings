//! The application and its main window: the sidebar on the left, the shown page in the
//! middle, the activity column on the right. A page is built when it is first shown.
//! Also the CSS: style.css with the colours of the applied palette.

use gtk::prelude::*;
use std::process::ExitCode;

use super::activity::{activity_panel, log, Event};
use super::sidebar::sidebar;
use crate::pages;

pub fn run(start_page: Option<String>) -> ExitCode {
    // one malloc arena: with one per worker thread, freed memory stays scattered in all of
    // them and the app grows while switching pages
    // SAFETY: called before any other thread exists
    unsafe { libc::mallopt(libc::M_ARENA_MAX, 1) };
    // software rendering: a fraction of the memory Vulkan/GL takes, plenty fast for forms,
    // and the app keeps working when the GPU driver is what is being debugged
    if std::env::var_os("GSK_RENDERER").is_none() {
        std::env::set_var("GSK_RENDERER", "cairo");
    }
    // a debug build (cargo run, cargo watch) runs next to the installed app; otherwise it
    // would only raise the window of the one already running and exit
    let flags = if cfg!(debug_assertions) {
        gtk::gio::ApplicationFlags::NON_UNIQUE
    } else {
        gtk::gio::ApplicationFlags::empty()
    };
    let app = gtk::Application::builder()
        .application_id(APP_ID)
        .flags(flags)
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
        .default_width(1240)
        .default_height(760)
        .build();

    let stack = gtk::Stack::builder()
        .transition_type(gtk::StackTransitionType::None)
        .hexpand(true)
        .vexpand(true)
        .build();
    let pages = pages::all();
    // an empty box per page; the page itself is built when it is first shown, so a page
    // nobody opens costs no memory and starts no commands
    for page in &pages {
        let holder = gtk::Box::new(gtk::Orientation::Vertical, 0);
        stack.add_titled(&holder, Some(page.id), page.title);
    }
    if let Some(id) = start_page {
        if stack.child_by_name(id).is_some() {
            stack.set_visible_child_name(id);
        } else {
            eprintln!("pivos-settings: unknown page {id}");
        }
    }

    build_shown_page(&win, &stack);
    {
        let win = win.downgrade();
        stack.connect_visible_child_notify(move |stack| {
            if let Some(win) = win.upgrade() {
                build_shown_page(&win, stack);
            }
        });
    }

    let sidebar = sidebar(&win, &stack, &pages);
    let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    root.append(&sidebar);
    root.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    root.append(&stack);
    root.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    root.append(&activity_panel(&stack));
    win.set_child(Some(&root));

    install_css();
    // taskbars and X11 use the named icon; labwc finds it by the app id
    gtk::Window::set_default_icon_name(APP_ID);
    log(Event::Info, "Settings opened");
    win.present();
}

/// Builds the page in the stack's visible box, unless it is already there.
fn build_shown_page(win: &gtk::ApplicationWindow, stack: &gtk::Stack) {
    let Some(holder) = stack.visible_child().and_downcast::<gtk::Box>() else { return };
    if holder.first_child().is_some() {
        return;
    }
    let Some(id) = stack.visible_child_name() else { return };
    if let Some(page) = pages::all().iter().find(|p| p.id == id) {
        let widget = (page.build)(win);
        widget.set_vexpand(true);
        holder.append(&widget);
    }
}

const APP_ID: &str = "org.pivos.Settings";

thread_local! {
    static CSS: gtk::CssProvider = gtk::CssProvider::new();
}

fn install_css() {
    CSS.with(|css| {
        if let Some(display) = gtk::gdk::Display::default() {
            gtk::style_context_add_provider_for_display(
                &display,
                css,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
    });
    reload_theme();
}

/// Loads style.css with the applied palette's colours (called again after a theme change).
pub fn reload_theme() {
    let t = crate::theme::tokens();
    // the matching base theme, so stock widgets start from the right side
    if let Some(s) = gtk::Settings::default() {
        s.set_gtk_application_prefer_dark_theme(t.dark);
    }
    let base: String = include_str!("../style.css")
        .lines()
        .filter(|l| !l.starts_with("@define-color pv_"))
        .map(|l| format!("{l}\n"))
        .collect();
    let css = crate::theme::app_css_tokens(&t) + &base;
    CSS.with(|p| p.load_from_string(&css));
}
