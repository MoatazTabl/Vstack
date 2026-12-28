//! What came and went, the names the user gave to devices, and watching for that while the page is closed.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::{fs, thread};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use vstack_logic::tr;

use crate::{Mailbox, News, state, system};

/// The number of the scans that the watching asks for, which no scan of the page has.
const WATCH: u64 = u64::MAX;
const DAYS: u64 = 30;
const KEEP: usize = 1000;

#[derive(Clone, Deserialize, Serialize)]
struct Event {
    at: u64,
    /// "connected", "disconnected", "dropout" or "rate".
    what: String,
    name: String,
    #[serde(default)]
    from: String,
    #[serde(default)]
    to: String,
}

/// What is kept in the file.
#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Kept {
    watch: bool,
    names: BTreeMap<String, String>,
    events: Vec<Event>,
}

#[derive(Clone)]
struct Seen {
    name: String,
    rate: String,
    note: String,
    count: usize,
    drive: bool,
}

#[derive(Default)]
pub struct Devices {
    kept: Option<Kept>,
    /// What was there at the last scan. Without it nothing can be said to have come or gone.
    seen: Option<BTreeMap<String, Seen>>,
    gone_drives: BTreeSet<String>,
    displays: Vec<Value>,
    /// The last scan, to show it again after a change of names or events.
    last: Value,
    open: bool,
    /// The drives that are being ejected right now.
    ejecting: BTreeSet<String>,
    /// The drives that the user took out, which is no dropout.
    expected: BTreeSet<String>,
    /// Set to end the speed test that runs.
    test: Option<Arc<AtomicBool>>,
    /// How the last ejection went.
    notice: String,
    watching: Option<mpsc::Sender<()>>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn path() -> Option<PathBuf> {
    system().folders().state("devices.json")
}

/// Under which name of its own it is kept: not where it is plugged in, which can change.
fn identity(row: &Value) -> String {
    ["kind", "id", "name"].map(|key| row[key].as_str().unwrap_or_default()).join("|")
}

/// Where and what a device is, to see whether it came or went.
fn place(row: &Value) -> String {
    ["kind", "connection", "upstream", "name"].map(|key| row[key].as_str().unwrap_or_default()).join("|")
}

fn snapshot(rows: &[Value]) -> BTreeMap<String, Seen> {
    let mut found = BTreeMap::<String, Seen>::new();
    for row in rows {
        let text = |key: &str| row[key].as_str().unwrap_or_default();
        // Hubs and the parts of one device would repeat what the device itself says.
        if text("kind") == "usb" && row["plugged"] != true {
            continue;
        }
        let place = place(row);
        let count = found.get(&place).map_or(0, |seen| seen.count);
        found.insert(
            place,
            Seen {
                name: row["alias"].as_str().unwrap_or(text("name")).into(),
                rate: text("current").into(),
                note: text("note").into(),
                count: count + 1,
                drive: text("kind") == "storage",
            },
        );
    }
    found
}

impl Devices {
    fn kept(&mut self) -> &mut Kept {
        self.kept.get_or_insert_with(|| {
            path()
                .and_then(|file| fs::read_to_string(file).ok())
                .and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or_default()
        })
    }

    fn save(&mut self) {
        if let (Some(file), Ok(text)) = (path(), serde_json::to_string(self.kept()))
            && let Err(error) = state::write(&file, &text)
        {
            eprintln!("vstack: the list of devices could not be saved: {error}");
        }
    }

    /// The module was turned on.
    pub fn start(&mut self, news: &Mailbox) {
        if self.kept().watch && self.watching.is_none() {
            let news = news.clone();
            let (stop, stopped) = mpsc::channel();
            self.watching = Some(stop);
            thread::spawn(move || {
                let mut seen = String::new();
                loop {
                    let stamp = vstack_monitor::devices_stamp();
                    if stamp != seen {
                        seen = stamp;
                        news.send(News::Devices(WATCH, vstack_monitor::devices()));
                    }
                    if !matches!(
                        stopped.recv_timeout(Duration::from_secs(2)),
                        Err(mpsc::RecvTimeoutError::Timeout)
                    ) {
                        return;
                    }
                }
            });
        }
    }

    pub fn stop(&mut self) {
        self.stop_test();
        self.watching = None;
        self.seen = None;
        self.open = false;
    }

    /// The page asks for a scan, or is closed.
    pub fn look(&mut self, open: bool, displays: Vec<Value>) {
        self.open = open;
        if open {
            self.displays = displays;
        } else if self.watching.is_none() {
            // Whatever changes from now on happens unseen, so it can't get a time.
            self.seen = None;
            self.gone_drives.clear();
        }
        if !open {
            // Nothing is written to a drive while nobody sees it.
            self.stop_test();
            self.notice.clear();
        }
    }

    /// A scan is done. Returns what to show, if the page waits for it.
    pub fn hear(&mut self, number: u64, asked: u64, mut shown: Value) -> Option<Value> {
        // While the page is open it scans by itself, and an older scan of the watching must not undo that.
        let wanted = if number == WATCH { self.watching.is_some() && !self.open } else { number == asked };
        if !wanted {
            return None;
        }
        let modes = shown["modes"].take();
        if let Some(rows) = shown["rows"].as_array_mut() {
            rows.extend(self.displays.iter().map(|display| with_mode(display, &modes)));
            for row in rows.iter_mut() {
                row["key"] = identity(row).into();
            }
        }
        self.last = shown;
        self.name_rows();
        // A part of the system that didn't answer would look like devices that were pulled out.
        if self.last["partial"] != true {
            let rows = self.last["rows"].as_array().cloned().unwrap_or_default();
            let at = now();
            let (events, notices) = self.changes(snapshot(&rows), at);
            if !events.is_empty() {
                let kept = &mut self.kept().events;
                kept.extend(events);
                kept.retain(|event| event.at >= at.saturating_sub(DAYS * 86_400));
                kept.drain(..kept.len().saturating_sub(KEEP));
                self.save();
            }
            if self.watching.is_some() {
                for notice in notices {
                    system().notify(&notice);
                }
            }
        }
        (number != WATCH).then(|| self.shown())
    }

    fn name_rows(&mut self) {
        let names = self.kept().names.clone();
        for row in self.last["rows"].as_array_mut().into_iter().flatten() {
            let alias = row["key"].as_str().and_then(|key| names.get(key)).cloned();
            row["alias"] = alias.map_or(Value::Null, Value::from);
        }
    }

    fn shown(&mut self) -> Value {
        let mut shown = self.last.clone();
        shown["watching"] = self.watching.is_some().into();
        shown["ejecting"] = json!(self.ejecting);
        shown["notice"] = self.notice.clone().into();
        shown["events"] = json!(self.kept().events.iter().rev().collect::<Vec<_>>());
        shown
    }

    /// What changed since the last scan, and what to tell about: a drive that dropped out, and new problems.
    fn changes(&mut self, next: BTreeMap<String, Seen>, at: u64) -> (Vec<Event>, Vec<String>) {
        let Some(before) = self.seen.replace(next.clone()) else { return Default::default() };
        let mut events = Vec::new();
        let mut notices = Vec::new();
        let event = |what: &str, seen: &Seen| Event {
            at,
            what: what.into(),
            name: seen.name.clone(),
            from: String::new(),
            to: String::new(),
        };
        for (place, device) in &next {
            let old = before.get(place);
            if old.is_none_or(|old| device.count > old.count) {
                if device.drive && self.gone_drives.remove(place) {
                    events.push(event("dropout", device));
                    notices.push(tr!("%1 reconnected after a dropout", &device.name).to_string());
                } else {
                    events.push(event("connected", device));
                }
            } else if let Some(old) = old
                && !old.rate.is_empty()
                && !device.rate.is_empty()
                && old.rate != device.rate
            {
                events.push(Event {
                    from: old.rate.clone(),
                    to: device.rate.clone(),
                    ..event("rate", device)
                });
            }
            if !device.note.is_empty() && old.is_none_or(|old| old.note != device.note) {
                notices.push(format!("{}: {}", device.name, device.note));
            }
        }
        for (place, device) in &before {
            if next.get(place).map_or(0, |now| now.count) < device.count {
                if device.drive && !self.expected.remove(place) {
                    self.gone_drives.insert(place.clone());
                }
                events.push(event("disconnected", device));
            }
        }
        (events, notices)
    }

    /// Returns the name of the drive and what to show, if this is a drive of the list that isn't on its way out.
    pub fn ejecting(&mut self, id: &str) -> Option<(String, Value)> {
        let row = self.last["rows"].as_array()?.iter().find(|row| row["eject"] == id)?.clone();
        if id.is_empty() || !self.ejecting.insert(id.into()) {
            return None;
        }
        self.expected.insert(place(&row));
        self.notice.clear();
        let name = row["alias"].as_str().or(row["name"].as_str()).unwrap_or_default().into();
        Some((name, self.shown()))
    }

    pub fn ejected(&mut self, id: &str, done: bool, notice: String) -> Option<Value> {
        self.ejecting.remove(id);
        if !done {
            let row =
                self.last["rows"].as_array().and_then(|rows| rows.iter().find(|row| row["eject"] == id));
            if let Some(row) = row {
                self.expected.remove(&place(row));
            }
        }
        self.notice = notice;
        self.open.then(|| self.shown())
    }

    /// Returns what stops the test and what the link carries, if this is a drive of the list and no test runs.
    pub fn testing(&mut self, id: &str) -> Option<(Arc<AtomicBool>, f64)> {
        let row = self.last["rows"].as_array()?.iter().find(|row| row["eject"] == id)?;
        if id.is_empty() || self.test.is_some() || self.ejecting.contains(id) {
            return None;
        }
        let ceiling = row["diagnosis"]["ceiling"].as_f64().unwrap_or(0.0);
        let stop = Arc::new(AtomicBool::new(false));
        self.test = Some(stop.clone());
        Some((stop, ceiling))
    }

    pub fn stop_test(&mut self) {
        // It stays until the thread says that it ended, so no second one starts beside it.
        if let Some(stop) = &self.test {
            stop.store(true, Ordering::Relaxed);
        }
    }

    pub fn tested(&mut self) {
        self.test = None;
    }

    pub fn rename(&mut self, key: String, name: &str) -> Option<Value> {
        let name = name.trim();
        let names = &mut self.kept().names;
        if name.is_empty() {
            names.remove(&key);
        } else {
            names.insert(key, name.chars().take(60).collect());
        }
        self.save();
        self.name_rows();
        // Or what is pulled out next would be called by its old name.
        if self.seen.is_some() {
            self.seen = self.last["rows"].as_array().map(|rows| snapshot(rows));
        }
        self.open.then(|| self.shown())
    }

    pub fn watch(&mut self, on: bool, news: &Mailbox) -> Option<Value> {
        self.kept().watch = on;
        self.save();
        if on {
            self.start(news);
        } else {
            self.watching = None;
        }
        self.open.then(|| self.shown())
    }

    pub fn clear(&mut self) -> Option<Value> {
        self.kept().events.clear();
        self.save();
        self.open.then(|| self.shown())
    }
}

/// A screen that can refresh faster at its own resolution than it does now is a problem.
fn with_mode(display: &Value, modes: &Value) -> Value {
    let mut display = display.clone();
    let best = display["connection"].as_str().and_then(|connector| modes[connector].as_f64());
    let current = display["current"]
        .as_str()
        .and_then(|text| text.strip_suffix(" Hz"))
        .and_then(|text| text.parse::<f64>().ok());
    if let (Some(best), Some(current)) = (best, current) {
        display["maximum"] = format!("{best:.0} Hz").into();
        // 59.94 and 60 are the same to a screen.
        if current < best - 1.0 {
            display["issue"] = "slow".into();
            display["note"] =
                tr!("This screen can refresh faster. Choose it in the display settings.").to_string().into();
        }
    }
    display
}

#[test]
fn a_drive_that_leaves_and_comes_back_is_a_dropout() {
    let drive = json!({"kind": "storage", "name": "disk", "connection": "sda", "current": "6.0 Gbps"});
    let hub = json!({"kind": "usb", "name": "hub", "plugged": false});
    let there = snapshot(&[drive, hub]);
    assert_eq!(there.len(), 1);

    let mut devices = Devices::default();
    let mut what =
        |next| devices.changes(next, 100).0.into_iter().map(|event| event.what).collect::<Vec<_>>();
    // The first scan has nothing to compare with.
    assert!(what(there.clone()).is_empty());
    assert_eq!(what(BTreeMap::new()), ["disconnected"]);
    assert_eq!(what(there.clone()), ["dropout"]);
    assert!(what(there).is_empty());
}

#[test]
fn a_screen_below_its_refresh_rate_is_a_problem() {
    let display = json!({"connection": "DP-1", "current": "60 Hz"});
    assert_eq!(with_mode(&display, &json!({"DP-1": 60.0}))["note"], Value::Null);
    assert_eq!(with_mode(&display, &json!({}))["maximum"], Value::Null);
}
