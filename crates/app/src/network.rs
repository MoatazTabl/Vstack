//! The network module. While it waits it does nothing at all: it only measures while its page is visible.

use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use serde_json::Value;
use vstack_logic::traffic::{Reading, Speeds};

use crate::{Mailbox, News, system};

const EVERY: Duration = Duration::from_secs(1);

/// Counts bytes until it is dropped.
pub trait Meter {
    fn read(&mut self) -> Option<Reading>;
}

pub struct Network {
    mailbox: Mailbox,
    /// Tells the readings of now from those that were still on their way.
    number: u64,
    /// Only while it is visible. The thread ends without this.
    measuring: Option<(Sender<()>, Speeds)>,
}

impl Network {
    pub fn new(mailbox: Mailbox) -> Self {
        Self { mailbox, number: 0, measuring: None }
    }

    pub fn show(&mut self, visible: bool) {
        if visible == self.measuring.is_some() {
            return;
        }
        self.number += 1;
        self.measuring = visible.then(|| {
            let (stop, stopped) = mpsc::channel();
            let (news, number) = (self.mailbox.clone(), self.number);
            thread::spawn(move || {
                let Some(mut meter) = system().meter() else { return };
                loop {
                    if let Some(reading) = meter.read() {
                        news.send(News::Traffic(number, reading));
                    }
                    if stopped.recv_timeout(EVERY) != Err(RecvTimeoutError::Timeout) {
                        return;
                    }
                }
            });
            (stop, Speeds::default())
        });
    }

    /// Returns what to show.
    pub fn hear(&mut self, number: u64, reading: Reading) -> Option<Value> {
        let (_, speeds) = self.measuring.as_mut().filter(|_| number == self.number)?;
        speeds.add(reading)
    }
}
