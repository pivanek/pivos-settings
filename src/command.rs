//! Running other programs (nmcli, pactl, pacman, timedatectl, ...). Their output is read
//! by code, so they run with English messages: "enabled", not "povoleno". No GUI here.

use std::process::Command;

/// A Command for a program whose output is parsed: English messages (LC_ALL=C), UTF-8
/// kept (names of WiFi networks and apps). Not for terminals or apps the user sees.
pub fn new(program: &str) -> Command {
    let mut c = Command::new(program);
    c.env("LC_ALL", "C.UTF-8");
    c
}

/// Runs `program` and waits for it. Ok: what it printed. Err: why it failed, in its own
/// words (stderr, or stdout when stderr is empty), or "`program` failed".
pub fn run(program: &str, args: &[&str]) -> Result<String, String> {
    let out = new(program).args(args).output().map_err(|e| format!("cannot run {program}: {e}"))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    Err(match (stderr.is_empty(), stdout.is_empty()) {
        (false, _) => stderr,
        (true, false) => stdout,
        (true, true) => format!("{program} failed"),
    })
}

/// `run` for output that is only nice to have: trimmed, None when it failed.
pub fn output(program: &str, args: &[&str]) -> Option<String> {
    run(program, args).ok().map(|s| s.trim().to_string())
}

/// A Command (like `new`) whose process gets SIGTERM when this app dies, even when it is
/// killed: long-running monitors (pactl subscribe, nmcli monitor) would stay behind.
pub fn child(program: &str) -> Command {
    use std::os::unix::process::CommandExt;
    let mut c = new(program);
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

/// `s` as one word for sh, whatever it contains: in single quotes, a ' inside as '\''.
pub fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_and_fails() {
        assert_eq!(run("printf", &["a b"]).as_deref(), Ok("a b"));
        assert_eq!(output("printf", &[" x \n"]).as_deref(), Some("x"));
        // a message on stderr is the error
        assert_eq!(run("sh", &["-c", "echo oops >&2; exit 3"]), Err("oops".to_string()));
        assert_eq!(run("false", &[]), Err("false failed".to_string()));
        assert!(run("no-such-program-here", &[]).unwrap_err().starts_with("cannot run no-such-program-here"));
    }

    #[test]
    fn english_output() {
        assert_eq!(output("sh", &["-c", "echo $LC_ALL"]).as_deref(), Some("C.UTF-8"));
    }

    #[test]
    fn quoting() {
        assert_eq!(quote("a b"), "'a b'");
        assert_eq!(quote("it's"), r"'it'\''s'");
    }
}
