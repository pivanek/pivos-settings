//! XWayland primary output. X11 games (e.g. CS2) put their window on the X11
//! primary output, which labwc does not set. `xrandr --primary` fails on Xwayland
//! with rotated outputs, so RRSetOutputPrimary is called directly.

use std::time::{Duration, Instant};
use x11rb::connection::Connection as _;
use x11rb::errors::ReplyError;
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
    read(&conn, root).map_err(err)
}

fn read(conn: &RustConnection, root: u32) -> Result<(Option<String>, Vec<XOutput>), ReplyError> {
    let (outputs, time) = outputs(conn, root)?;
    let prim = conn.randr_get_output_primary(root)?.reply()?.output;
    let mut primary = None;
    let mut outs = Vec::new();
    for (o, info) in outputs {
        let name = String::from_utf8_lossy(&info.name).into_owned();
        let geometry = if info.crtc != 0 {
            let c = conn.randr_get_crtc_info(info.crtc, time)?.reply()?;
            Some((c.x, c.y, c.width, c.height))
        } else {
            None
        };
        if is_primary(o, prim) {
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

/// Makes the output `name` the X11 primary one.
pub fn set(name: &str) -> Result<(), String> {
    let (conn, root) = connect()?;
    let (outputs, _) = outputs(&conn, root).map_err(err)?;
    let Some(o) = output_named(outputs.iter().map(|(o, info)| (*o, info.name.as_slice())), name) else {
        return Err(format!("Xwayland has no output {name}"));
    };
    make_primary(&conn, root, o).map_err(err)
}

/// The output to make primary from the saved layout's outputs (name, marked primary,
/// turned on): the first marked one that is on. None: leave the X11 primary alone.
pub fn choose<'a>(outputs: impl IntoIterator<Item = (&'a str, bool, bool)>) -> Option<&'a str> {
    outputs.into_iter().find(|&(_, primary, enabled)| primary && enabled).map(|(name, _, _)| name)
}

/// The X11 id of the output called `name` (RandR output names are bytes).
fn output_named<'a>(outputs: impl IntoIterator<Item = (u32, &'a [u8])>, name: &str) -> Option<u32> {
    outputs.into_iter().find(|&(_, n)| n == name.as_bytes()).map(|(o, _)| o)
}

/// RandR reports "no primary" as output 0.
fn is_primary(output: u32, primary: u32) -> bool {
    primary != 0 && output == primary
}

fn make_primary(conn: &RustConnection, root: u32, output: u32) -> Result<(), ReplyError> {
    conn.randr_set_output_primary(root, output)?.check()?;
    Ok(conn.flush()?)
}

/// Each output with its info (name, connection, CRTC), and the time stamp that CRTC
/// requests need.
fn outputs(conn: &RustConnection, root: u32) -> Result<(Vec<(u32, randr::GetOutputInfoReply)>, u32), ReplyError> {
    let res = conn.randr_get_screen_resources_current(root)?.reply()?;
    let mut v = Vec::new();
    for &o in &res.outputs {
        v.push((o, conn.randr_get_output_info(o, res.config_timestamp)?.reply()?));
    }
    Ok((v, res.config_timestamp))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choose_the_saved_primary() {
        // two monitors, the second one is the primary
        assert_eq!(choose([("DP-2", false, true), ("HDMI-A-1", true, true)]), Some("HDMI-A-1"));
        // the primary one is turned off: leave the X11 primary alone
        assert_eq!(choose([("DP-2", false, true), ("HDMI-A-1", true, false)]), None);
        assert_eq!(choose([("DP-2", false, true)]), None);
        assert_eq!(choose([]), None);
    }

    #[test]
    fn find_the_output_by_name() {
        let outs: [(u32, &[u8]); 2] = [(0x41, b"DP-2"), (0x42, b"HDMI-A-1")];
        assert_eq!(output_named(outs, "HDMI-A-1"), Some(0x42));
        assert_eq!(output_named(outs, "DP-2"), Some(0x41));
        assert_eq!(output_named(outs, "DP-20"), None);
        assert_eq!(output_named(outs, ""), None);
    }

    #[test]
    fn no_primary_is_output_zero() {
        assert!(is_primary(0x42, 0x42));
        assert!(!is_primary(0x41, 0x42));
        assert!(!is_primary(0, 0));
    }
}
