//! XWayland primary output. X11 games (e.g. CS2) put their window on the X11
//! primary output, which labwc does not set. `xrandr --primary` fails on Xwayland
//! with rotated outputs, so RRSetOutputPrimary is called directly.

use std::time::{Duration, Instant};
use x11rb::connection::Connection as _;
use x11rb::protocol::randr::{self, ConnectionExt as _};
use x11rb::rust_connection::RustConnection;

pub struct XOutput {
    pub name: String,
    pub connected: bool,
    /// x, y, width, height of its CRTC
    pub geometry: Option<(i16, i16, u16, u16)>,
}

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

fn connect() -> Result<(RustConnection, u32), String> {
    if std::env::var_os("DISPLAY").is_none() {
        return Err("DISPLAY is not set (Xwayland not running?)".into());
    }
    let (conn, screen) =
        x11rb::connect(None).map_err(|e| format!("cannot open the X display: {e}"))?;
    let root = conn.setup().roots[screen].root;
    Ok((conn, root))
}

/// Outputs as Xwayland sees them, and the primary one.
pub fn get() -> Result<(Option<String>, Vec<XOutput>), String> {
    let (conn, root) = connect()?;
    let res = conn
        .randr_get_screen_resources_current(root)
        .map_err(err)?
        .reply()
        .map_err(err)?;
    let prim = conn
        .randr_get_output_primary(root)
        .map_err(err)?
        .reply()
        .map_err(err)?
        .output;
    let mut primary = None;
    let mut outs = Vec::new();
    for &o in &res.outputs {
        let info = conn
            .randr_get_output_info(o, res.config_timestamp)
            .map_err(err)?
            .reply()
            .map_err(err)?;
        let name = String::from_utf8_lossy(&info.name).into_owned();
        let geometry = if info.crtc != 0 {
            let c = conn
                .randr_get_crtc_info(info.crtc, res.config_timestamp)
                .map_err(err)?
                .reply()
                .map_err(err)?;
            Some((c.x, c.y, c.width, c.height))
        } else {
            None
        };
        if o == prim {
            primary = Some(name.clone());
        }
        outs.push(XOutput {
            name,
            connected: info.connection == randr::Connection::CONNECTED,
            geometry,
        });
    }
    Ok((primary, outs))
}

pub fn set(name: &str) -> Result<(), String> {
    let (conn, root) = connect()?;
    let res = conn
        .randr_get_screen_resources_current(root)
        .map_err(err)?
        .reply()
        .map_err(err)?;
    for &o in &res.outputs {
        let info = conn
            .randr_get_output_info(o, res.config_timestamp)
            .map_err(err)?
            .reply()
            .map_err(err)?;
        if info.name == name.as_bytes() {
            conn.randr_set_output_primary(root, o)
                .map_err(err)?
                .check()
                .map_err(err)?;
            conn.flush().map_err(err)?;
            return Ok(());
        }
    }
    Err(format!("Xwayland has no output {name}"))
}

/// At login Xwayland and its outputs appear a moment after labwc starts.
pub fn set_with_retry(name: &str, timeout: Duration) -> Result<(), String> {
    let start = Instant::now();
    loop {
        match set(name) {
            Ok(()) => return Ok(()),
            Err(e) if start.elapsed() >= timeout => return Err(e),
            Err(_) => std::thread::sleep(Duration::from_millis(300)),
        }
    }
}
