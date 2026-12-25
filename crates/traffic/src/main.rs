//! See lib.rs.
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::process::ExitCode;

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let pipe = match &arguments[..] {
        [number] => vstack_traffic::pipe(number),
        _ => None,
    };
    let Some(pipe) = pipe else {
        eprintln!("This is a part of Vstack, which starts it when it is needed.");
        return ExitCode::FAILURE;
    };
    run(&pipe)
}

#[cfg(windows)]
fn run(pipe: &str) -> ExitCode {
    // An error means that Vstack ended, or doesn't want to know any more.
    let _ = vstack_traffic::answer_questions(pipe);
    ExitCode::SUCCESS
}

#[cfg(not(windows))]
fn run(_: &str) -> ExitCode {
    eprintln!("Only Windows needs this.");
    ExitCode::FAILURE
}
