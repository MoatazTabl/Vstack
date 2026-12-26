//! What the system counts for the network module.

use std::time::Instant;

use serde::Deserialize;
use vstack_app::network::Meter;
use vstack_app::traffic::{Reading, Used};

use crate::qt;

/// Only one at a time.
pub struct Traffic {
    #[cfg(windows)]
    apps: apps::Apps,
}

impl Traffic {
    pub fn start() -> Self {
        qt::start_traffic();
        Self {
            #[cfg(windows)]
            apps: apps::Apps::start_saved(),
        }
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
    #[serde(default)]
    networks: Vec<(String, u64, u64)>,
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
        let mut counted: Counted = serde_json::from_slice(&qt::read_traffic()).ok()?;
        let used = |App { id, name, file, down, up }| Used { id, name, icon: file, down, up };
        let apps = counted.apps.take().map(|apps| apps.into_iter().map(used).collect());
        #[cfg(windows)]
        let apps = apps.or_else(|| self.apps.read());
        let Counted { down, up, networks, .. } = counted;
        Some(Reading { at: Instant::now(), down, up, networks, apps })
    }
    #[cfg(windows)]
    fn show_apps(&mut self) {
        self.apps.start();
    }
}

/// Windows only tells administrators which app it is, so a helper asks for that. See `crates/traffic`.
#[cfg(windows)]
mod apps {
    use std::collections::HashMap;

    use vstack_app::traffic::Used;
    use vstack_traffic::{Helper, name_of};

    pub struct Apps {
        /// Once the user allowed it, which is remembered. It ends with Vstack, or when the module is turned off.
        helper: Option<Helper>,
        /// Reading them takes a moment.
        names: HashMap<String, String>,
    }

    impl Apps {
        /// Without a question, so only if the user allowed it before.
        pub fn start_saved() -> Self {
            Self { helper: Helper::start_saved().ok(), names: HashMap::new() }
        }

        pub fn start(&mut self) {
            if self.helper.is_some() {
                return;
            }
            let started = std::env::current_exe()
                .and_then(|program| Helper::start(&program.with_file_name("vstack-traffic.exe")));
            self.helper = started
                .inspect_err(|error| eprintln!("vstack: the network use of each app stays unknown: {error}"))
                .ok();
        }

        /// Nothing without the helper, and while that starts.
        pub fn read(&mut self) -> Option<Vec<Used>> {
            let programs = match self.helper.as_mut()?.read() {
                Ok(programs) => programs?,
                Err(error) => {
                    eprintln!("vstack: the helper for the network ended: {error}");
                    self.helper = None;
                    return None;
                }
            };
            let used = |(program, down, up): vstack_traffic::Used| {
                let name = self.names.entry(program.clone()).or_insert_with(|| name_of(&program)).clone();
                Used { id: program.to_lowercase(), name, icon: program, down, up }
            };
            Some(programs.into_iter().map(used).collect())
        }
    }
}
