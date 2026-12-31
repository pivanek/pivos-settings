//! Work that must not block the window: a function off the GUI thread (`bg`, `bg_button`),
//! a monitor command while a page is shown (`watch`), a terminal for steps that need sudo
//! (`open_terminal`, pages use `Status::terminal`; `open_terminal_in` a folder) and noticing the user is back from it
//! (`on_return`).

use gtk::glib;
use gtk::prelude::*;

/// Runs `work` off the GUI thread, then `done` with its result on the GUI thread.
pub fn bg<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce(T) + 'static,
) {
    spawn(work, |v| {
        if let Some(v) = v {
            done(v);
        }
    });
}

/// `bg` started by `button`: the button is off until `work` is done, so it cannot start it
/// twice. A button that is turned off loses the keyboard focus: it gets it back before `done`.
pub fn bg_button<T: Send + 'static>(
    button: &impl IsA<gtk::Widget>,
    work: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce(T) + 'static,
) {
    let button = button.as_ref().clone();
    let focused = button.is_focus();
    button.set_sensitive(false);
    spawn(work, move |v| {
        button.set_sensitive(true);
        if focused {
            button.grab_focus();
        }
        if let Some(v) = v {
            done(v);
        }
    });
}

/// `work` off the GUI thread, then `after` on it: None when `work` panicked (a bug; the
/// details went to stderr, the activity column says at least that it failed).
fn spawn<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, after: impl FnOnce(Option<T>) + 'static) {
    let task = gtk::gio::spawn_blocking(work);
    glib::spawn_future_local(async move {
        let v = task.await.ok();
        if v.is_none() {
            super::log(super::Event::Error, "Internal error: a background task failed");
        }
        after(v);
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

/// Opens a terminal with a shell in `dir` (Storage: "Open terminal here").
pub fn open_terminal_in(dir: &std::path::Path) -> Result<(), String> {
    for term in ["xdg-terminal-exec", "foot", "alacritty"] {
        if std::process::Command::new(term).current_dir(dir).spawn().is_ok() {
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
