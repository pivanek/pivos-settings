//! Main window: sidebar with the pages on the left, the page on the right.

use gtk::glib;
use gtk::prelude::*;
use std::process::ExitCode;

use crate::{pages, search};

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

// ---- activity column: what happened in this session, newest first ----

#[derive(Clone, Copy)]
pub enum Event {
    Ok,
    Info,
    Warn,
    Error,
}

thread_local! {
    static ACTIVITY: std::cell::RefCell<Option<(gtk::ListBox, gtk::Stack)>> = const { std::cell::RefCell::new(None) };
}

fn activity_panel(stack: &gtk::Stack) -> gtk::Box {
    let b = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .width_request(260)
        .build();
    b.add_css_class("activity");
    let title = gtk::Label::builder()
        .label("ACTIVITY")
        .xalign(0.0)
        .margin_top(20)
        .margin_bottom(8)
        .margin_start(16)
        .build();
    title.add_css_class("section-title");
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
    let scroll = gtk::ScrolledWindow::builder()
        .child(&list)
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .build();
    b.append(&title);
    b.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    b.append(&scroll);
    ACTIVITY.with(|a| *a.borrow_mut() = Some((list, stack.clone())));
    b
}

/// Adds a line to the activity column, tagged with the page it came from.
pub fn log(kind: Event, text: &str) {
    ACTIVITY.with(|a| {
        let a = a.borrow();
        let Some((list, stack)) = a.as_ref() else { return };
        let page = stack
            .visible_child()
            .map(|c| stack.page(&c).title().map(|t| t.to_string()).unwrap_or_default())
            .unwrap_or_default();
        let time = glib::DateTime::now_local()
            .and_then(|d| d.format("%H:%M:%S"))
            .map(|s| s.to_string())
            .unwrap_or_default();
        let row = gtk::Box::builder()
            .spacing(10)
            .margin_top(8)
            .margin_bottom(8)
            .margin_start(16)
            .margin_end(16)
            .build();
        let dot = gtk::Box::builder().valign(gtk::Align::Start).margin_top(6).build();
        dot.add_css_class("dot");
        dot.add_css_class(match kind {
            Event::Ok => "ok",
            Event::Info => "info",
            Event::Warn => "warn",
            Event::Error => "error",
        });
        let texts = gtk::Box::new(gtk::Orientation::Vertical, 2);
        let msg = gtk::Label::builder()
            .label(text)
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .max_width_chars(28)
            .selectable(true)
            .build();
        let meta = gtk::Label::builder()
            .label(if page.is_empty() { time } else { format!("{time}  {page}") })
            .xalign(0.0)
            .build();
        meta.add_css_class("time");
        meta.add_css_class("mono");
        texts.append(&msg);
        texts.append(&meta);
        row.append(&dot);
        row.append(&texts);
        list.prepend(&row);
        // keep the column short
        while let Some(last) = list.row_at_index(80) {
            list.remove(&last);
        }
    });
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

thread_local! {
    static CSS: gtk::CssProvider = gtk::CssProvider::new();
}

/// The app icon (a gear with a beer mug), rendered from org.pivos.Settings.svg at twice
/// the shown size. GTK decodes PNG itself; for SVG it starts a sandboxed helper (5 MB).
const ICON_PNG: &[u8] = include_bytes!("../data/org.pivos.Settings-56.png");
pub const APP_ID: &str = "org.pivos.Settings";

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
    let base: String = include_str!("style.css")
        .lines()
        .filter(|l| !l.starts_with("@define-color pv_"))
        .map(|l| format!("{l}\n"))
        .collect();
    let css = crate::theme::app_css_tokens(&t) + &base;
    CSS.with(|p| p.load_from_string(&css));
}

/// Page header used by all pages: title and subtitle on the left. The page's tools
/// (Refresh, Copy) can be appended to the returned box; they end up on the right.
pub fn page_header(title: &str, subtitle: &str) -> gtk::Box {
    let header = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let title_box = gtk::Box::new(gtk::Orientation::Vertical, 2);
    let main_title = gtk::Label::builder().label(title).xalign(0.0).build();
    main_title.add_css_class("page-title");

    let subtitle = gtk::Label::builder().label(subtitle).xalign(0.0).wrap(true).build();
    subtitle.add_css_class("dim-label");

    title_box.append(&main_title);
    title_box.append(&subtitle);
    title_box.set_hexpand(true);

    header.append(&title_box);
    header
}

/// How a button looks, by what it does.
pub enum ButtonKind {
    /// plain
    Normal,
    /// accent colour: the main action of the page (Apply)
    Suggested,
    /// red: removes or overwrites something
    Destructive,
}

/// A button with `title` that runs `on_click` when clicked.
pub fn button(title: &str, btn_kind: ButtonKind, on_click: impl Fn(&gtk::Button) + 'static) -> gtk::Button {
    let b = styled_button(title, btn_kind);
    b.connect_clicked(on_click);
    b.set_valign(gtk::Align::Center);
    b
}

/// A button with `title` in the colour of its kind, not connected yet.
fn styled_button(title: &str, kind: ButtonKind) -> gtk::Button {
    let b = gtk::Button::with_label(title);
    match kind {
        ButtonKind::Normal => {}
        ButtonKind::Suggested => b.add_css_class("suggested-action"),
        ButtonKind::Destructive => b.add_css_class("destructive-action"),
    }
    b
}

/// A group that explains a problem and offers the one action that fixes it: `text`,
/// then the button under it. Returns the group (shown only while the problem is there)
/// and the button (to connect).
pub fn notice(title: &str, text: &str, action: &str, kind: ButtonKind) -> (gtk::Box, gtk::Button) {
    let (outer, inner) = group(title);
    let button = styled_button(action, kind);
    button.set_halign(gtk::Align::Start);
    inner.append(&dim(text));
    inner.append(&button);
    (outer, button)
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
    for term in ["xdg-terminal-exec", "foot", "alacritty"] {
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

/// One row of `table`: the name dimmed on the left, the value selectable on the right.
fn attach_table_row(key: &str, val: &str, index: usize, grid: &gtk::Grid) {
    let k_label = gtk::Label::builder().label(key).xalign(0.0).yalign(0.0).width_chars(18).build();
    k_label.add_css_class("dim-label");
    let v_label = gtk::Label::builder()
        .label(val)
        .xalign(1.0)
        .justify(gtk::Justification::Right)
        .wrap(true)
        .selectable(true)
        .hexpand(true)
        .build();
    // figures (sizes, counts, frequencies, times) read as data
    if val.starts_with(|c: char| c.is_ascii_digit()) {
        v_label.add_css_class("value");
        v_label.add_css_class("number");
    }

    grid.attach(&k_label, 0, index as i32, 1, 1);
    grid.attach(&v_label, 1, index as i32, 1, 1);
}

/// Read-only name/value table (About), e.g. inside a `group`: names on the left,
/// selectable values on the right, figures in the number style.
pub fn table(rows: &[(String, String)]) -> gtk::Widget {
    let grid = gtk::Grid::builder().row_spacing(6).column_spacing(18).build();

    for (i, (k, v)) in rows.iter().enumerate() {
        attach_table_row(k, v, i, &grid);
    }
    grid.upcast()
}

/// A titled group of settings: heading and a framed box for the rows.
pub fn group(title: &str) -> (gtk::Box, gtk::Box) {
    let outer = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let t = gtk::Label::builder().label(title.to_uppercase()).xalign(0.0).build();
    t.add_css_class("section-title");
    outer.append(&t);
    let inner = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(8)
        .margin_top(10)
        .margin_bottom(10)
        .margin_start(12)
        .margin_end(12)
        .build();
    let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
    frame.add_css_class("group-frame");
    frame.append(&inner);
    outer.append(&frame);
    (outer, inner)
}

/// Dimmed text, left-aligned and wrapped: explanations and states ("Not installed").
pub fn dim(text: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(text).xalign(0.0).wrap(true).build();
    l.add_css_class("dim-label");
    l
}

/// A small dimmed note under a group: where a setting is saved, what a choice means.
pub fn note(text: &str) -> gtk::Label {
    let l = dim(text);
    l.add_css_class("caption");
    l
}

/// An empty value label for the right side of a row (figures and names read as data).
pub fn value() -> gtk::Label {
    gtk::Label::builder().xalign(1.0).css_classes(["value"]).build()
}

/// The status line of a page, written by `set_status` (hidden while it is empty).
pub fn status_label() -> gtk::Label {
    gtk::Label::builder().xalign(0.0).wrap(true).hexpand(true).visible(false).build()
}

/// Removes everything in `b`, before it is filled again.
pub fn clear(b: &gtk::Box) {
    while let Some(c) = b.first_child() {
        b.remove(&c);
    }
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

/// Standard scrolled page with margins; returns (scroller, content box, header). The page
/// returns the scroller; tools such as Refresh go in the header (see `page_header`).
pub fn page(title: &str, subtitle: &str) -> (gtk::ScrolledWindow, gtk::Box, gtk::Box) {
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(20)
        .margin_top(20)
        .margin_bottom(24)
        .margin_start(24)
        .margin_end(24)
        .build();
    let header = page_header(title, subtitle);
    content.append(&header);
    let scroll = gtk::ScrolledWindow::builder()
        .child(&content)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .build();
    (scroll, content, header)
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

/// Bar for a page's actions, pinned under its scrolled content (same on every page).
pub fn footer() -> gtk::Box {
    gtk::Box::builder()
        .spacing(8)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(24)
        .margin_end(24)
        .build()
}

/// Scrolled page above a seam and its footer bar.
pub fn with_footer(scroll: &impl IsA<gtk::Widget>, footer: &gtk::Box) -> gtk::Widget {
    let outer = gtk::Box::new(gtk::Orientation::Vertical, 0);
    scroll.as_ref().set_vexpand(true);
    outer.append(scroll);
    outer.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    outer.append(footer);
    outer.upcast()
}

/// A dialog window over `win`; returns it and its content box (with the usual margins).
/// The caller fills the box, then calls `present()`.
pub fn dialog(win: &gtk::ApplicationWindow, title: &str, width: i32, height: i32) -> (gtk::Window, gtk::Box) {
    let dialog = gtk::Window::builder()
        .title(title)
        .transient_for(win)
        .modal(true)
        .default_width(width)
        .default_height(height)
        .build();
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(8)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(12)
        .margin_end(12)
        .build();
    dialog.set_child(Some(&content));
    (dialog, content)
}

/// A dialog to pick one item from a list with a search field (installed apps, keyboard
/// layouts). `rows` are the items in order. `matches(index, query)` says whether an item
/// stays in the list; the query is folded like the settings search (`search::fold`:
/// lower case, no diacritics). A click, or Enter for the first item shown, calls
/// `pick(index)` and closes the dialog; Esc closes it.
pub fn picker(
    win: &gtk::ApplicationWindow,
    title: &str,
    placeholder: &str,
    rows: Vec<gtk::ListBoxRow>,
    matches: impl Fn(usize, &str) -> bool + 'static,
    pick: impl Fn(usize) + 'static,
) {
    let (dialog, content) = dialog(win, title, 420, 520);
    let search = gtk::SearchEntry::builder().placeholder_text(placeholder).build();
    let list = gtk::ListBox::new();
    for row in &rows {
        list.append(row);
    }
    {
        let search = search.clone();
        list.set_filter_func(move |row| matches(row.index() as usize, &search::fold(&search.text())));
    }
    {
        let list = list.clone();
        search.connect_search_changed(move |_| list.invalidate_filter());
    }

    // picking closes the dialog; Rc: both the list and the search field call it
    let pick = {
        let dialog = dialog.clone();
        std::rc::Rc::new(move |i: usize| {
            pick(i);
            dialog.close();
        })
    };
    {
        let pick = pick.clone();
        list.connect_row_activated(move |_, row| pick(row.index() as usize));
    }
    // Enter in the search takes the first item still shown
    search.connect_activate(move |_| {
        if let Some(i) = rows.iter().position(|r| r.is_child_visible()) {
            pick(i);
        }
    });
    {
        let dialog = dialog.clone();
        search.connect_stop_search(move |_| dialog.close());
    }

    let scroll = gtk::ScrolledWindow::builder().child(&list).vexpand(true).build();
    content.append(&search);
    content.append(&scroll);
    dialog.present();
    search.grab_focus();
}
