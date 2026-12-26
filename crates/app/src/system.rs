//! The system module: what the computer does. It only looks while its page is visible, and has no thread otherwise.

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::Value;
pub use vstack_monitor::{Act, App, Identify, View, app_of};
use vstack_monitor::{Monitor, act, show};

use crate::{Mailbox, News, lock, system};

/// Until the user picks something else.
const EVERY: Duration = Duration::from_secs(2);

/// Down and up of each app by its name. Nothing while the network module is off.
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
        let speeds = traffic.map(|traffic| {
            let apps = traffic["apps"].as_array().into_iter().flatten();
            let speed = |app: &Value| {
                Some((
                    app["name"].as_str()?.to_string(),
                    (app["bytes"][0].as_f64()?, app["bytes"][1].as_f64()?),
                ))
            };
            apps.filter_map(speed).collect()
        });
        *lock(&self.network) = speeds;
    }
}

fn look(news: &Mailbox, number: u64, asked: &Receiver<Ask>, network: &Speeds) {
    let mut monitor = Monitor::new(system().identify());
    let (mut view, mut is_paused, mut every) = (View::default(), false, EVERY);
    let mut reading = monitor.read();
    let mut next = Instant::now() + Duration::from_millis(500); // the use of the processor needs two looks
    loop {
        match asked.recv_timeout(next.saturating_duration_since(Instant::now())) {
            Ok(Ask::View(new, paused, time)) => {
                if time != every {
                    next = Instant::now() + time;
                }
                (view, is_paused, every) = (new, paused, time);
            }
            Ok(Ask::Act(what, programs)) => {
                news.send(News::Acted(act(what, &programs).err().unwrap_or_default()));
                // To see soon what became of it.
                next = next.min(Instant::now() + Duration::from_millis(300));
                continue;
            }
            Err(RecvTimeoutError::Timeout) => {
                let new = monitor.read();
                // Only the list stands still.
                let programs = std::mem::take(&mut reading.programs);
                reading = new;
                if is_paused {
                    reading.programs = programs;
                }
                next = Instant::now() + every;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        let shown = show(&reading, &view, lock(network).as_ref(), now);
        news.send(News::Monitor(number, shown));
    }
}
