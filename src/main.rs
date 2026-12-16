//! pivos-settings: one settings application with pluggable pages.
//!
//! Without arguments it opens the GUI. The command line part is used at login
//! (labwc autostart) and for debugging without the GUI:
//!   pivos-settings                    open the GUI
//!   pivos-settings --page displays    open the GUI on a page
//!   pivos-settings displays list      outputs as the compositor sees them
//!   pivos-settings displays apply     apply the saved layout (run from labwc autostart)
//!   pivos-settings diag               print the display diagnostics report
//!   pivos-settings about              print information about this computer
//!   pivos-settings theme list         palettes, * marks the applied one
//!   pivos-settings theme apply NAME   apply a palette to the whole desktop
//!   pivos-settings theme export NAME FILE / theme import FILE   share palettes as JSON
//!   pivos-settings theme ensure       write the theme files once (labwc autostart)
//!   pivos-settings packages           installed packages, unused dependencies, cache size
//!   pivos-settings pivos-apps         PivOS's own apps: downloads the list, shows what is installed
//!   pivos-settings defaults list      default apps: kind, current app, installed choices
//!   pivos-settings defaults set KIND APP.desktop   change one (kinds: see defaults list)
//!   pivos-settings passwords          password service (oo7): keyring state and stored items
//!   pivos-settings passwords lock|unlock|delete ITEM   unlock and change read passwords
//!   pivos-settings passwords script install|remove   what the PivOS Apps buttons run
//!   pivos-settings passwords change   from stdin (old, then new on the next line), never arguments

mod audio;
mod autostart;
mod clock;
mod command;
mod defapps;
mod diag;
mod displays;
mod files;
mod labwc;
mod locale;
mod net;
mod packages;
mod pages;
mod pointer;
mod repo;
mod secrets;
mod search;
mod sysinfo;
mod theme;
mod ui;
mod update;
mod xkb;
mod xprimary;

use std::process::ExitCode;

const USAGE: &str = "usage: pivos-settings [--page NAME | displays list | displays apply | diag | about | theme list|apply NAME|export NAME FILE|import FILE|ensure | defaults list|set KIND APP | packages | pivos-apps | mouse | time | autostart list|run | passwords [lock|unlock|change|delete ITEM]]";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        [] => ui::run(None),
        ["--page", page] => ui::run(Some(page.to_string())),
        ["displays", "list"] => match displays::query() {
            Ok(outputs) => {
                for o in &outputs {
                    println!("{}", o.summary());
                }
                ExitCode::SUCCESS
            }
            Err(e) => fail(&e),
        },
        // Xwayland may still be starting at login
        ["displays", "apply"] => match displays::apply_saved(std::time::Duration::from_secs(15)) {
            Ok(msg) => {
                println!("{msg}");
                ExitCode::SUCCESS
            }
            Err(e) => fail(&e),
        },
        ["diag"] => {
            print!("{}", diag::report());
            ExitCode::SUCCESS
        }
        ["about"] => {
            print!("{}", sysinfo::as_text(&sysinfo::collect()));
            ExitCode::SUCCESS
        }
        ["theme", "list"] => {
            let cur = theme::current().name;
            for p in theme::builtin().into_iter().chain(theme::custom()) {
                let mark = if p.name == cur { "*" } else { " " };
                println!("{mark} {} ({})", p.name, if p.dark { "dark" } else { "light" });
            }
            ExitCode::SUCCESS
        }
        ["theme", "apply", name] => {
            let found = theme::builtin()
                .into_iter()
                .chain(theme::custom())
                .find(|p| p.name.eq_ignore_ascii_case(name));
            match found.map(|p| theme::apply(&p)) {
                Some(Ok(notes)) => {
                    println!("applied {name}");
                    for n in notes {
                        println!("note: {n}");
                    }
                    ExitCode::SUCCESS
                }
                Some(Err(e)) => fail(&e),
                None => fail(&format!("no palette called {name} (see: pivos-settings theme list)")),
            }
        }
        ["theme", "export", name, file] => {
            let found = theme::builtin()
                .into_iter()
                .chain(theme::custom())
                .find(|p| p.name.eq_ignore_ascii_case(name));
            match found.map(|p| theme::export(&p, std::path::Path::new(file))) {
                Some(Ok(())) => ExitCode::SUCCESS,
                Some(Err(e)) => fail(&e),
                None => fail(&format!("no palette called {name}")),
            }
        }
        ["theme", "import", file] => match theme::import(std::path::Path::new(file)) {
            Ok(p) => {
                println!("imported {}", p.name);
                ExitCode::SUCCESS
            }
            Err(e) => fail(&e),
        },
        ["theme", "ensure"] => match theme::ensure() {
            Ok(msg) => {
                println!("{msg}");
                ExitCode::SUCCESS
            }
            Err(e) => fail(&e),
        },
        ["packages"] => match packages::query() {
            Ok(s) => {
                print!("{}", packages::as_text(&s));
                ExitCode::SUCCESS
            }
            Err(e) => fail(&e),
        },
        ["passwords"] => match secrets::query() {
            Ok(s) => {
                print!("{}", secrets::as_text(&s));
                ExitCode::SUCCESS
            }
            Err(e) => fail(&e),
        },
        ["passwords", action @ ("lock" | "unlock" | "change")] => {
            let collection = match secrets::query() {
                Ok(secrets::State { collection: Some(c), .. }) => c,
                Ok(_) => return fail("no keyring yet"),
                Err(e) => return fail(&e),
            };
            let r = match *action {
                "lock" => secrets::lock(&collection),
                "unlock" => secrets::unlock(&collection, stdin_line()),
                _ => {
                    let old = stdin_line();
                    secrets::change_password(&collection, old, stdin_line())
                }
            };
            match r {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => fail(&e),
            }
        }
        // what Install… / Remove… on the PivOS Apps page run in the terminal (for tests)
        ["passwords", "script", which @ ("install" | "remove")] => {
            println!("{}", if *which == "install" { secrets::install_script() } else { secrets::remove_script() });
            ExitCode::SUCCESS
        }
        ["passwords", "delete", item] => match secrets::delete(item) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => fail(&e),
        },
        ["pivos-apps"] => match repo::fetch() {
            Ok(s) => {
                print!("{}", repo::as_text(&s));
                ExitCode::SUCCESS
            }
            Err(e) => fail(&e),
        },
        ["time"] => match clock::query() {
            Ok(s) => {
                print!("{}", clock::as_text(&s));
                ExitCode::SUCCESS
            }
            Err(e) => fail(&e),
        },
        ["autostart", "list"] => {
            print!("{}", autostart::as_text());
            ExitCode::SUCCESS
        }
        ["autostart", "run"] => {
            let (started, errors) = autostart::run();
            for name in started {
                println!("started {name}");
            }
            for e in &errors {
                eprintln!("pivos-settings: {e}");
            }
            if errors.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
        }
        ["mouse"] => {
            print!("{}", pointer::as_text());
            ExitCode::SUCCESS
        }
        ["defaults", "list"] => {
            print!("{}", defapps::as_text());
            ExitCode::SUCCESS
        }
        ["defaults", "set", kind, app] => match defapps::kind(kind).map(|k| defapps::set(k, app)) {
            Some(Ok(())) => ExitCode::SUCCESS,
            Some(Err(e)) => fail(&e),
            None => fail(&format!("no kind {kind} (see: pivos-settings defaults list)")),
        },
        ["-h" | "--help"] => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        _ => fail(USAGE),
    }
}

/// One line of stdin without its newline (passwords never come as arguments).
fn stdin_line() -> String {
    let mut l = String::new();
    let _ = std::io::stdin().read_line(&mut l);
    let n = l.trim_end_matches(['\n', '\r']).len();
    l.truncate(n);
    l
}

fn fail(msg: &str) -> ExitCode {
    eprintln!("pivos-settings: {msg}");
    ExitCode::FAILURE
}
