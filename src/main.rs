//! pivos-settings: one settings application with pluggable pages.
//!
//! Without arguments it opens the GUI. The command line part is used at login
//! (labwc autostart) and for debugging without the GUI:
//!   pivos-settings                    open the GUI
//!   pivos-settings --page displays    open the GUI on a page
//!   pivos-settings pages              page ids for --page, "hidden" when its component is missing
//!   pivos-settings displays list      outputs as the compositor sees them
//!   pivos-settings displays apply     apply the saved layout (run from labwc autostart)
//!   pivos-settings diag               print the display diagnostics report
//!   pivos-settings about              print information about this computer
//!   pivos-settings storage            mounted disks: used, free, total
//!   pivos-settings storage caches     the caches the Storage page offers to clean (only reads)
//!   pivos-settings storage scan PATH  sizes of what is in PATH, as lines (only reads; the
//!                                     page runs `storage serve`, the same for paths from stdin, with pkexec)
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
mod caches;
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
mod storage;
mod sysinfo;
mod theme;
mod ui;
mod update;
mod xkb;
mod xprimary;

use std::process::ExitCode;

const USAGE: &str = "usage: pivos-settings [--page NAME | pages | displays list | displays apply | diag | about | storage [caches | scan PATH] | theme list|apply NAME|export NAME FILE|import FILE|ensure | defaults list|set KIND APP | packages | pivos-apps | mouse | time | autostart list|run | passwords [lock|unlock|change|delete ITEM]]";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        [] => ui::run(None),
        ["--page", page] => ui::run(Some(page.to_string())),
        ["displays", "list"] => print(displays::query().map(|outputs| outputs.iter().map(|o| o.summary() + "\n").collect())),
        // Xwayland may still be starting at login
        ["displays", "apply"] => print(displays::apply_saved(std::time::Duration::from_secs(15)).map(|msg| msg + "\n")),
        ["pages"] => print(Ok(pages::as_text())),
        ["diag"] => print(Ok(diag::report())),
        ["about"] => print(Ok(sysinfo::as_text(&sysinfo::collect()))),
        ["storage"] => print(storage::disks().map(|d| storage::as_text(&d))),
        // read-only helpers of the Storage page's system view (run through pkexec)
        ["storage", "scan", path] => match storage::scan_command(path) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => fail(&e),
        },
        ["storage", "serve"] => storage::serve(),
        ["storage", "caches"] => print(caches::find_here(&storage::Progress::default()).map(|c| caches::as_text(&c))),
        ["theme", "list"] => {
            let cur = theme::current().name;
            let line = |p: &theme::Palette| {
                let mark = if p.name == cur { "*" } else { " " };
                format!("{mark} {} ({})\n", p.name, if p.dark { "dark" } else { "light" })
            };
            print(Ok(theme::all().iter().map(line).collect()))
        }
        ["theme", "apply", name] => print(palette(name).and_then(|p| theme::apply(&p)).map(|notes| {
            format!("applied {name}\n") + &notes.iter().map(|n| format!("note: {n}\n")).collect::<String>()
        })),
        ["theme", "export", name, file] => {
            print(palette(name).and_then(|p| theme::export(&p, std::path::Path::new(file))).map(|()| String::new()))
        }
        ["theme", "import", file] => print(theme::import(std::path::Path::new(file)).map(|p| format!("imported {}\n", p.name))),
        ["theme", "ensure"] => print(theme::ensure().map(|msg| msg + "\n")),
        ["packages"] => print(packages::query().map(|s| packages::as_text(&s))),
        ["passwords"] => print(secrets::query().map(|s| secrets::as_text(&s))),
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
            print(r.map(|()| String::new()))
        }
        // what Install… / Remove… on the PivOS Apps page run in the terminal (for tests)
        ["passwords", "script", which @ ("install" | "remove")] => {
            let script = if *which == "install" { secrets::install_script() } else { secrets::remove_script() };
            print(Ok(format!("{script}\n")))
        }
        ["passwords", "delete", item] => print(secrets::delete(item).map(|()| String::new())),
        ["pivos-apps"] => print(repo::fetch().map(|s| repo::as_text(&s))),
        ["time"] => print(clock::query().map(|s| clock::as_text(&s))),
        ["autostart", "list"] => print(Ok(autostart::as_text())),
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
        ["mouse"] => print(Ok(pointer::as_text())),
        ["defaults", "list"] => print(Ok(defapps::as_text())),
        ["defaults", "set", kind, app] => print(
            defapps::kind(kind)
                .ok_or_else(|| format!("no kind {kind} (see: pivos-settings defaults list)"))
                .and_then(|k| defapps::set(k, app))
                .map(|()| String::new()),
        ),
        ["-h" | "--help"] => print(Ok(format!("{USAGE}\n"))),
        _ => fail(USAGE),
    }
}

/// The palette called `name` (any case), for the theme commands.
fn palette(name: &str) -> Result<theme::Palette, String> {
    theme::find(name).ok_or_else(|| format!("no palette called {name} (see: pivos-settings theme list)"))
}

/// Prints the output of a command and succeeds, or prints its error and fails.
fn print(result: Result<String, String>) -> ExitCode {
    match result {
        Ok(text) => {
            print!("{text}");
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e),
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
