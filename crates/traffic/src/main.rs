//! See lib.rs.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(target_os = "linux")]
use std::io::ErrorKind;
use std::process::ExitCode;

#[cfg(not(target_os = "linux"))]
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

#[cfg(not(any(windows, target_os = "linux")))]
fn run(_: Option<String>) -> ExitCode {
    eprintln!("Only Windows and Linux need this.");
    ExitCode::FAILURE
}

/// For systemd, which gives us the connection as our input. See `packaging/vstack-traffic@.service`.
#[cfg(target_os = "linux")]
fn main() -> ExitCode {
    use std::os::fd::AsFd;
    use std::os::unix::net::UnixStream;

    let result =
        std::io::stdin().as_fd().try_clone_to_owned().map(UnixStream::from).and_then(|mut stream| {
            let asking = asking(&stream)?;
            let mut counter = vstack_traffic::Counter::start()?;
            vstack_traffic::answer(&mut stream, asking.into(), || counter.take())
        });
    match result {
        // Vstack ended, or doesn't want to know any more.
        Err(error) if !matches!(error.kind(), ErrorKind::UnexpectedEof | ErrorKind::BrokenPipe) => {
            eprintln!("vstack-traffic: {error}");
            ExitCode::FAILURE
        }
        _ => ExitCode::SUCCESS,
    }
}

/// The user on the other side.
#[cfg(target_os = "linux")]
fn asking(stream: &std::os::unix::net::UnixStream) -> std::io::Result<u32> {
    use std::os::fd::AsRawFd;

    let mut about = libc::ucred { pid: 0, uid: 0, gid: 0 };
    let mut length = size_of_val(&about) as libc::socklen_t;
    // SAFETY: no more is written than there is room for.
    let result = unsafe {
        let to = (&raw mut about).cast();
        libc::getsockopt(stream.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, to, &mut length)
    };
    if result == 0 { Ok(about.uid) } else { Err(std::io::Error::last_os_error()) }
}
