//! Looks for updates, gets them and installs them, so that Vstack itself never uses the network:
//!
//!     vstack-update look <folder of the history>
//!     vstack-update fetch <folder of the history>
//!     vstack-update install <folder of the history> <folder of the program>
//!
//! The first two print the new version, or nothing if there is none. The last one waits until its input ends.
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::io;
use std::path::Path;
use std::process::ExitCode;

use vstack_update::{Source, Version, Waiting, fetch, install, look};

fn run(arguments: &[String]) -> Result<Option<Version>, String> {
    let current: Version = env!("CARGO_PKG_VERSION").parse()?;
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let (what, folder) = match arguments[..] {
        [what, folder, ..] => (what, Waiting::new(Path::new(folder))),
        _ => return Err("this is a part of Vstack, which starts it when it is needed".into()),
    };
    match (what, &arguments[2..]) {
        ("install", [target]) => {
            // We are of the new version already.
            install(&folder, current, Path::new(target), io::stdin()).map(|()| None)
        }
        ("look" | "fetch", []) if vstack_update::is_on() => {
            let source = Source::default();
            let Some((version, program)) = look(&source, &folder, current)? else { return Ok(None) };
            if what == "fetch" && folder.ready(current) != Some(version) {
                fetch(&source, &folder, version, &program)?;
            }
            Ok(Some(version))
        }
        _ => Err("that can't be done".into()),
    }
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match run(&arguments) {
        Ok(version) => {
            if let Some(version) = version {
                println!("{version}");
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
