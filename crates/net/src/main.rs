//! Everything that Vstack does with the network, so that Vstack itself never uses it:
//!
//!     vstack-net speed           measures how fast the internet is
//!     vstack-net share [SOCKET]  sends to other devices in the local network and receives from them, as LocalSend does
//!
//! It only runs while one of these is needed.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod share;
mod speed;

use std::process::ExitCode;

fn main() -> ExitCode {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    match (arguments.first().and_then(|what| what.to_str()), arguments.get(1)) {
        (Some("speed"), None) => speed::run(),
        (Some("share"), socket) => share::run(socket.map(AsRef::as_ref)),
        _ => {
            eprintln!("This is a part of Vstack, which starts it.");
            ExitCode::FAILURE
        }
    }
}
