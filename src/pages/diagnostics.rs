//! Diagnostics page: the display report plus a live log of display events
//! (kernel messages, DRM hotplug from udev, compositor output changes).

use gtk::glib;
use gtk::prelude::*;
use std::cell::RefCell;
use std::io::{BufRead, BufReader};
use std::process::{Child, Stdio};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

use super::Page;
use crate::{diag, displays, ui};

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

    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let refresh = gtk::Button::with_label("Refresh");
    let copy = gtk::Button::with_label("Copy report");
    let save = gtk::Button::with_label("Save report");
    let live = gtk::ToggleButton::with_label("Live event log");
    let status = gtk::Label::builder().xalign(0.0).hexpand(true).wrap(true).build();
    status.add_css_class("dim-label");
    status.set_visible(false);
    // shown only while it says something
    status.connect_label_notify(|l| l.set_visible(!l.label().is_empty()));
    for w in [refresh.upcast_ref::<gtk::Widget>(), copy.upcast_ref(), save.upcast_ref(), live.upcast_ref()] {
        buttons.append(w);
    }
    page.append(&buttons);
    // its own line under the tools, so it never gets squeezed next to them
    page.append(&status);

    let (report_scroll, report_view) = text_view();
    let (live_scroll, live_view) = text_view();
    let live_frame = gtk::Frame::builder().label("Live events").child(&live_scroll).visible(false).build();
    live_scroll.set_vexpand(false);
    live_scroll.set_height_request(200);
    page.append(&report_scroll);
    page.append(&live_frame);

    // ---- report ----
    let load = {
        let report_view = report_view.clone();
        let status = status.clone();
        let refresh = refresh.clone();
        move || {
            refresh.set_sensitive(false);
            status.set_text("Collecting…");
            let report_view = report_view.clone();
            let status = status.clone();
            let refresh = refresh.clone();
            // journalctl and nvidia-smi take a moment: off the GUI thread
            let task = gtk::gio::spawn_blocking(diag::report);
            glib::spawn_future_local(async move {
                let text = task.await.unwrap_or_else(|_| "report failed".into());
                let buf = report_view.buffer();
                buf.set_text(&text);
                // start at the findings, not at the end of the kernel log
                buf.place_cursor(&buf.start_iter());
                let mark = buf.create_mark(None, &buf.start_iter(), true);
                report_view.scroll_mark_onscreen(&mark);
                buf.delete_mark(&mark);
                status.set_text("");
                refresh.set_sensitive(true);
            });
        }
    };
    // collected when the page is first shown, not when the app starts
    let loaded = Rc::new(std::cell::Cell::new(false));
    {
        let load = load.clone();
        page.connect_map(move |_| {
            if !loaded.replace(true) {
                load();
            }
        });
    }
    refresh.connect_clicked(move |_| load());

    let report_text = {
        let v = report_view.clone();
        move || {
            let b = v.buffer();
            b.text(&b.start_iter(), &b.end_iter(), false).to_string()
        }
    };
    {
        let report_text = report_text.clone();
        let status = status.clone();
        copy.connect_clicked(move |btn| {
            btn.clipboard().set_text(&report_text());
            status.set_text("Copied to the clipboard.");
        });
    }
    {
        let status = status.clone();
        save.connect_clicked(move |_| {
            let stamp = glib::DateTime::now_local()
                .and_then(|d| d.format("%Y%m%d-%H%M%S"))
                .map(|s| s.to_string())
                .unwrap_or_else(|_| "report".into());
            let home = std::env::var("HOME").unwrap_or_default();
            let path = format!("{home}/pivos-display-report-{stamp}.txt");
            match std::fs::write(&path, report_text()) {
                Ok(()) => status.set_text(&format!("Saved to {path}")),
                Err(e) => status.set_text(&format!("Cannot save {path}: {e}")),
            }
        });
    }

    // ---- live log ----
    let live_log = Rc::new(LiveLog::default());
    {
        let live_log = live_log.clone();
        let live_view = live_view.clone();
        live.connect_toggled(move |t| {
            live_frame.set_visible(t.is_active());
            if t.is_active() {
                live_log.start(&live_view);
            } else {
                live_log.stop();
            }
        });
    }
    page.connect_destroy(move |_| live_log.stop());

    page.upcast()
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
            match ui::child_command(cmd).args(args).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() {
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
