//! The system module: what the computer does. It only looks while its page is visible, and has no thread otherwise.

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::Value;
pub use vstack_monitor::{Act, App, Identify, View, app_of};
use vstack_monitor::{Mode, Monitor, act, local_ports, process_tree, same_tree, show};

use crate::{Mailbox, News, lock, system};

/// Until the user picks something else.
const EVERY: Duration = Duration::from_secs(2);
/// Reading socket owners can take longer than a regular sample.
const PORTS_EVERY: Duration = Duration::from_secs(5);

/// Down and up by app id. Nothing when per-app counters are unavailable.
type Speeds = Arc<Mutex<Option<HashMap<String, (f64, f64)>>>>;

enum Ask {
    View(View, bool, Duration),
    Act(Act, Vec<(u32, u64)>),
}

#[derive(Default)]
pub struct System {
    /// Tells what is new from what was still on its way.
    number: u64,
    /// The thread ends without this.
    asks: Option<Sender<Ask>>,
    network: Speeds,
}

impl System {
    pub fn show(&mut self, visible: bool, mailbox: &Mailbox) {
        if visible == self.asks.is_some() {
            return;
        }
        self.number += 1;
        if !visible {
            self.hear(None);
        }
        self.asks = visible.then(|| {
            let (asks, asked) = mpsc::channel();
            let (news, number, network) = (mailbox.clone(), self.number, self.network.clone());
            thread::spawn(move || look(&news, number, &asked, &network));
            asks
        });
    }

    pub fn is_visible(&self) -> bool {
        self.asks.is_some()
    }

    pub fn is_current(&self, number: u64) -> bool {
        self.is_visible() && number == self.number
    }

    fn ask(&self, ask: Ask) {
        if let Some(asks) = &self.asks {
            let _ = asks.send(ask);
        }
    }

    pub fn view(&self, view: View, paused: bool, every: u64) {
        self.ask(Ask::View(view, paused, Duration::from_millis(every.clamp(500, 60_000))));
    }

    pub fn act(&self, what: Act, programs: Vec<(u32, u64)>) {
        self.ask(Ask::Act(what, programs));
    }

    /// What the network module just measured.
    pub fn hear(&self, traffic: Option<&Value>) {
        let speeds = traffic.and_then(|traffic| traffic["apps"].as_array()).map(|apps| {
            let speed = |app: &Value| {
                Some((
                    app["id"].as_str()?.to_string(),
                    (app["bytes"][0].as_f64()?, app["bytes"][1].as_f64()?),
                ))
            };
            apps.iter().filter_map(speed).collect()
        });
        *lock(&self.network) = speeds;
    }
}

fn look(news: &Mailbox, number: u64, asked: &Receiver<Ask>, network: &Speeds) {
    let mut monitor = Monitor::new(system().identify());
    let (mut view, mut is_paused, mut every) = (View::default(), false, EVERY);
    let mut reading = monitor.read();
    let mut ports_at = None;
    let mut sample = 0;
    let mut paused_network = None;
    let mut next = Instant::now() + Duration::from_millis(500); // the use of the processor needs two looks
    loop {
        match asked.recv_timeout(next.saturating_duration_since(Instant::now())) {
            Ok(Ask::View(mut new, paused, time)) => {
                if new.lookup == view.lookup {
                    new.matches = view.matches.take();
                } else if let Some(lookup) = &new.lookup {
                    new.matches = Some(Box::new(lookup.find(&reading.programs)));
                }
                if paused != is_paused {
                    paused_network = paused.then(|| lock(network).clone()).flatten();
                    if !paused {
                        ports_at = None;
                    }
                }
                if time != every {
                    next = Instant::now() + time;
                }
                (view, is_paused, every) = (new, paused, time);
            }
            Ok(Ask::Act(what, programs)) => {
                let result = if matches!(what, Act::QuitTree | Act::ForceTree) {
                    let live = monitor.read();
                    let tree = process_tree(&live.programs, programs.first().map_or(0, |p| p.0));
                    if same_tree(&tree, &programs) {
                        act(if what == Act::QuitTree { Act::Quit } else { Act::Force }, &programs)
                    } else {
                        Err("The process tree changed. Review it again before quitting.".into())
                    }
                } else {
                    act(what, &programs)
                };
                news.send(News::Acted(result.err().unwrap_or_default()));
                // To see soon what became of it.
                next = next.min(Instant::now() + Duration::from_millis(300));
                continue;
            }
            Err(RecvTimeoutError::Timeout) => {
                sample += 1;
                let mut new = monitor.read();
                // Only the list stands still.
                if is_paused {
                    new.programs = std::mem::take(&mut reading.programs);
                }
                new.ports = std::mem::take(&mut reading.ports);
                reading = new;
                next = Instant::now() + every;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if !is_paused
            && view.lookup.is_none()
            && view.mode != Mode::Tree
            && ports_at.is_none_or(|at: Instant| at.elapsed() >= PORTS_EVERY)
        {
            reading.ports = local_ports(&reading.programs);
            ports_at = Some(Instant::now());
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        let mut shown = {
            let speeds = lock(network);
            let current = if is_paused && speeds.is_some() { &paused_network } else { &*speeds };
            show(&reading, &view, current.as_ref(), now)
        };
        shown["sample"] = sample.into();
        news.send(News::Monitor(number, shown));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn app_speeds_are_keyed_by_id_and_disappear_when_unavailable() {
        let system = System::default();
        system.hear(Some(&json!({"apps": [
            {"id": "one", "name": "Browser", "bytes": [100, 0, 200]},
            {"id": "two", "name": "Browser", "bytes": [0, 200, 300]}
        ]})));
        let speeds = lock(&system.network).clone().unwrap();
        assert_eq!(speeds["one"], (100.0, 0.0));
        assert_eq!(speeds["two"], (0.0, 200.0));
        system.hear(Some(&json!({"apps": null})));
        assert!(lock(&system.network).is_none());
    }
}
