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
const REFUSED: &str = "Cloudflare refused the speed-test request (HTTP 403)";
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
/// How often it is looked how much came.
const LOOK: Duration = Duration::from_millis(250);
/// Less than this part of the usual speed, for so many looks one after the other, is no speed but a pause.
const STALL: f64 = 0.05;
const STALL_LOOKS: usize = 4;
/// How much longer the download may take because of pauses.
const MORE: Duration = Duration::from_secs(4);
/// A connection that broke is made again, but not forever.
const LOAD_TRIES: usize = 3;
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
    if reason.contains("error: 403") {
        return Err(REFUSED.into());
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
fn ping() -> Result<(SocketAddr, f64, f64), String> {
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
                    .map(|(time, jitter)| (address, time, jitter))
                    .ok_or("the network loses too much".into());
            }
            Err(error) => trouble = error.to_string(),
        }
    }
    Err(trouble)
}

/// Do something that keeps the network busy, and tell how long an answer takes meanwhile. That is what makes calls and
/// games slow while something loads.
fn while_busy<T>(address: SocketAddr, tell: impl Fn(Step), work: impl FnOnce() -> T) -> T {
    const PATIENCE: Duration = Duration::from_millis(1500);
    let is_over = AtomicBool::new(false);
    thread::scope(|scope| {
        let asking = scope.spawn(|| {
            let mut times = Vec::new();
            thread::sleep(WARM_UP);
            while !is_over.load(Ordering::Relaxed) {
                let start = Instant::now();
                // No answer in that time counts as that time.
                let _ = TcpStream::connect_timeout(&address, PATIENCE);
                times.push(start.elapsed().as_secs_f64() * 1000.0);
                thread::sleep(LOOK);
            }
            times
        });
        let result = work();
        is_over.store(true, Ordering::Relaxed);
        if let Some((time, _)) =
            asking.join().ok().filter(|times| times.len() > 2).and_then(|times| latency(&times))
        {
            tell(Step::Loaded(time));
        }
        result
    })
}

/// The speed in bytes per second, and for how many seconds nothing came. Gets what came between two looks, with the
/// seconds between them.
fn steady(looks: &[(u64, f64)]) -> (f64, f64) {
    let speed = |(bytes, seconds): &(u64, f64)| *bytes as f64 / seconds.max(0.001);
    let mut speeds: Vec<f64> = looks.iter().map(speed).collect();
    speeds.sort_by(f64::total_cmp);
    // Not the middle one: that would be a pause if there were many.
    let usual = speeds.get(speeds.len() * 3 / 4).copied().unwrap_or_default();
    let (mut bytes, mut seconds, mut stalled) = (0, 0.0, 0.0);
    for part in looks.chunk_by(|a, b| (speed(a) < usual * STALL) == (speed(b) < usual * STALL)) {
        let time: f64 = part.iter().map(|(_, seconds)| seconds).sum();
        if part.len() >= STALL_LOOKS && speed(&part[0]) < usual * STALL {
            stalled += time;
        } else {
            seconds += time;
            bytes += part.iter().map(|(bytes, _)| bytes).sum::<u64>();
        }
    }
    (bytes as f64 / f64::max(seconds, 0.001), stalled)
}

/// Enough for the time that is left, and a bit more, because a connection gets faster at first.
fn next_part(part: u64, took: Duration, left: Duration) -> u64 {
    let speed = part as f64 / took.as_secs_f64().max(0.001);
    ((speed * left.as_secs_f64() * 1.5) as u64).clamp(FIRST_PART, PART)
}

fn retry_part(part: u64, tries: usize, reason: &str) -> Option<u64> {
    if tries >= LOAD_TRIES {
        return None;
    }
    match reason {
        TOO_OFTEN => None,
        REFUSED if part == FIRST_PART => None,
        REFUSED if tries == LOAD_TRIES - 1 => Some(FIRST_PART),
        REFUSED => Some((part / 2 / FIRST_PART * FIRST_PART).max(FIRST_PART)),
        _ => Some(part),
    }
}

fn download(tell: impl Fn(Step)) -> Result<(), String> {
    let (loaded, is_over) = (AtomicU64::new(0), AtomicBool::new(false));
    let load = || {
        let (start, mut part, mut tries) = (Instant::now(), FIRST_PART, 0);
        let mut limit = PART;
        while !is_over.load(Ordering::Relaxed) && loaded.load(Ordering::Relaxed) < MOST {
            let began = Instant::now();
            let mut curl = curl((DOWNLOAD + MORE).as_secs() as u32 + 4);
            let mut child = curl
                // One where nothing comes any more is given up.
                .args(["--speed-limit", "1000", "--speed-time", "2"])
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
            if let Err(reason) = finish(child) {
                tries += 1;
                let Some(retry) = retry_part(part, tries, &reason) else {
                    return Err(reason);
                };
                if reason == REFUSED {
                    // Keep this worker below the size the server just declined.
                    limit = retry;
                }
                part = retry;
                continue;
            }
            part = next_part(part, began.elapsed(), DOWNLOAD.saturating_sub(start.elapsed())).min(limit);
        }
        Ok(())
    };
    thread::scope(|scope| {
        let threads: Vec<_> = (0..DOWNLOADS).map(|_| scope.spawn(load)).collect();
        let start = Instant::now();
        let (mut looks, mut stalled) = (Vec::new(), 0.0);
        let (mut last, mut before) = (start, 0);
        let needed = |stalled: f64| DOWNLOAD + Duration::from_secs_f64(stalled).min(MORE);
        while start.elapsed() < needed(stalled) && !threads.iter().all(|thread| thread.is_finished()) {
            thread::sleep(LOOK);
            let (now, bytes) = (Instant::now(), loaded.load(Ordering::Relaxed));
            if start.elapsed() >= WARM_UP {
                looks.push((bytes - before, (now - last).as_secs_f64()));
                let speed;
                (speed, stalled) = steady(&looks);
                tell(Step::Down(speed));
            } else {
                tell(Step::Down(bytes as f64 / start.elapsed().as_secs_f64()));
            }
            (last, before) = (now, bytes);
        }
        if stalled > 0.0 {
            tell(Step::Stalled(stalled));
        }
        let is_complete = start.elapsed() >= DOWNLOAD || loaded.load(Ordering::Relaxed) >= MOST;
        is_over.store(true, Ordering::Relaxed);
        let results: Vec<Result<(), String>> =
            threads.into_iter().map(|thread| thread.join().unwrap_or(Err("it crashed".into()))).collect();
        judge(results, is_complete && loaded.load(Ordering::Relaxed) >= 1_000_000)
    })
}

/// Whether what the connections loaded together tells the speed.
fn judge(results: Vec<Result<(), String>>, is_complete: bool) -> Result<(), String> {
    let reasons: Vec<String> = results.into_iter().filter_map(Result::err).collect();
    // The others alone would only show a part of the speed.
    if reasons.iter().any(|reason| reason == TOO_OFTEN) {
        return Err(TOO_OFTEN.into());
    }
    match reasons.into_iter().next() {
        // All of them ended early, so it was only measured while they were still getting faster.
        Some(reason) if !is_complete => Err(reason),
        // One of them may break if the others went on.
        _ => Ok(()),
    }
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
    let (address, time, jitter) = ping()?;
    tell(Step::Latency(time, jitter));
    while_busy(address, tell, || download(tell))?;
    while_busy(address, tell, || upload(tell, upload_once))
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
    fn a_refused_download_retries_with_less_data() {
        let smaller = retry_part(18_288_729, 1, REFUSED).unwrap();
        assert_eq!(smaller, 9_000_000);
        assert_eq!(retry_part(smaller, 2, REFUSED), Some(FIRST_PART));
        assert_eq!(retry_part(FIRST_PART, 3, REFUSED), None);
        assert_eq!(retry_part(PART, 3, REFUSED), None);
        assert_eq!(retry_part(PART, 1, TOO_OFTEN), None);
        assert_eq!(retry_part(PART, 1, "connection reset"), Some(PART));
        assert_eq!(retry_part(PART, 3, "connection reset"), None);
    }

    #[test]
    fn a_pause_is_no_speed() {
        let look = |bytes| (bytes, 0.25);
        let even = vec![look(1000); 20];
        assert_eq!(steady(&even), (4000.0, 0.0));
        // Two seconds without anything, and one slow look that counts.
        let paused = [vec![look(1000); 12], vec![look(0); 8], vec![look(1000); 11], vec![look(0)]].concat();
        let (speed, stalled) = steady(&paused);
        assert!((speed - 3833.3).abs() < 1.0 && (stalled - 2.0).abs() < 0.01, "{speed} {stalled}");
        assert_eq!(steady(&[]).1, 0.0);
        assert_eq!(steady(&[look(0); 9]), (0.0, 0.0), "nothing at all is no pause");
    }

    #[test]
    fn a_download_that_ends_early_is_no_result() {
        let broken = || Err("the connection was reset".to_string());
        assert_eq!(judge(vec![Ok(()), broken()], true), Ok(()));
        assert_eq!(judge(vec![broken(), broken()], false), broken());
        assert_eq!(judge(vec![broken(), Err(TOO_OFTEN.into())], true), Err(TOO_OFTEN.into()));
        assert_eq!(judge(vec![Ok(()); 4], true), Ok(()));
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
