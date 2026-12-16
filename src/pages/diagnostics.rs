//! Diagnostics page: the display report plus a live log of display events
//! (kernel messages, DRM hotplug from udev, compositor output changes).

use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::io::{BufRead, BufReader};
use std::process::{Child, Stdio};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

use super::Page;
use crate::{command, diag, displays, files, ui};

pub const PAGE: Page = Page {
    id: "diagnostics",
    title: "Diagnostics",
    section: super::Section::System,
    icon: "utilities-terminal-symbolic",
    keywords: &[
        "Report", "Debug", "Problem", "Troubleshoot", "Log", "Kernel log", "Live event log",
        "EDID", "Driver", "Black screen", "Flicker", "Hotplug", "Xwayland",
        "Ladění", "Chyba", "Problém", "Hlášení", "Ovladač", "Černá obrazovka", "Bliká",
    ],
    available: super::always,
    build,
};

/// A read-only text view in monospace, scrolled (the report, the live log).
fn text_view() -> (gtk::ScrolledWindow, gtk::TextView) {
    let view = gtk::TextView::builder()
        .editable(false)
        .monospace(true)
        .css_classes(["mono"])
        .wrap_mode(gtk::WrapMode::WordChar)
        .left_margin(8)
        .right_margin(8)
        .top_margin(6)
        .bottom_margin(6)
        .build();
    let scroll = gtk::ScrolledWindow::builder()
        .child(&view)
        .hexpand(true)
        .vexpand(true)
        .build();
    (scroll, view)
}

/// The widgets and the state that functions other than `build` use, shared through `Rc`.
struct Ui {
    /// Collects the report again (`load`); off while it is being collected.
    refresh: gtk::Button,
    copy: gtk::Button,
    /// Saves the report as a file in the home folder.
    save: gtk::Button,
    /// Shows or hides the live log, which runs only while it is shown.
    live: gtk::ToggleButton,
    status: ui::Status,
    /// The report: likely problems first, then what each part reports.
    report: gtk::TextView,
    /// The frame of the live log, under the report.
    live_frame: gtk::Frame,
    live_view: gtk::TextView,
    live_log: LiveLog,
    /// The report is collected the first time the page is shown, not when the app starts.
    loaded: Cell<bool>,
}

/// Builds the page: the tools, the report, the live log (hidden until it is turned on).
/// No scrolled page: the report and the log scroll themselves.
fn build(_win: &gtk::ApplicationWindow) -> gtk::Widget {
    let page = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(10)
        .margin_top(20)
        .margin_bottom(24)
        .margin_start(24)
        .margin_end(24)
        .build();
    page.append(&ui::page_header(
        "Diagnostics",
        "What the kernel, the compositor and Xwayland report about your displays, with likely \
         problems at the top. Copy or save the report when asking for help.",
    ));
    let (report_scroll, report) = text_view();
    let (live_scroll, live_view) = text_view();
    live_scroll.set_vexpand(false);
    live_scroll.set_height_request(200);
    let ui = Rc::new(Ui {
        refresh: gtk::Button::with_mnemonic("_Refresh"),
        copy: gtk::Button::with_label("Copy report"),
        save: gtk::Button::with_label("Save report"),
        live: gtk::ToggleButton::with_label("Live event log"),
        status: ui::Status::new(),
        report,
        live_frame: gtk::Frame::builder().label("Live events").child(&live_scroll).visible(false).build(),
        live_view,
        live_log: LiveLog::default(),
        loaded: Cell::new(false),
    });

    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    buttons.append(&ui.refresh);
    buttons.append(&ui.copy);
    buttons.append(&ui.save);
    buttons.append(&ui.live);
    page.append(&buttons);
    // its own line under the tools, so it never gets squeezed next to them
    page.append(ui.status.widget());
    page.append(&report_scroll);
    page.append(&ui.live_frame);

    connect(&ui, &page);
    page.upcast()
}

/// What the page does: the report when first shown and on Refresh, Copy, Save, the live
/// log on and off (and off when the page is destroyed).
fn connect(ui: &Rc<Ui>, page: &gtk::Box) {
    let u = ui.clone();
    page.connect_map(move |_| {
        if !u.loaded.replace(true) {
            load(&u);
        }
    });
    let u = ui.clone();
    ui.refresh.connect_clicked(move |_| load(&u));
    let u = ui.clone();
    ui.copy.connect_clicked(move |btn| {
        btn.clipboard().set_text(&report_text(&u));
        u.status.info("Report copied to the clipboard");
    });
    let u = ui.clone();
    ui.save.connect_clicked(move |_| save(&u));
    let u = ui.clone();
    ui.live.connect_toggled(move |t| {
        u.live_frame.set_visible(t.is_active());
        if t.is_active() {
            u.live_log.start(&u.live_view);
        } else {
            u.live_log.stop();
        }
    });
    let u = ui.clone();
    page.connect_destroy(move |_| u.live_log.stop());
}

/// Collects the report (off the GUI thread: journalctl and nvidia-smi take a moment) and
/// shows it from the top.
fn load(ui: &Rc<Ui>) {
    ui.refresh.set_sensitive(false);
    ui.status.info("Collecting…");
    let ui = ui.clone();
    let task = gtk::gio::spawn_blocking(diag::report);
    glib::spawn_future_local(async move {
        let text = task.await.unwrap_or_else(|_| "report failed".into());
        let buf = ui.report.buffer();
        buf.set_text(&text);
        // start at the findings, not at the end of the kernel log
        buf.place_cursor(&buf.start_iter());
        let mark = buf.create_mark(None, &buf.start_iter(), true);
        ui.report.scroll_mark_onscreen(&mark);
        buf.delete_mark(&mark);
        ui.status.clear();
        ui.refresh.set_sensitive(true);
    });
}

/// The report as shown.
fn report_text(ui: &Ui) -> String {
    let b = ui.report.buffer();
    b.text(&b.start_iter(), &b.end_iter(), false).to_string()
}

/// Save report: ~/pivos-display-report-<date>-<time>.txt.
fn save(ui: &Ui) {
    let stamp = glib::DateTime::now_local()
        .and_then(|d| d.format("%Y%m%d-%H%M%S"))
        .map(|s| s.to_string())
        .unwrap_or_else(|_| "report".into());
    let path = files::home().join(format!("pivos-display-report-{stamp}.txt"));
    match std::fs::write(&path, report_text(ui)) {
        Ok(()) => ui.status.info(&format!("Report saved to {}", path.display())),
        Err(e) => ui.status.error(&format!("Cannot save {}: {e}", path.display())),
    }
}

/// Child processes and the GUI poll of the live log.
#[derive(Default)]
struct LiveLog {
    children: RefCell<Vec<Child>>,
    poll: RefCell<Option<glib::SourceId>>,
}

impl LiveLog {
    fn start(&self, view: &gtk::TextView) {
        self.stop();
        let (tx, rx) = mpsc::channel::<String>();
        let _ = tx.send("Watching display events. Plug/unplug a cable or reproduce the problem now.".into());

        let commands: [(&str, &[&str]); 2] = [
            // kernel messages from now on (all of them: a blackout may come with an unexpected line)
            ("journalctl", &["-k", "-f", "-n", "0", "-o", "short-precise", "-q"]),
            // hotplug and mode changes on the DRM devices
            ("udevadm", &["monitor", "--kernel", "--subsystem-match=drm"]),
        ];
        for (cmd, args) in commands {
            match command::child(cmd).args(args).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() {
                Ok(mut child) => {
                    let out = child.stdout.take().expect("piped stdout");
                    let tx = tx.clone();
                    let tag = if cmd == "udevadm" { "udev" } else { "kernel" };
                    std::thread::spawn(move || {
                        for line in BufReader::new(out).lines().map_while(Result::ok) {
                            if line.trim().is_empty() || line.starts_with("monitor will print") {
                                continue;
                            }
                            if tx.send(format!("[{tag}] {line}")).is_err() {
                                break;
                            }
                        }
                    });
                    self.children.borrow_mut().push(child);
                }
                Err(e) => {
                    let _ = tx.send(format!("cannot run {cmd}: {e}"));
                }
            }
        }

        // compositor view: what changed since the last look (2 s)
        {
            let tx = tx.clone();
            std::thread::spawn(move || {
                let mut last: Vec<String> = Vec::new();
                loop {
                    let now: Vec<String> = match displays::query() {
                        Ok(o) => o.iter().map(|o| o.summary()).collect(),
                        Err(e) => vec![e],
                    };
                    if !last.is_empty() {
                        for line in now.iter().filter(|l| !last.contains(l)) {
                            if tx.send(format!("[compositor] now: {line}")).is_err() {
                                return;
                            }
                        }
                    }
                    last = now;
                    std::thread::sleep(Duration::from_secs(2));
                    // the GUI dropped the receiver: stop
                    if tx.send(String::new()).is_err() {
                        return;
                    }
                }
            });
        }

        let view = view.clone();
        let id = glib::timeout_add_local(Duration::from_millis(200), move || {
            let buf = view.buffer();
            let mut added = false;
            while let Ok(line) = rx.try_recv() {
                if line.is_empty() {
                    continue;
                }
                let stamp = glib::DateTime::now_local()
                    .and_then(|d| d.format("%H:%M:%S"))
                    .map(|s| s.to_string())
                    .unwrap_or_default();
                buf.insert(&mut buf.end_iter(), &format!("{stamp} {line}\n"));
                added = true;
            }
            if added {
                let mark = buf.create_mark(None, &buf.end_iter(), false);
                view.scroll_mark_onscreen(&mark);
                buf.delete_mark(&mark);
            }
            glib::ControlFlow::Continue
        });
        *self.poll.borrow_mut() = Some(id);
    }

    fn stop(&self) {
        // removing the poll drops the receiver, which ends the reader threads
        if let Some(id) = self.poll.borrow_mut().take() {
            id.remove();
        }
        for mut c in self.children.borrow_mut().drain(..) {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}
