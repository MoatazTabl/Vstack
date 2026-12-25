//! What the system counts for the network module.

use std::time::Instant;

use serde::Deserialize;
use vstack_app::network::Meter;
use vstack_app::traffic::{Reading, Used};

use crate::qt;

/// Only one at a time.
pub struct Traffic;

impl Traffic {
    pub fn start() -> Self {
        qt::start_traffic();
        Self
    }
}

impl Drop for Traffic {
    fn drop(&mut self) {
        qt::stop_traffic();
    }
}

/// See `readTraffic` in `ui/desktop.h`.
#[derive(Deserialize)]
struct Counted {
    down: u64,
    up: u64,
    apps: Option<Vec<App>>,
}

#[derive(Deserialize)]
struct App {
    id: String,
    name: String,
    file: String,
    down: u64,
    up: u64,
}

impl Meter for Traffic {
    fn read(&mut self) -> Option<Reading> {
        let counted: Counted = serde_json::from_slice(&qt::read_traffic()).ok()?;
        let used = |App { id, name, file, down, up }| Used { id, name, icon: file, down, up };
        let apps = counted.apps.map(|apps| apps.into_iter().map(used).collect());
        Some(Reading { at: Instant::now(), down: counted.down, up: counted.up, apps })
    }
}
