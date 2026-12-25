//! Starts `vstack-net` for a speed test. This program may not use the network, and what it starts itself neither. So
//! systemd starts it, with a service of its own that may.

use std::fs;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use vstack_app::network;
use zbus::{Connection, block_on};

use crate::bus::SystemdProxy;

const UNIT: &str = "vstack-net.service";
const LOOK: Duration = Duration::from_millis(200);
/// It prints something more often than this, unless it crashed.
const PATIENCE: Duration = Duration::from_secs(40);

pub fn test(hear: &mut dyn FnMut(&str) -> bool) -> Result<(), String> {
    // Where the service writes, see its file.
    let folder = std::env::var_os("XDG_RUNTIME_DIR").ok_or("there is no folder for this session")?;
    let file = Path::new(&folder).join("vstack-speed-test");
    let _ = fs::remove_file(&file);
    match block_on(start()) {
        Ok(()) => {
            let result = follow(&file, hear);
            if let Err(error) = block_on(stop()) {
                eprintln!("vstack-kde: the speed test may still run: {error}");
            }
            let _ = fs::remove_file(&file);
            result
        }
        // A session without systemd has no such limits either.
        Err(error) if has_no_systemd(&error) => {
            network::run_tester(&network::tester().map_err(|error| error.to_string())?, hear)
        }
        Err(error) => Err(format!("the test can't be started: {error}")),
    }
}

async fn start() -> zbus::Result<()> {
    SystemdProxy::new(&Connection::session().await?).await?.start_unit(UNIT, "replace").await.map(drop)
}

async fn stop() -> zbus::Result<()> {
    SystemdProxy::new(&Connection::session().await?).await?.stop_unit(UNIT, "replace").await.map(drop)
}

fn has_no_systemd(error: &zbus::Error) -> bool {
    let error = error.to_string();
    ["org.freedesktop.DBus.Error.ServiceUnknown", "org.freedesktop.DBus.Error.Spawn."]
        .iter()
        .any(|name| error.contains(name))
}

fn follow(file: &Path, hear: &mut dyn FnMut(&str) -> bool) -> Result<(), String> {
    let (mut heard, mut last) = (0, Instant::now());
    while last.elapsed() < PATIENCE {
        thread::sleep(LOOK);
        let text = fs::read_to_string(file).unwrap_or_default();
        // The last line may only be written halfway.
        while let Some(end) = text.get(heard..).and_then(|rest| rest.find('\n')) {
            if !hear(&text[heard..heard + end]) {
                return Ok(());
            }
            heard += end + 1;
            last = Instant::now();
        }
    }
    Err("the test stopped answering".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_lines_are_heard_once() {
        let file = std::env::temp_dir().join(format!("vstack-speed-{}", std::process::id()));
        fs::write(&file, "one\ntw").unwrap();
        let other = file.clone();
        let writer = thread::spawn(move || {
            thread::sleep(LOOK * 2);
            fs::write(other, "one\ntwo\nthree\nfour\n").unwrap();
        });
        let mut heard = Vec::new();
        follow(&file, &mut |line| {
            heard.push(line.to_string());
            line != "three"
        })
        .unwrap();
        assert_eq!(heard, ["one", "two", "three"]);
        writer.join().unwrap();
        fs::remove_file(file).unwrap();
    }
}
