//! See lib.rs.
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::process::ExitCode;

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match &arguments[..] {
        [word] if word == "saved" => run(None),
        [number] if let Some(pipe) = vstack_traffic::pipe(number) => run(Some(pipe)),
        _ => {
            eprintln!("This is a part of Vstack, which starts it when it is needed.");
            ExitCode::FAILURE
        }
    }
}

#[cfg(windows)]
fn run(pipe: Option<String>) -> ExitCode {
    let pipe = match pipe {
        Some(pipe) => {
            // If that fails, Windows only asks again the next time.
            let _ = vstack_traffic::remember();
            pipe
        }
        None => match vstack_traffic::saved_pipe() {
            Ok(pipe) => pipe,
            Err(_) => return ExitCode::FAILURE,
        },
    };
    // An error means that Vstack ended, or doesn't want to know any more.
    let _ = vstack_traffic::answer_questions(&pipe);
    ExitCode::SUCCESS
}

#[cfg(not(windows))]
fn run(_: Option<String>) -> ExitCode {
    eprintln!("Only Windows needs this.");
    ExitCode::FAILURE
}
