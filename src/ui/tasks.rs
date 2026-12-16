//! Work that must not block the window: a function off the GUI thread (`bg`), a monitor
//! command while a page is shown (`watch`), a terminal for steps that need sudo
//! (`open_terminal`, pages use `Status::terminal`) and noticing the user is back from it
//! (`on_return`).

use gtk::glib;
use gtk::prelude::*;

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

/// Keeps `widget` up to date while it is shown: calls `changed` when it is shown, then
/// runs a monitoring command (pactl subscribe, nmcli monitor) and calls `changed` again
/// on the GUI thread after it prints something (at most every 300 ms).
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
            changed();
            if running.borrow().is_some() {
                return;
            }
            let Ok(mut child) = crate::command::child(program)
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

/// Calls `f` whenever the window is active again: the user is back from a terminal the
/// page opened (or from another window), so what the page shows may be old.
pub fn on_return(win: &gtk::ApplicationWindow, f: impl Fn() + 'static) {
    win.connect_is_active_notify(move |w| {
        if w.is_active() && w.is_visible() {
            f();
        }
    });
}
