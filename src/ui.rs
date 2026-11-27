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

/// Runs `work` off the GUI thread, then `done` with its result on the GUI thread.
pub fn bg<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce(T) + 'static,
) {
    let task = gtk::gio::spawn_blocking(work);
    glib::spawn_future_local(async move {
        if let Ok(v) = task.await {
            done(v);
        }
    });
}

/// Runs a command; stdout on success, otherwise stderr (or stdout) as the error.
pub fn cmd(program: &str, args: &[&str]) -> Result<String, String> {
    let out = std::process::Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("cannot run {program}: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let err = if err.is_empty() {
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        } else {
            err
        };
        Err(if err.is_empty() { format!("{program} failed") } else { err })
    }
}

/// While `widget` is shown, runs a monitoring command (pactl subscribe, nmcli monitor)
/// and calls `changed` on the GUI thread after it prints something (at most every 300 ms).
pub fn watch(
    widget: &impl IsA<gtk::Widget>,
    program: &'static str,
    args: &'static [&'static str],
    changed: impl Fn() + 'static,
) {
    use std::io::Read;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    let changed = std::rc::Rc::new(changed);
    let running: std::rc::Rc<std::cell::RefCell<Option<(std::process::Child, glib::SourceId)>>> =
        Default::default();
    {
        let running = running.clone();
        widget.connect_map(move |_| {
            if running.borrow().is_some() {
                return;
            }
            let Ok(mut child) = child_command(program)
                .args(args)
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null())
                .spawn()
            else {
                return;
            };
            let dirty = Arc::new(AtomicBool::new(false));
            let mut out = child.stdout.take().expect("piped stdout");
            {
                let dirty = dirty.clone();
                std::thread::spawn(move || {
                    let mut buf = [0u8; 4096];
                    while matches!(out.read(&mut buf), Ok(n) if n > 0) {
                        dirty.store(true, Ordering::Relaxed);
                    }
                });
            }
            let changed = changed.clone();
            let id = glib::timeout_add_local(std::time::Duration::from_millis(300), move || {
                if dirty.swap(false, Ordering::Relaxed) {
                    changed();
                }
                glib::ControlFlow::Continue
            });
            *running.borrow_mut() = Some((child, id));
        });
    }
    widget.connect_unmap(move |_| {
        if let Some((mut child, id)) = running.borrow_mut().take() {
            id.remove();
            let _ = child.kill();
            let _ = child.wait();
        }
    });
}

/// Opens a terminal running `script` (for steps that need sudo); it waits for Enter.
pub fn open_terminal(script: &str) -> Result<(), String> {
    let wrapped = format!("{script}; echo; read -rp 'Done. Press Enter to close.' _");
    for term in ["foot", "alacritty"] {
        let ok = std::process::Command::new(term)
            .args(["-e", "sh", "-c", &wrapped])
            .spawn()
            .is_ok();
        if ok {
            return Ok(());
        }
    }
    Err("no terminal found (foot or alacritty)".into())
}

/// A titled group of settings: heading and a framed box for the rows.
pub fn group(title: &str) -> (gtk::Box, gtk::Box) {
    let outer = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let t = gtk::Label::builder().label(title).xalign(0.0).build();
    t.add_css_class("heading");
    outer.append(&t);
    let inner = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(8)
        .margin_top(10)
        .margin_bottom(10)
        .margin_start(12)
        .margin_end(12)
        .build();
    outer.append(&gtk::Frame::builder().child(&inner).build());
    (outer, inner)
}

/// One row: label on the left, control on the right.
pub fn row(label: &str, control: &impl IsA<gtk::Widget>) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let l = gtk::Label::builder().label(label).xalign(0.0).hexpand(true).wrap(true).build();
    b.append(&l);
    control.as_ref().set_valign(gtk::Align::Center);
    b.append(control);
    b
}

/// Standard scrolled page with margins; returns (scroller, content box).
pub fn page(title: &str, subtitle: &str) -> (gtk::ScrolledWindow, gtk::Box) {
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(14)
        .margin_top(18)
        .margin_bottom(18)
        .margin_start(18)
        .margin_end(18)
        .build();
    content.append(&page_header(title, subtitle));
    let scroll = gtk::ScrolledWindow::builder()
        .child(&content)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .build();
    (scroll, content)
}

/// Status line under a page: plain or error.
pub fn set_status(label: &gtk::Label, text: &str, error: bool) {
    label.set_text(text);
    label.set_visible(!text.is_empty());
    if error {
        label.add_css_class("error-text");
    } else {
        label.remove_css_class("error-text");
    }
}

/// A Command whose process gets SIGTERM when this app dies, even when it is killed
/// (long-running monitors such as pactl subscribe would otherwise stay behind).
pub fn child_command(program: &str) -> std::process::Command {
    use std::os::unix::process::CommandExt;
    let mut c = std::process::Command::new(program);
    // SAFETY: prctl is async-signal-safe and touches only the child's own state
    unsafe {
        c.pre_exec(|| {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    c
}
