//! Optional, local resource history. Stores a small list of the busiest programs, not their commands.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::{fs, thread};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use vstack_monitor::{Monitor, Program};

use crate::{lock, state, system};

const EVERY: Duration = Duration::from_secs(60);
const DAYS: u64 = 3;
const KEEP: usize = DAYS as usize * 24 * 60;
const TOP: usize = 8;
/// After so many samples the file is written anew, without those that are too old. Until then each only adds a line,
/// because the whole file is some megabytes.
const TIDY: usize = 24 * 60;

#[derive(Serialize, Deserialize)]
struct Sample {
    at: u64,
    cpu: Vec<(String, f64)>,
    memory: Vec<(String, f64)>,
    disk: Vec<(String, f64)>,
    #[serde(default)]
    network: Vec<(String, f64)>,
}

impl Sample {
    fn from_programs(at: u64, programs: &[Program]) -> Self {
        fn top(programs: &[Program], measure: impl Fn(&Program) -> f64) -> Vec<(String, f64)> {
            let mut values: Vec<_> = programs
                .iter()
                .filter_map(|program| {
                    let value = measure(program);
                    (value.is_finite() && value > 0.0).then_some((&program.name, value))
                })
                .collect();
            values.sort_unstable_by(|a, b| b.1.total_cmp(&a.1));
            values.into_iter().take(TOP).map(|(name, value)| (name.clone(), value)).collect()
        }
        Self {
            at,
            cpu: top(programs, |program| f64::from(program.processor)),
            memory: top(programs, |program| program.memory as f64),
            disk: top(programs, |program| program.read + program.written),
            network: Vec::new(),
        }
    }
}

type Log = Arc<Mutex<Vec<Sample>>>;
type Network = Arc<Mutex<Vec<(String, f64)>>>;

#[derive(Default)]
pub struct Resources {
    log: Option<Log>,
    running: Option<mpsc::Sender<()>>,
    network: Network,
}

impl Resources {
    pub fn is_recording(&self) -> bool {
        self.running.is_some()
    }

    pub fn traffic(&self, traffic: Option<&Value>) {
        if !self.is_recording() {
            return;
        }
        let mut by_app = HashMap::new();
        for app in traffic.and_then(|traffic| traffic["apps"].as_array()).into_iter().flatten() {
            let (Some(name), Some(down), Some(up)) =
                (app["name"].as_str(), app["bytes"][0].as_f64(), app["bytes"][1].as_f64())
            else {
                continue;
            };
            if down + up > 0.0 {
                *by_app.entry(name.to_string()).or_insert(0.0) += down + up;
            }
        }
        let mut rows: Vec<_> = by_app.into_iter().collect();
        rows.sort_unstable_by(|a, b| b.1.total_cmp(&a.1));
        rows.truncate(TOP);
        *lock(&self.network) = rows;
    }

    fn log(&mut self) -> &Log {
        self.log.get_or_insert_with(|| {
            let mut samples: Vec<Sample> = path()
                .and_then(|file| fs::read_to_string(file).ok())
                .map(|text| read(&text))
                .unwrap_or_default();
            prune(&mut samples, now());
            Arc::new(Mutex::new(samples))
        })
    }

    pub fn record(&mut self, record: bool) {
        if !record {
            self.running = None;
            lock(&self.network).clear();
        } else if self.running.is_none() {
            let log = self.log().clone();
            let network = self.network.clone();
            let (stop, stopped) = mpsc::channel();
            self.running = Some(stop);
            thread::spawn(move || {
                let mut monitor = Monitor::new(system().identify());
                monitor.read();
                let mut wait = Duration::from_secs(1);
                let mut added = TIDY; // tidy at once
                while matches!(stopped.recv_timeout(wait), Err(mpsc::RecvTimeoutError::Timeout)) {
                    let mut sample = Sample::from_programs(now(), &monitor.read().programs);
                    sample.network = lock(&network).clone();
                    let mut log = lock(&log);
                    if !matches!(stopped.try_recv(), Err(mpsc::TryRecvError::Empty)) {
                        return;
                    }
                    let at = sample.at;
                    log.push(sample);
                    prune(&mut log, at);
                    if let Some(file) = path() {
                        let saved = if added >= TIDY {
                            state::write(&file, &lines(&log))
                        } else {
                            state::append(&file, lines(&log[log.len() - 1..]).trim_end())
                        };
                        match saved {
                            Ok(()) => added = if added >= TIDY { 0 } else { added + 1 },
                            Err(error) => {
                                added = TIDY; // there may be half a line now
                                eprintln!("vstack: the resource history could not be saved: {error}");
                            }
                        }
                    }
                    wait = EVERY;
                }
            });
        }
    }

    pub fn show(&mut self, at: Option<u64>, clear: bool) -> Value {
        let recording = self.running.is_some();
        let mut log = lock(self.log());
        if clear {
            if let Some(file) = path()
                && let Err(error) = fs::remove_file(&file)
                && error.kind() != std::io::ErrorKind::NotFound
            {
                return json!({"error": error.to_string()});
            }
            log.clear();
        }
        prune(&mut log, now());
        let chosen = at.and_then(|at| log.iter().find(|sample| sample.at == at)).or_else(|| log.last());
        json!({
            "recording": recording,
            "times": log.iter().rev().map(|sample| sample.at).collect::<Vec<_>>(),
            "sample": chosen,
        })
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn path() -> Option<PathBuf> {
    system().folders().state("resource-history.json")
}

/// A line for each sample. What can't be read, such as half a line, is left out.
fn read(text: &str) -> Vec<Sample> {
    // One list of all, as it was at first.
    serde_json::from_str(text)
        .unwrap_or_else(|_| text.lines().filter_map(|line| serde_json::from_str(line).ok()).collect())
}

fn lines(samples: &[Sample]) -> String {
    samples.iter().filter_map(|sample| Some(serde_json::to_string(sample).ok()? + "\n")).collect()
}

fn prune(log: &mut Vec<Sample>, now: u64) {
    log.retain(|sample| sample.at >= now.saturating_sub(DAYS * 86_400) && sample.at <= now);
    log.drain(..log.len().saturating_sub(KEEP));
}

#[test]
fn most_used_programs_are_saved_without_commands() {
    let sample = Sample::from_programs(
        50,
        &[
            Program { name: "editor".into(), memory: 500, ..Program::default() },
            Program { name: "browser".into(), memory: 700, processor: 21.0, ..Program::default() },
        ],
    );
    assert_eq!(sample.memory[0], ("browser".into(), 700.0));
    assert_eq!(sample.cpu, [("browser".into(), 21.0)]);
    let mut log = vec![sample];
    prune(&mut log, DAYS * 86_400 + 51);
    assert!(log.is_empty());
}

#[test]
fn the_file_has_a_line_for_each_sample() {
    let sample =
        |at| Sample::from_programs(at, &[Program { name: "a\nb".into(), memory: 5, ..Program::default() }]);
    let text = lines(&[sample(1), sample(2)]);
    assert_eq!(text.lines().count(), 2);
    let times = |text: &str| read(text).iter().map(|sample| sample.at).collect::<Vec<_>>();
    assert_eq!(times(&text), [1, 2]);
    assert_eq!(times(&format!("{text}{{\"at\":3,\"cp")), [1, 2]);
    let list = serde_json::to_string(&[sample(4)]).unwrap();
    assert_eq!(times(&list), [4]);
}
