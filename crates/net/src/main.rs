//! Measures how fast the network is, so that Vstack itself never uses it:
//!
//!     vstack-net speed
//!
//! Only runs while a test does, and only sends zeros. It prints each result as a line, see `Step`. The other side is
//! Cloudflare's speed test, with the `curl` that every system brings.
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use vstack_logic::speed::Step;

const HOST: &str = "speed.cloudflare.com";
const PATIENCE: Duration = Duration::from_secs(4);
/// It says no for a while after several tests in a row.
const TOO_OFTEN: &str = "too many tests in a short time, try again later";
const PINGS: usize = 10;
/// One connection doesn't fill a fast network.
const DOWNLOADS: usize = 4;
/// The most that the server gives at once, about. It counts what is asked for, also what isn't loaded then.
const PART: u64 = 50_000_000;
const FIRST_PART: u64 = 1_000_000;
/// A whole test never loads more than this.
const MOST: u64 = 1_000_000_000;
/// Each connection starts slowly, so the beginning doesn't count.
const WARM_UP: Duration = Duration::from_millis(1500);
const DOWNLOAD: Duration = Duration::from_secs(8);
/// How long one upload should take, in seconds.
const UPLOAD: f64 = 3.0;
const UPLOADS: usize = 3;
/// With those that got no answer.
const UPLOAD_TRIES: usize = 7;
/// How long to wait for an answer, in seconds.
const UPLOAD_PATIENCE: u32 = 6;
const FIRST_UPLOAD: u64 = 250_000;
const LEAST_UPLOAD: u64 = 30_000;

/// Only the one of the system, whatever else is called like that.
fn curl(seconds: u32) -> Command {
    let mut command = if cfg!(windows) {
        let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        Command::new(PathBuf::from(system).join(r"System32\curl.exe"))
    } else {
        Command::new(Path::new("/usr/bin/curl"))
    };
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // no console window
    // The first line of arguments keeps out settings of the user, and everything that isn't encrypted.
    command
        .args(["--disable", "--proto", "=https", "--tlsv1.2"])
        .args(["--fail", "--silent", "--show-error", "--user-agent", "curl"])
        .args(["--connect-timeout", "8", "--max-time", &seconds.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

/// What `curl` printed, or why it failed.
fn finish(child: Child) -> Result<String, String> {
    let output = child.wait_with_output().map_err(|error| error.to_string())?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let reason = String::from_utf8_lossy(&output.stderr);
    if reason.contains("error: 429") {
        return Err(TOO_OFTEN.into());
    }
    let reason = reason.lines().last().unwrap_or("it failed").trim();
    // curl: (6) Could not resolve host: ...
    Err(reason.split_once(") ").map_or(reason, |(_, reason)| reason).to_string())
}

fn numbers(text: &str) -> Vec<f64> {
    text.split_whitespace().filter_map(|number| number.parse().ok()).collect()
}

/// The middle one, and how much one differs from the next on average.
fn latency(times: &[f64]) -> Option<(f64, f64)> {
    let mut sorted = times.to_vec();
    sorted.sort_by(f64::total_cmp);
    let middle = *sorted.get(sorted.len() / 2)?;
    let steps = times.windows(2).map(|pair| (pair[1] - pair[0]).abs());
    Some((middle, steps.sum::<f64>() / (times.len() - 1).max(1) as f64))
}

/// How long it takes to connect: that is one message to the server and one back, and no work for it.
fn ping() -> Result<(f64, f64), String> {
    let found = (HOST, 443).to_socket_addrs().map_err(|_| "there is no network".to_string())?;
    // The first one that answers. A computer may have an address of version 6 without a way out.
    let mut trouble = "the server has no address".to_string();
    let connect = |address: &SocketAddr| {
        let start = Instant::now();
        TcpStream::connect_timeout(address, PATIENCE).map(|_| start.elapsed().as_secs_f64() * 1000.0)
    };
    for address in found {
        match connect(&address) {
            Ok(_) => {
                let mut times = Vec::new();
                for _ in 0..PINGS {
                    times.extend(connect(&address).ok());
                    thread::sleep(Duration::from_millis(50));
                }
                return latency(&times)
                    .filter(|_| times.len() > PINGS / 2)
                    .ok_or("the network loses too much".into());
            }
            Err(error) => trouble = error.to_string(),
        }
    }
    Err(trouble)
}

/// Enough for the time that is left, and a bit more, because a connection gets faster at first.
fn next_part(part: u64, took: Duration, left: Duration) -> u64 {
    let speed = part as f64 / took.as_secs_f64().max(0.001);
    ((speed * left.as_secs_f64() * 1.5) as u64).clamp(FIRST_PART, PART)
}

fn download(tell: impl Fn(Step)) -> Result<(), String> {
    let (loaded, is_over) = (AtomicU64::new(0), AtomicBool::new(false));
    let load = || {
        let (start, mut part) = (Instant::now(), FIRST_PART);
        while !is_over.load(Ordering::Relaxed) && loaded.load(Ordering::Relaxed) < MOST {
            let began = Instant::now();
            let mut curl = curl(DOWNLOAD.as_secs() as u32 + 4);
            let mut child = curl
                .arg(format!("https://{HOST}/__down?bytes={part}"))
                .spawn()
                .map_err(|error| error.to_string())?;
            let mut output = child.stdout.take().ok_or("there is no output")?;
            let mut buffer = vec![0; 64 << 10];
            while let Ok(length @ 1..) = output.read(&mut buffer) {
                loaded.fetch_add(length as u64, Ordering::Relaxed);
                if is_over.load(Ordering::Relaxed) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Ok(());
                }
            }
            finish(child)?;
            part = next_part(part, began.elapsed(), DOWNLOAD.saturating_sub(start.elapsed()));
        }
        Ok(())
    };
    thread::scope(|scope| {
        let threads: Vec<_> = (0..DOWNLOADS).map(|_| scope.spawn(load)).collect();
        let start = Instant::now();
        let (mut since, mut before) = (start, 0);
        while start.elapsed() < DOWNLOAD && !threads.iter().all(|thread| thread.is_finished()) {
            thread::sleep(Duration::from_millis(250));
            if since == start && start.elapsed() >= WARM_UP {
                (since, before) = (Instant::now(), loaded.load(Ordering::Relaxed));
            } else {
                let bytes = loaded.load(Ordering::Relaxed) - before;
                tell(Step::Down(bytes as f64 / since.elapsed().as_secs_f64()));
            }
        }
        is_over.store(true, Ordering::Relaxed);
        let results: Vec<Result<(), String>> =
            threads.into_iter().map(|thread| thread.join().unwrap_or(Err("it crashed".into()))).collect();
        match results.into_iter().find_map(Result::err) {
            // The others alone would only show a part of the speed.
            Some(reason) if reason == TOO_OFTEN => Err(reason),
            // One of them may break if the others were enough.
            Some(reason) if loaded.load(Ordering::Relaxed) < 1_000_000 => Err(reason),
            _ => Ok(()),
        }
    })
}

/// The server answers once it has everything, so what still waits in this computer doesn't count. Sometimes it takes
/// long to answer, which only makes a result too low, so the best one is right. About one time in four it never
/// answers, so that isn't a reason to give up.
fn upload(tell: impl Fn(Step), try_once: impl Fn(u64) -> Result<f64, String>) -> Result<(), String> {
    let (mut size, mut best, mut answers) = (FIRST_UPLOAD, 0.0_f64, 0);
    let mut reason = String::new();
    for _ in 0..UPLOAD_TRIES {
        match try_once(size) {
            Ok(speed) => {
                best = best.max(speed);
                tell(Step::Up(best));
                size = ((best * UPLOAD) as u64).clamp(LEAST_UPLOAD, PART * 2);
                answers += 1;
                if answers == UPLOADS {
                    break;
                }
            }
            Err(error) if error == TOO_OFTEN => {
                reason = error;
                break;
            }
            // It may also be a slow network.
            Err(error) => {
                reason = error;
                if answers == 0 {
                    size = (size / 2).max(LEAST_UPLOAD);
                }
            }
        }
    }
    if answers > 0 { Ok(()) } else { Err(reason) }
}

fn upload_once(size: u64) -> Result<f64, String> {
    let mut curl = curl(UPLOAD_PATIENCE);
    curl.args(["--request", "POST", "--upload-file", "-"])
        .args(["--output", if cfg!(windows) { "NUL" } else { "/dev/null" }])
        .args(["--write-out", "%{time_pretransfer} %{time_total}"])
        .arg(format!("https://{HOST}/__up"))
        .stdin(Stdio::piped());
    let mut child = curl.spawn().map_err(|error| error.to_string())?;
    if let Some(mut input) = child.stdin.take() {
        // An error means that curl ended, and it tells why.
        let _ = io::copy(&mut io::repeat(0).take(size), &mut input);
    }
    let times = numbers(&finish(child)?);
    let [ready, end] = times[..] else { return Err("the upload can't be measured".into()) };
    Ok(size as f64 / (end - ready).max(0.001))
}

fn tell(step: Step) {
    // Nobody listens any more if this fails, and then nobody wants the rest.
    let line = serde_json::to_string(&step).unwrap_or_default();
    if writeln!(io::stdout(), "{line}").is_err() {
        std::process::exit(1);
    }
}

fn speed() -> Result<(), String> {
    let (time, jitter) = ping()?;
    tell(Step::Latency(time, jitter));
    download(tell)?;
    upload(tell, upload_once)
}

fn main() -> ExitCode {
    if std::env::args().skip(1).collect::<Vec<_>>() != ["speed"] {
        eprintln!("This is a part of Vstack, which starts it when it is needed.");
        return ExitCode::FAILURE;
    }
    match speed() {
        Ok(()) => tell(Step::Done),
        Err(reason) => tell(Step::Failed(reason)),
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latency_is_the_middle_of_all() {
        assert_eq!(latency(&[10.0, 90.0, 12.0]), Some((12.0, 79.0)));
        assert_eq!(latency(&[5.0]), Some((5.0, 0.0)));
        assert_eq!(latency(&[]), None);
        assert_eq!(numbers("0.001 0.045\n"), [0.001, 0.045]);
    }

    #[test]
    fn no_more_is_asked_for_than_fits() {
        let second = Duration::from_secs(1);
        assert_eq!(next_part(1_000_000, second, 6 * second), 9_000_000);
        assert_eq!(next_part(1_000_000, second, Duration::ZERO), FIRST_PART);
        assert_eq!(next_part(1_000_000, second / 100, 6 * second), PART);
    }

    #[test]
    fn an_upload_without_an_answer_is_tried_again() {
        let run = |answers: &[Result<f64, &str>]| {
            let (tried, heard) = (std::cell::RefCell::new(Vec::new()), std::cell::RefCell::new(Vec::new()));
            let result = upload(
                |step| heard.borrow_mut().push(step),
                |size| {
                    tried.borrow_mut().push(size);
                    answers[tried.borrow().len() - 1].map_err(str::to_string)
                },
            );
            (result, tried.into_inner(), heard.into_inner().len())
        };
        let lost = Err("Operation timed out");
        let (result, tried, heard) = run(&[lost, Ok(1e6), lost, Ok(2e6), Ok(1e6)]);
        assert_eq!((result, heard), (Ok(()), 3));
        assert_eq!(tried, [250_000, 125_000, 3_000_000, 3_000_000, 6_000_000]);
        assert_eq!(run(&[lost; UPLOAD_TRIES]).0, Err("Operation timed out".into()));
        // The server doesn't want more, so it isn't asked again.
        assert_eq!(run(&[Err(TOO_OFTEN)]).0, Err(TOO_OFTEN.into()));
    }
}
