//! The network module. While it is on, it counts what is used and saves that for each day. Often enough to show a
//! speed only while its page is visible.

use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::Value;
use vstack_logic::speed::{Step, Test};
use vstack_logic::state;
use vstack_logic::traffic::{Reading, Speeds};
use vstack_logic::usage::Usage;

use crate::{Mailbox, News, lock, system, ui};

/// While its page is visible.
const EVERY: Duration = Duration::from_secs(1);
/// While it isn't. What a connection carried between the last look and its end counts for no app.
const SELDOM: Duration = Duration::from_secs(3);
/// More than this is never lost.
const SAVE: Duration = Duration::from_secs(60);

/// Counts bytes until it is dropped.
pub trait Meter {
    fn read(&mut self) -> Option<Reading>;
    /// The user wants to see the apps, where the system only tells that with a permission.
    fn show_apps(&mut self) {}
}

enum Ask {
    /// Send speeds with this number, or none.
    Speeds(Option<u64>),
    /// Send what was used in this many days.
    Usage(i64),
    Apps,
    Clear,
}

pub struct Network {
    mailbox: Mailbox,
    /// Tells the speeds of now from those that were still on their way.
    number: u64,
    is_visible: bool,
    /// The thread ends without this.
    asks: Sender<Ask>,
    test: Test,
    /// Whether the test that runs should end.
    cancelled: Arc<AtomicBool>,
}

impl Network {
    pub fn new(mailbox: Mailbox) -> Self {
        let (asks, asked) = mpsc::channel();
        let news = mailbox.clone();
        thread::spawn(move || measure(&news, &asked));
        let kept = file("speed-test.json").and_then(|file| std::fs::read_to_string(file).ok());
        let test = kept.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
        Self { mailbox, number: 0, is_visible: false, asks, test, cancelled: Arc::default() }
    }

    fn ask(&self, ask: Ask) {
        let _ = self.asks.send(ask); // the thread only ends early if there is nothing to measure with
    }

    pub fn show(&mut self, visible: bool) {
        if visible != self.is_visible {
            self.is_visible = visible;
            self.number += 1;
            self.ask(Ask::Speeds(visible.then_some(self.number)));
        }
    }

    pub fn show_apps(&self) {
        self.ask(Ask::Apps);
    }

    pub fn show_usage(&self, days: i64) {
        self.ask(Ask::Usage(days.clamp(1, 366)));
    }

    pub fn clear(&self) {
        self.ask(Ask::Clear);
    }

    /// Whether these speeds are of now.
    pub fn is_current(&self, number: u64) -> bool {
        self.is_visible && number == self.number
    }

    /// Start a speed test, or end the one that runs.
    pub fn test(&mut self, start: bool) {
        if start == self.test.is_running() {
            return;
        }
        self.cancelled.store(true, Ordering::Relaxed);
        if !start {
            self.test = Test::default();
            return;
        }
        self.test = Test::start();
        self.cancelled = Arc::default();
        let (news, cancelled) = (self.mailbox.clone(), self.cancelled.clone());
        thread::spawn(move || {
            let mut is_over = false;
            let result = system().test_speed(&mut |line| {
                let step = serde_json::from_str(line).unwrap_or_else(|_| Step::Failed(line.into()));
                is_over = matches!(step, Step::Done | Step::Failed(_));
                let goes_on = !cancelled.load(Ordering::Relaxed);
                if goes_on {
                    news.send(News::SpeedTest(cancelled.clone(), step));
                }
                goes_on && !is_over
            });
            if !is_over && !cancelled.load(Ordering::Relaxed) {
                let reason = result.err().unwrap_or_else(|| "it ended too early".into());
                news.send(News::SpeedTest(cancelled, Step::Failed(reason)));
            }
        });
    }

    pub fn hear(&mut self, test: &Arc<AtomicBool>, step: Step) {
        if !Arc::ptr_eq(test, &self.cancelled) || !self.test.is_running() {
            return; // from one that was cancelled
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        if self.test.hear(step, now) {
            save("speed-test.json", &serde_json::to_string(&self.test).unwrap_or_default());
        }
    }

    pub fn shown_test(&self) -> Value {
        self.test.show()
    }
}

impl Drop for Network {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

fn file(name: &str) -> Option<PathBuf> {
    system().folders().state(name)
}

fn save(name: &str, text: &str) {
    if let Some(Err(error)) = file(name).map(|file| state::write(&file, text)) {
        eprintln!("vstack: {name} can't be saved: {error}");
    }
}

fn measure(news: &Mailbox, asked: &Receiver<Ask>) {
    // If the module is turned on again quickly, the last thread may still have to save.
    static ONLY: Mutex<()> = Mutex::new(());
    let _only = lock(&ONLY);
    let Some(mut meter) = system().meter() else { return };
    let kept = file("usage.json").and_then(|file| std::fs::read_to_string(file).ok()).unwrap_or_default();
    let mut usage = Usage::read(&kept);
    let (mut is_new, mut saved) = (false, Instant::now());
    let mut shown: Option<(u64, Speeds)> = None;
    loop {
        if let Some(reading) = meter.read() {
            is_new |= usage.add(ui::today(), &reading);
            if let Some((number, speeds)) = &mut shown
                && let Some(speeds) = speeds.add(reading)
            {
                news.send(News::Traffic(*number, speeds));
            }
        }
        if is_new && saved.elapsed() >= SAVE {
            save("usage.json", &usage.text());
            (is_new, saved) = (false, Instant::now());
        }
        let next = Instant::now() + if shown.is_some() { EVERY } else { SELDOM };
        loop {
            match asked.recv_timeout(next.saturating_duration_since(Instant::now())) {
                Ok(Ask::Speeds(number)) => {
                    shown = number.map(|number| (number, Speeds::default()));
                    break;
                }
                Ok(Ask::Usage(days)) => news.send(News::Usage(usage.show(ui::today(), days))),
                Ok(Ask::Apps) => {
                    meter.show_apps();
                    break;
                }
                Ok(Ask::Clear) => {
                    usage.clear();
                    save("usage.json", "");
                    is_new = false;
                }
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => {
                    if is_new {
                        save("usage.json", &usage.text());
                    }
                    return;
                }
            }
        }
    }
}

/// `vstack-net`, which is beside our own program.
pub fn tester() -> io::Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name(format!("vstack-net{}", std::env::consts::EXE_SUFFIX)))
}

/// Run that. Every line it prints goes to `hear`, until that returns false.
pub fn run_tester(program: &Path, hear: &mut dyn FnMut(&str) -> bool) -> Result<(), String> {
    let mut command = Command::new(program);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // no console window
    command.arg("speed").stdin(Stdio::null()).stdout(Stdio::piped());
    let mut child = command.spawn().map_err(|error| format!("the test can't be started: {error}"))?;
    if let Some(output) = child.stdout.take() {
        for line in BufReader::new(output).lines() {
            if !line.is_ok_and(|line| hear(&line)) {
                break;
            }
        }
    }
    let _ = child.kill();
    child.wait().map(drop).map_err(|error| error.to_string())
}
