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

mod audio;
mod diag;
mod displays;
mod labwc;
mod locale;
mod net;
mod pages;
mod search;
mod sysinfo;
mod ui;
mod xkb;
mod xprimary;

use std::process::ExitCode;

const USAGE: &str = "usage: pivos-settings [--page NAME | displays list | displays apply | diag | about]";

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
        ["displays", "apply"] => match displays::apply_saved() {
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
        ["-h" | "--help"] => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        _ => fail(USAGE),
    }
}

fn fail(msg: &str) -> ExitCode {
    eprintln!("pivos-settings: {msg}");
    ExitCode::FAILURE
}
