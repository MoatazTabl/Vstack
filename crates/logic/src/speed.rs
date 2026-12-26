//! The results of a speed test. `vstack-net` measures them, and prints each as soon as it is known.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// One line of what `vstack-net` prints.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Step {
    /// How long an answer takes, and how much that differs, in milliseconds.
    Latency(f64, f64),
    /// In bytes per second. Comes again while it is measured.
    Down(f64),
    Up(f64),
    /// How long an answer takes while the network is busy, in milliseconds.
    Loaded(f64),
    /// For how many seconds nothing came. That isn't in the speed.
    Stalled(f64),
    Done,
    Failed(String),
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Test {
    latency: Option<(f64, f64)>,
    down: Option<f64>,
    up: Option<f64>,
    loaded: Option<f64>,
    stalled: Option<f64>,
    /// When it ended, in seconds since 1970.
    at: Option<u64>,
    #[serde(skip)]
    is_running: bool,
    #[serde(skip)]
    trouble: String,
}

/// The way providers advertise it.
fn megabits(bytes: f64) -> String {
    let megabits = bytes * 8.0 / 1e6;
    if megabits < 100.0 { format!("{megabits:.1} Mbit/s") } else { format!("{megabits:.0} Mbit/s") }
}

impl Test {
    pub fn start() -> Self {
        Self { is_running: true, ..Self::default() }
    }

    pub fn is_running(&self) -> bool {
        self.is_running
    }

    /// Returns whether it is complete now, and worth keeping.
    pub fn hear(&mut self, step: Step, now: u64) -> bool {
        match step {
            Step::Latency(time, jitter) => self.latency = Some((time, jitter)),
            Step::Down(speed) => self.down = Some(speed),
            Step::Up(speed) => self.up = Some(speed),
            Step::Loaded(time) => self.loaded = Some(self.loaded.unwrap_or_default().max(time)),
            Step::Stalled(seconds) => self.stalled = Some(seconds),
            Step::Done => {
                self.is_running = false;
                self.at = Some(now);
                return true;
            }
            Step::Failed(reason) => {
                self.is_running = false;
                self.trouble = reason;
            }
        }
        false
    }

    pub fn show(&self) -> Value {
        let milliseconds =
            |time: f64| if time < 10.0 { format!("{time:.1} ms") } else { format!("{time:.0} ms") };
        json!({
            "latency": self.latency.map(|(time, _)| milliseconds(time)),
            "jitter": self.latency.map(|(_, jitter)| milliseconds(jitter)),
            "down": self.down.map(megabits),
            "up": self.up.map(megabits),
            "loaded": self.loaded.map(milliseconds),
            "stalled": self.stalled.map(|seconds| format!("{seconds:.0} s")),
            "at": self.at,
            "running": self.is_running,
            "trouble": self.trouble,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_goes_on_until_it_is_done() {
        let mut test = Test::start();
        for line in [r#"{"latency":[45.12,2.345]}"#, r#"{"down":3200000.0}"#, r#"{"up":125000000.0}"#] {
            assert!(!test.hear(serde_json::from_str(line).unwrap(), 5));
        }
        assert!(test.is_running());
        assert!(test.hear(serde_json::from_str("\"done\"").unwrap(), 5));
        let shown = test.show();
        assert_eq!((&shown["latency"], &shown["jitter"]), (&json!("45 ms"), &json!("2.3 ms")));
        assert_eq!((&shown["down"], &shown["up"]), (&json!("25.6 Mbit/s"), &json!("1000 Mbit/s")));
        let kept: Test = serde_json::from_str(&serde_json::to_string(&test).unwrap()).unwrap();
        assert_eq!(kept, test);
        let mut test = Test::start();
        assert!(!test.hear(Step::Failed("no network".into()), 5));
        assert_eq!((test.is_running(), &test.show()["trouble"]), (false, &json!("no network")));
    }
}
