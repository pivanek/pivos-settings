//! pivos-displayd: applies the saved display layout (~/.config/pivos/displays.json)
//! again whenever a monitor is connected or disconnected. A monitor that is switched off
//! often disconnects (DisplayPort does), and labwc then puts it back with its default
//! position and mode.
//!
//! It watches the compositor's wlr-output-management heads (one per connected monitor)
//! and applies the layout with the same code as `pivos-settings displays apply`. The
//! layout at login is not its job: labwc autostart runs `pivos-settings displays apply`,
//! so the login still works when this is turned off or removed.
//! Own package (pivos-displayd), started by its /etc/xdg/autostart entry (Startup Apps
//! can turn it off); exits with the compositor. No GTK: it runs for the whole session,
//! so it has to stay small (about 3 MB RSS, 1 MB PSS).

#[allow(dead_code)]
#[path = "../displays.rs"]
mod displays;
#[allow(dead_code)]
#[path = "../files.rs"]
mod files;
#[allow(dead_code)]
#[path = "../xprimary.rs"]
mod xprimary;

use std::collections::HashSet;
use std::os::fd::AsRawFd;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use wayland_client::backend::{ObjectId, WaylandError};
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::wl_registry;
use wayland_client::{event_created_child, Connection, Dispatch, DispatchError, EventQueue, Proxy, QueueHandle};
use wayland_protocols_wlr::output_management::v1::client::{
    zwlr_output_head_v1::{self, ZwlrOutputHeadV1},
    zwlr_output_manager_v1::{self, ZwlrOutputManagerV1},
    zwlr_output_mode_v1::{self, ZwlrOutputModeV1},
};

/// Wait this long after the last change: a monitor that wakes up can connect,
/// disconnect and connect again while its link comes up.
const SETTLE: Duration = Duration::from_millis(1500);

#[derive(Default)]
struct State {
    /// heads the compositor reports now; a reconnected monitor gets a new head
    heads: HashSet<ObjectId>,
    /// heads at the last apply (None before the first `done`)
    applied: Option<HashSet<ObjectId>>,
    /// when to apply the saved layout
    due: Option<Instant>,
    finished: bool,
}

impl State {
    /// Every batch of head changes ends with the manager's `done`.
    fn done(&mut self) {
        match &self.applied {
            // the monitors connected at start: the login layout is applied by
            // `pivos-settings displays apply`, only remember them
            None => self.applied = Some(self.heads.clone()),
            Some(applied) if *applied != self.heads => self.due = Some(Instant::now() + SETTLE),
            Some(_) => {}
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrOutputManagerV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwlrOutputManagerV1,
        event: zwlr_output_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_output_manager_v1::Event::Head { head } => {
                state.heads.insert(head.id());
            }
            zwlr_output_manager_v1::Event::Done { .. } => state.done(),
            zwlr_output_manager_v1::Event::Finished => state.finished = true,
            _ => {}
        }
    }

    event_created_child!(State, ZwlrOutputManagerV1, [
        zwlr_output_manager_v1::EVT_HEAD_OPCODE => (ZwlrOutputHeadV1, ()),
    ]);
}

impl Dispatch<ZwlrOutputHeadV1, ()> for State {
    fn event(
        state: &mut Self,
        head: &ZwlrOutputHeadV1,
        event: zwlr_output_head_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwlr_output_head_v1::Event::Finished = event {
            // the monitor was disconnected
            state.heads.remove(&head.id());
            if head.version() >= 3 {
                head.release();
            }
        }
    }

    event_created_child!(State, ZwlrOutputHeadV1, [
        zwlr_output_head_v1::EVT_MODE_OPCODE => (ZwlrOutputModeV1, ()),
    ]);
}

impl Dispatch<ZwlrOutputModeV1, ()> for State {
    fn event(
        _: &mut Self,
        mode: &ZwlrOutputModeV1,
        event: zwlr_output_mode_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwlr_output_mode_v1::Event::Finished = event {
            if mode.version() >= 3 {
                mode.release();
            }
        }
    }
}

fn log(msg: &str) {
    eprintln!("pivos-displayd: {msg}");
}

/// One instance per Wayland session: a lock in XDG_RUNTIME_DIR, held while the process
/// lives (the kernel drops it when it exits). Returns None when another one holds it.
fn single_instance() -> Result<Option<std::fs::File>, String> {
    use std::os::fd::AsRawFd as _;
    let dir = std::env::var_os("XDG_RUNTIME_DIR").ok_or("XDG_RUNTIME_DIR is not set")?;
    let display = std::env::var("WAYLAND_DISPLAY").unwrap_or_else(|_| "wayland-0".into());
    let path = std::path::Path::new(&dir).join(format!("pivos-displayd-{}.lock", display.replace('/', "_")));
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Ok(None);
    }
    Ok(Some(file))
}

/// How the event loop ends badly.
enum Exit {
    /// the compositor closed the connection: the normal end of the session
    Disconnected,
    Error(String),
}

/// The Wayland socket closed under us (labwc exited at logout). The backend reports an
/// end of file as `BrokenPipe`; a peer that went away while we wrote gives the others.
fn is_disconnect(e: &WaylandError) -> bool {
    use std::io::ErrorKind::{BrokenPipe, ConnectionAborted, ConnectionReset, UnexpectedEof};
    matches!(e, WaylandError::Io(io) if matches!(io.kind(), BrokenPipe | ConnectionReset | ConnectionAborted | UnexpectedEof))
}

/// A Wayland error as an `Exit`: a closed connection is not an error.
fn wl_exit(context: &str, e: WaylandError) -> Exit {
    if is_disconnect(&e) {
        Exit::Disconnected
    } else {
        Exit::Error(format!("{context}: {e}"))
    }
}

fn dispatch_exit(e: DispatchError) -> Exit {
    match e {
        DispatchError::Backend(e) => wl_exit("Wayland connection", e),
        e => Exit::Error(format!("Wayland: {e}")),
    }
}

fn run() -> Result<(), String> {
    let Some(_lock) = single_instance()? else {
        log("already running in this session");
        return Ok(());
    };
    let conn = Connection::connect_to_env().map_err(|e| format!("no Wayland compositor: {e}"))?;
    let (globals, mut queue) =
        registry_queue_init::<State>(&conn).map_err(|e| format!("Wayland registry: {e}"))?;
    let qh = queue.handle();
    let _manager: ZwlrOutputManagerV1 = globals
        .bind(&qh, 1..=4, ())
        .map_err(|e| format!("the compositor has no wlr-output-management: {e}"))?;

    match watch(&mut queue) {
        Ok(()) | Err(Exit::Disconnected) => Ok(()),
        Err(Exit::Error(e)) => Err(e),
    }
}

/// The event loop: applies the saved layout after the connected monitors change. Ends
/// when the compositor finishes the output manager or closes the connection.
fn watch(queue: &mut EventQueue<State>) -> Result<(), Exit> {
    let mut state = State::default();
    loop {
        queue.dispatch_pending(&mut state).map_err(dispatch_exit)?;
        if state.finished {
            return Ok(());
        }
        if state.due.is_some_and(|due| Instant::now() >= due) {
            state.due = None;
            state.applied = Some(state.heads.clone());
            // runs wlr-randr, which changes the heads' modes and positions but adds or
            // removes none, so its own events do not trigger another apply
            // Xwayland is already running after login: do not hold the loop for long
            match displays::apply_saved(Duration::from_secs(2)) {
                Ok(msg) => log(&msg),
                Err(e) => log(&format!("cannot apply the saved layout: {e}")),
            }
            continue;
        }
        queue.flush().map_err(|e| wl_exit("Wayland connection", e))?;
        let Some(guard) = queue.prepare_read() else {
            continue;
        };
        let timeout = state.due.map_or(-1, |due| {
            due.saturating_duration_since(Instant::now()).as_millis().min(i32::MAX as u128) as i32
        });
        let mut pfd = libc::pollfd {
            fd: guard.connection_fd().as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        let n = unsafe { libc::poll(&mut pfd, 1, timeout) };
        if n < 0 {
            let e = std::io::Error::last_os_error();
            if e.kind() != std::io::ErrorKind::Interrupted {
                return Err(Exit::Error(format!("poll: {e}")));
            }
        } else if n > 0 {
            match guard.read() {
                Ok(_) => {}
                Err(WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(wl_exit("Wayland connection", e)),
            }
        }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            log(&e);
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Error, ErrorKind};

    #[test]
    fn a_closed_connection_is_the_end_of_the_session() {
        for kind in [ErrorKind::BrokenPipe, ErrorKind::ConnectionReset, ErrorKind::UnexpectedEof] {
            assert!(is_disconnect(&WaylandError::Io(Error::from(kind))), "{kind:?}");
            assert!(matches!(dispatch_exit(DispatchError::Backend(WaylandError::Io(Error::from(kind)))), Exit::Disconnected));
        }
    }

    #[test]
    fn other_errors_are_errors() {
        for kind in [ErrorKind::PermissionDenied, ErrorKind::InvalidData, ErrorKind::WouldBlock] {
            assert!(!is_disconnect(&WaylandError::Io(Error::from(kind))), "{kind:?}");
        }
        assert!(matches!(wl_exit("x", WaylandError::Io(Error::from(ErrorKind::InvalidData))), Exit::Error(_)));
    }
}
