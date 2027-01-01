//! Sends to devices with LocalSend, and receives from them. See https://github.com/localsend/protocol, version 2.
//! Vstack says what to do, one `Order` after the other, and hears what becomes of it. Without Vstack this ends.

mod find;
mod http;
mod receive;
mod save;
mod send;
#[cfg(test)]
mod tests;
mod tls;

use std::collections::{BTreeMap, HashMap};
use std::ffi::OsStr;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicU16, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use vstack_logic::share::{Device, Order, Told, alias};

use receive::Session;
use send::Sending;
use tls::Identity;

/// Where everyone looks for others.
pub const PORT: u16 = 53317;
const VERSION: &str = "2.1";
/// How long another device may take for something that nobody has to decide.
const PATIENCE: Duration = Duration::from_secs(20);

/// What a device tells about itself. Not all of it is always there.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
struct Info {
    alias: String,
    version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    device_model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    device_type: Option<String>,
    fingerprint: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    port: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    protocol: Option<String>,
    download: bool,
    /// Whether it wants to hear who else is there.
    #[serde(skip_serializing_if = "Option::is_none")]
    announce: Option<bool>,
}

impl Info {
    fn is_encrypted(&self) -> bool {
        self.protocol.as_deref() != Some("http")
    }
}

/// A device, and where it is.
#[derive(Clone, Debug)]
struct Found {
    address: Ipv4Addr,
    info: Info,
    seen: Instant,
}

struct Hub {
    name: String,
    identity: Identity,
    downloads: PathBuf,
    /// Where files go instead.
    folder: Mutex<Option<PathBuf>>,
    /// Where we can be reached, or 0.
    port: AtomicU16,
    vstack: Mutex<Box<dyn Write + Send>>,
    /// By fingerprint.
    devices: Mutex<BTreeMap<String, Found>>,
    /// Goes up whenever looking for devices starts or ends. It is odd while that is done.
    looks: AtomicU64,
    receives: Mutex<Receives>,
    /// What comes now, or is asked for.
    session: Mutex<Option<Arc<Session>>>,
    sends: Mutex<HashMap<u64, Arc<Sending>>>,
}

/// Whether others may ask, and until when.
#[derive(Clone, Copy, Default, PartialEq)]
struct Receives {
    on: bool,
    until: Option<SystemTime>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Hub {
    fn tell(&self, told: &Told) {
        let Ok(mut line) = serde_json::to_string(told) else { return };
        line.push('\n');
        let mut vstack = lock(&self.vstack);
        // If Vstack is gone, there is no next order either.
        let _ = vstack.write_all(line.as_bytes()).and_then(|()| vstack.flush());
    }

    fn info(&self) -> Info {
        let model = match std::env::consts::OS {
            "macos" => "macOS",
            "windows" => "Windows",
            _ => "Linux",
        };
        Info {
            alias: self.name.clone(),
            version: VERSION.into(),
            device_model: Some(model.into()),
            device_type: Some("desktop".into()),
            fingerprint: self.identity.fingerprint.clone(),
            port: Some(self.port.load(Ordering::Relaxed)),
            protocol: Some("https".into()),
            download: false,
            announce: None,
        }
    }

    /// Where files go. A disk that was chosen may be unplugged.
    fn root(&self) -> PathBuf {
        lock(&self.folder).clone().filter(|folder| folder.is_dir()).unwrap_or_else(|| self.downloads.clone())
    }

    fn is_looking(&self) -> bool {
        self.looks.load(Ordering::Relaxed) % 2 == 1
    }

    fn is_receiving(&self) -> bool {
        let receives = *lock(&self.receives);
        receives.on && receives.until.is_none_or(|until| SystemTime::now() < until)
    }

    /// A device is there.
    fn found(&self, address: Ipv4Addr, info: Info) {
        let fingerprint = info.fingerprint.to_uppercase();
        if fingerprint.is_empty() || fingerprint == self.identity.fingerprint || info.port == Some(0) {
            return;
        }
        let mut devices = lock(&self.devices);
        if devices.len() >= 200 && !devices.contains_key(&fingerprint) {
            return; // nobody has so many
        }
        let new = Found { address, info, seen: Instant::now() };
        let is_known = devices.get(&fingerprint).is_some_and(|old| {
            let shown = |found: &Found| (found.address, alias(&found.info.alias), found.info.is_encrypted());
            shown(old) == shown(&new)
        });
        devices.insert(fingerprint, new);
        if !is_known {
            self.show(&devices);
        }
    }

    fn show(&self, devices: &BTreeMap<String, Found>) {
        if !self.is_looking() {
            return;
        }
        let shown = devices.iter().map(|(fingerprint, Found { address, info, .. })| Device {
            fingerprint: fingerprint.clone(),
            name: alias(&info.alias),
            kind: info.device_type.clone().unwrap_or_default(),
            address: address.to_string(),
            encrypted: info.is_encrypted(),
        });
        self.tell(&Told::Devices { devices: shown.collect() });
    }

    fn order(self: &Arc<Self>, order: Order) {
        match order {
            Order::Hello { .. } => {}
            Order::Look { on } if on != self.is_looking() => {
                let look = self.looks.fetch_add(1, Ordering::Relaxed) + 1;
                if on {
                    let mut devices = lock(&self.devices);
                    devices.clear();
                    self.show(&devices);
                    let hub = self.clone();
                    thread::spawn(move || find::look(&hub, look));
                }
            }
            Order::Look { .. } => {}
            Order::Receive { on, seconds } => self.receive(on, seconds),
            Order::Send { id, to, files, text, pin } => {
                let sending = Arc::new(Sending::default());
                lock(&self.sends).insert(id, sending.clone());
                let hub = self.clone();
                thread::spawn(move || {
                    let how = send::send(&hub, id, &sending, &to, &files, text, pin.as_deref());
                    lock(&hub.sends).remove(&id);
                    hub.tell(&Told::Ended { id, how, paths: Vec::new() });
                });
            }
            Order::Cancel { id } => {
                if let Some(sending) = lock(&self.sends).get(&id) {
                    sending.cancel();
                }
                receive::cancel(self, id);
            }
            Order::Answer { id, accept, folder } => receive::decide(self, id, accept, folder),
            Order::Save { folder } => *lock(&self.folder) = folder,
        }
    }

    fn receive(self: &Arc<Self>, on: bool, seconds: Option<u64>) {
        let until = seconds.filter(|_| on).map(|seconds| SystemTime::now() + Duration::from_secs(seconds));
        let receives = Receives { on, until };
        *lock(&self.receives) = receives;
        let seconds = until.map(|until| until.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs());
        self.tell(&Told::Receiving { on, until: seconds });
        if on {
            let hub = self.clone();
            thread::spawn(move || find::announce(&hub));
        }
        let Some(until) = until else { return };
        let hub = self.clone();
        thread::spawn(move || {
            // While the computer sleeps this does too, but the time goes on.
            while let Ok(left) = until.duration_since(SystemTime::now()) {
                thread::sleep(left.min(Duration::from_secs(30)));
                if *lock(&hub.receives) != receives {
                    return;
                }
            }
            let mut now = lock(&hub.receives);
            if *now == receives {
                *now = Receives::default();
                hub.tell(&Told::Receiving { on: false, until: None });
            }
        });
    }
}

/// How this computer is called.
fn own_name() -> String {
    #[cfg(unix)]
    let name = rustix::system::uname().nodename().to_string_lossy().into_owned();
    #[cfg(windows)]
    let name = std::env::var("COMPUTERNAME").unwrap_or_default();
    let name = name.split('.').next().unwrap_or_default().to_string();
    if name.is_empty() { "Vstack".into() } else { name }
}

/// Orders come from the socket, or without one from the standard input.
pub fn run(socket: Option<&OsStr>) -> ExitCode {
    let result = match socket {
        None => serve(io::stdin(), Box::new(io::stdout())),
        #[cfg(unix)]
        Some(path) => std::os::unix::net::UnixStream::connect(path)
            .and_then(|socket| Ok((socket.try_clone()?, socket)))
            .and_then(|(from, to)| serve(from, Box::new(to))),
        #[cfg(not(unix))]
        Some(_) => Err(io::ErrorKind::Unsupported.into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("vstack: sharing with other devices failed: {error}");
            ExitCode::FAILURE
        }
    }
}

fn serve(from: impl Read, to: Box<dyn Write + Send>) -> io::Result<()> {
    let mut orders = BufReader::new(from)
        .lines()
        .map(|line| line.and_then(|line| serde_json::from_str::<Order>(&line).map_err(io::Error::other)));
    let Some(Order::Hello { name, identity, downloads, folder }) = orders.next().transpose()? else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    let hub = Arc::new(Hub {
        name: alias(if name.trim().is_empty() { own_name() } else { name }.as_str()),
        identity: Identity::open(&identity).map_err(io::Error::other)?,
        downloads,
        folder: Mutex::new(folder),
        port: AtomicU16::new(0),
        vstack: Mutex::new(to),
        devices: Mutex::default(),
        looks: AtomicU64::new(0),
        receives: Mutex::default(),
        session: Mutex::default(),
        sends: Mutex::default(),
    });
    save::clean(&hub.downloads);
    save::clean(&hub.root());
    match receive::listen(&hub) {
        Ok(port) => hub.tell(&Told::Ready { name: hub.name.clone(), usual: port == PORT }),
        Err(error) => hub.tell(&Told::Unready { reason: error.to_string() }),
    }
    let listener = hub.clone();
    thread::spawn(move || find::listen(&listener));
    for order in orders {
        match order {
            Ok(order) => hub.order(order),
            Err(error) if error.kind() == io::ErrorKind::Other => {
                eprintln!("vstack: an order is unknown: {error}")
            }
            Err(_) => break, // the connection is gone
        }
    }
    // Vstack ended, or doesn't need this any more.
    for sending in lock(&hub.sends).values() {
        sending.cancel();
    }
    let session = lock(&hub.session).clone();
    if let Some(session) = session {
        receive::cancel(&hub, session.id);
        thread::sleep(Duration::from_millis(300)); // to tell the other device
        save::clean(&session.root());
    }
    Ok(())
}
