//! The network module. While it is on, it counts what is used and saves that for each day. Often enough to show a
//! speed only while its page is visible.

use crate::tr;
use std::io::{self, BufRead, BufReader};
use std::path::PathBuf;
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
use vstack_logic::usage::{Limits, Usage};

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
    /// A limited source for per-app counters, where it can change while the module runs.
    fn app_traffic(&self) -> Option<&'static str> {
        None
    }
    /// The user wants to see the apps, where the system only tells that with a permission.
    fn show_apps(&mut self) {}
}

enum Ask {
    /// Send speeds with this number, or none.
    Speeds(Option<u64>),
    /// Send what was used in this many days, or only on this one of them, with the graph of all or of an app.
    Usage(i64, Option<i64>, Option<String>),
    /// When to warn.
    Limits(Limits),
    /// Save everything as a table.
    Table,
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
    pub fn new(mailbox: Mailbox, limits: Limits) -> Self {
        let (asks, asked) = mpsc::channel();
        let news = mailbox.clone();
        thread::spawn(move || measure(&news, &asked, limits));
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

    pub fn show_usage(&self, days: i64, day: Option<i64>, app: Option<String>) {
        self.ask(Ask::Usage(days.clamp(1, 366), day, app));
    }

    pub fn limit(&self, limits: Limits) {
        self.ask(Ask::Limits(limits));
    }

    pub fn save_table(&self) {
        self.ask(Ask::Table);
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

fn measure(news: &Mailbox, asked: &Receiver<Ask>, mut limits: Limits) {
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
            let today = ui::today();
            if usage.add(today, &reading) {
                is_new = true;
                let (_, _, day) = date(today);
                for text in usage.warn(limits, today, today - i64::from(day) + 1) {
                    system().notify(&text);
                }
            }
            if let Some((number, speeds)) = &mut shown
                && let Some(mut speeds) = speeds.add(reading)
            {
                if let Some(source) = meter.app_traffic() {
                    speeds["appTraffic"] = source.into();
                }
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
                Ok(Ask::Usage(days, day, app)) => {
                    news.send(News::Usage(usage.show(ui::today(), days, day, app.as_deref())));
                }
                Ok(Ask::Limits(new)) => limits = new,
                Ok(Ask::Table) => save_table(&usage),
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

/// The year, month and day of the number of a day, which are those of the Julian calendar of astronomers.
fn date(number: i64) -> (i64, u32, u32) {
    // See "Julian day" in the Explanatory Supplement to the Astronomical Almanac.
    let mut l = number + 68569;
    let n = 4 * l / 146_097;
    l -= (146_097 * n + 3) / 4;
    let i = 4000 * (l + 1) / 1_461_001;
    l = l - 1461 * i / 4 + 31;
    let j = 80 * l / 2447;
    let day = l - 2447 * j / 80;
    l = j / 11;
    (100 * (n - 49) + i + l, (j + 2 - 12 * l) as u32, day as u32)
}

/// As a file for other programs, beside what the user downloads.
fn save_table(usage: &Usage) {
    let written = |number| {
        let (year, month, day) = date(number);
        format!("{year}-{month:02}-{day:02}")
    };
    let saved =
        system().folders().downloads.as_ref().ok_or("there is no folder for it".to_string()).and_then(
            |folder| {
                let name = format!("vstack-network-{}.csv", written(ui::today()));
                let file = folder.join(name);
                std::fs::create_dir_all(folder)
                    .and_then(|()| std::fs::write(&file, usage.table(written)))
                    .map(|()| file)
                    .map_err(|error| error.to_string())
            },
        );
    system().notify(&match saved {
        Ok(file) => tr!("Saved as %1", file.display()),
        Err(error) => tr!("The network use could not be saved: %1", error),
    });
}

/// `vstack-net`, which is beside our own program.
pub fn helper() -> io::Result<Command> {
    let name = format!("vstack-net{}", std::env::consts::EXE_SUFFIX);
    #[allow(unused_mut)]
    let mut command = Command::new(std::env::current_exe()?.with_file_name(name));
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // no console window
    Ok(command)
}

/// Test the speed with that. Every line it prints goes to `hear`, until that returns false.
pub fn run_tester(hear: &mut dyn FnMut(&str) -> bool) -> Result<(), String> {
    let start = || helper()?.arg("speed").stdin(Stdio::null()).stdout(Stdio::piped()).spawn();
    let mut child = start().map_err(|error| format!("the test can't be started: {error}"))?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_have_dates() {
        assert_eq!(date(2_440_588), (1970, 1, 1));
        assert_eq!(date(2_460_370), (2024, 2, 29));
        assert_eq!(date(2_461_401), (2026, 12, 26));
    }
}
