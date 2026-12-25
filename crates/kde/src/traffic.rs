//! What the kernel counts for the network module: all bytes of each network, and those of each TCP connection. It
//! doesn't count UDP for a program, and tells the programs of other users to nobody but them.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::net::{IpAddr, Ipv6Addr};
use std::path::Path;
use std::time::Instant;

use rustix::fd::OwnedFd;
use rustix::net::{self, AddressFamily, RecvFlags, SendFlags, SocketFlags, SocketType, netlink};

use vstack_app::network::Meter;
use vstack_app::traffic::{Reading, Used};

use crate::apps;

/// How often to look for the program of a connection. Some are hidden, and looking takes the most time of all.
const TRIES: u8 = 3;

pub struct Traffic {
    /// Nothing if the kernel doesn't tell. It isn't asked again until the module is turned on again.
    connections: Option<OwnedFd>,
    user: u32,
    /// Those that are open, by the number that the kernel gives them.
    known: HashMap<u64, Known>,
    /// What each app used since the first reading, also over connections that are closed by now.
    apps: HashMap<String, Used>,
    /// The processes that had connections. New ones are mostly theirs too.
    processes: Vec<u32>,
    is_first: bool,
}

struct Known {
    /// Those bytes that count for its app already.
    down: u64,
    up: u64,
    /// The key in `apps`.
    app: Option<String>,
    tries: u8,
}

/// A TCP connection to another computer.
#[derive(Debug, PartialEq)]
struct Connection {
    number: u64,
    /// What the files of its process link to. 0 once that has closed it.
    inode: u32,
    user: u32,
    down: u64,
    up: u64,
}

impl Traffic {
    pub fn start() -> Self {
        let connections = net::socket_with(
            AddressFamily::NETLINK,
            SocketType::RAW,
            SocketFlags::CLOEXEC,
            Some(netlink::SOCK_DIAG),
        );
        Self {
            connections: connections.inspect_err(|error| cant_tell(&(*error).into())).ok(),
            user: rustix::process::getuid().as_raw(),
            known: HashMap::new(),
            apps: HashMap::new(),
            processes: Vec::new(),
            is_first: true,
        }
    }

    /// Give every app what its connections carried since the last time.
    fn count(&mut self, connections: Vec<Connection>) {
        let mut open = HashMap::new();
        let mut wanted = HashMap::new();
        for connection in connections.iter().filter(|connection| connection.user == self.user) {
            let mut known = self.known.remove(&connection.number).unwrap_or_else(|| {
                // What was carried before the first look doesn't count.
                let (down, up) = if self.is_first { (connection.down, connection.up) } else { (0, 0) };
                Known { down, up, app: None, tries: 0 }
            });
            if known.app.is_none() && known.tries < TRIES && connection.inode != 0 {
                known.tries += 1;
                wanted.insert(connection.inode, connection.number);
            }
            open.insert(connection.number, known);
        }
        for (number, process) in self.find(wanted) {
            let app = app_of(process);
            if let Some(known) = open.get_mut(&number) {
                known.app = Some(app.id.clone());
            }
            self.apps.entry(app.id.clone()).or_insert(app);
        }
        for connection in &connections {
            let Some(known) = open.get_mut(&connection.number) else { continue };
            if let Some(app) = known.app.as_ref().and_then(|app| self.apps.get_mut(app)) {
                app.down += connection.down.saturating_sub(known.down);
                app.up += connection.up.saturating_sub(known.up);
                (known.down, known.up) = (connection.down, connection.up);
            }
        }
        self.known = open;
        self.is_first = false;
    }

    /// The processes that have these connections open.
    fn find(&mut self, mut wanted: HashMap<u32, u64>) -> Vec<(u64, u32)> {
        let mut found = Vec::new();
        if wanted.is_empty() {
            return found;
        }
        let before = std::mem::take(&mut self.processes);
        let mut look = |process: u32| {
            // Not allowed for those of other users.
            let Ok(files) = fs::read_dir(format!("/proc/{process}/fd")) else { return true };
            let mut has_some = false;
            for file in files.flatten() {
                let Ok(target) = fs::read_link(file.path()) else { continue };
                if let Some(number) =
                    target.to_str().and_then(inode_of).and_then(|inode| wanted.remove(&inode))
                {
                    found.push((number, process));
                    has_some = true;
                }
            }
            if has_some {
                self.processes.push(process);
            }
            !wanted.is_empty()
        };
        if before.iter().all(|process| look(*process)) {
            let all = fs::read_dir("/proc").into_iter().flatten().flatten();
            let mut all = all.filter_map(|entry| entry.file_name().to_str()?.parse().ok());
            all.all(|process| before.contains(&process) || look(process));
        }
        let gone = |process: &u32| !Path::new("/proc").join(process.to_string()).exists();
        for process in before {
            if !self.processes.contains(&process) && !gone(&process) {
                self.processes.push(process);
            }
        }
        found
    }
}

impl Meter for Traffic {
    fn read(&mut self) -> Option<Reading> {
        if let Some(socket) = &self.connections {
            match connections(socket) {
                Ok(connections) => self.count(connections),
                Err(error) => {
                    cant_tell(&error);
                    self.connections = None;
                }
            }
        }
        let text = fs::read_to_string("/proc/net/dev").ok()?;
        // Not those of a VPN or a container: what they carry goes through a real one too.
        let (down, up) = sum(&text, |name| Path::new("/sys/class/net").join(name).join("device").exists());
        let apps = self.connections.is_some().then(|| self.apps.values().cloned().collect());
        Some(Reading { at: Instant::now(), down, up, apps })
    }
}

fn cant_tell(error: &io::Error) {
    // After an update of the kernel it can't load what this needs any more.
    eprintln!(
        "vstack-kde: the network use of each app isn't known, perhaps until a restart of the computer: {error}"
    );
}

fn sum(text: &str, is_real: impl Fn(&str) -> bool) -> (u64, u64) {
    let rows = text.lines().filter_map(|line| {
        let (name, numbers) = line.split_once(':')?;
        let numbers: Vec<u64> = numbers.split_whitespace().map_while(|number| number.parse().ok()).collect();
        is_real(name.trim()).then_some((*numbers.first()?, *numbers.get(8)?))
    });
    rows.fold((0, 0), |(down, up), (more_down, more_up)| (down + more_down, up + more_up))
}

// The kernel's side: see sock_diag(7), and `linux/inet_diag.h` and `linux/tcp.h` for the places.

const HEADER: usize = 16;
const BY_FAMILY: u16 = 20;
const ERROR: u16 = 2;
const DONE: u16 = 3;
/// A request for all that fit.
const DUMP: u16 = 0x301;
const TCP: u8 = 6;
const INFO: u16 = 2;
/// Not those that wait for one, or are only remembered after their end: they carry nothing.
const STATES: u32 = !(1 << 10 | 1 << 6 | 1 << 12);

/// All TCP connections of the computer.
fn connections(socket: &OwnedFd) -> io::Result<Vec<Connection>> {
    let mut found = Vec::new();
    let mut answer = vec![0; 64 << 10];
    for family in [AddressFamily::INET, AddressFamily::INET6] {
        net::send(socket, &request(family.as_raw() as u8), SendFlags::empty())?;
        loop {
            let (length, _) = net::recv(socket, answer.as_mut_slice(), RecvFlags::empty())?;
            if length == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            if parse(&answer[..length], &mut found)? {
                break;
            }
        }
    }
    Ok(found)
}

fn request(family: u8) -> Vec<u8> {
    let length = HEADER + 56;
    let mut request = Vec::with_capacity(length);
    request.extend((length as u32).to_ne_bytes());
    request.extend(BY_FAMILY.to_ne_bytes());
    request.extend(DUMP.to_ne_bytes());
    request.extend([0; 8]);
    request.extend([family, TCP, 1 << (INFO - 1), 0]);
    request.extend(STATES.to_ne_bytes());
    request.resize(length, 0); // of any address
    request
}

fn bytes<const N: usize>(data: &[u8], at: usize) -> Option<[u8; N]> {
    data.get(at..at + N)?.try_into().ok()
}

fn number(data: &[u8], at: usize) -> Option<u64> {
    bytes(data, at).map(u64::from_ne_bytes)
}

/// Cuts off the first of several messages or attributes, which begin at a multiple of four.
fn cut(data: &[u8], length: usize) -> &[u8] {
    data.get(length.next_multiple_of(4)..).unwrap_or_default()
}

/// Returns whether that was the last part.
fn parse(mut data: &[u8], found: &mut Vec<Connection>) -> io::Result<bool> {
    while let (Some(length), Some(kind)) = (bytes(data, 0), bytes(data, 4)) {
        let length = u32::from_ne_bytes(length) as usize;
        let Some(message) = data.get(HEADER..length) else { break };
        match u16::from_ne_bytes(kind) {
            end @ (ERROR | DONE) => {
                let code = bytes(message, 0).map_or(0, i32::from_ne_bytes);
                if code < 0 {
                    return Err(io::Error::from_raw_os_error(-code));
                }
                if end == DONE {
                    return Ok(true);
                }
            }
            BY_FAMILY => found.extend(connection(message)),
            _ => {}
        }
        data = cut(data, length);
    }
    Ok(false)
}

/// Nothing if it stays inside this computer.
fn connection(message: &[u8]) -> Option<Connection> {
    let is_v4 = i32::from(message[0]) == i32::from(AddressFamily::INET.as_raw());
    let address = |at| {
        Some(if is_v4 {
            IpAddr::from(bytes::<4>(message, at)?)
        } else {
            Ipv6Addr::from(bytes::<16>(message, at)?).to_canonical()
        })
    };
    let (own, other) = (address(8)?, address(24)?);
    if other.is_loopback() || own == other {
        return None;
    }
    let small = |at| bytes(message, at).map(u32::from_ne_bytes);
    let mut attributes = message.get(72..)?;
    while let (Some(length), Some(kind)) = (bytes(attributes, 0), bytes(attributes, 2)) {
        let length = u16::from_ne_bytes(length) as usize;
        let info = attributes.get(4..length)?;
        if u16::from_ne_bytes(kind) == INFO {
            return Some(Connection {
                number: number(message, 44)?,
                user: small(64)?,
                inode: small(68)?,
                up: number(info, 120)?, // those that have arrived
                down: number(info, 128)?,
            });
        }
        attributes = cut(attributes, length);
    }
    None
}

// The programs

fn inode_of(target: &str) -> Option<u32> {
    target.strip_prefix("socket:[")?.strip_suffix(']')?.parse().ok()
}

fn app_of(process: u32) -> Used {
    let groups = fs::read_to_string(format!("/proc/{process}/cgroup")).unwrap_or_default();
    let file = fs::read_link(format!("/proc/{process}/exe")).unwrap_or_default();
    let program = file.file_name().and_then(|name| name.to_str()).unwrap_or_default();
    // An update may have replaced it.
    let program = program.strip_suffix(" (deleted)").unwrap_or(program).to_string();
    for id in
        group_app(&groups).into_iter().chain(Some(program.clone()).filter(|program| !program.is_empty()))
    {
        let Some(entry) = apps::entry(&id) else { continue };
        let get = |key| apps::value(&entry, key).unwrap_or_default().to_string();
        let name = Some(get("Name")).filter(|name| !name.is_empty()).unwrap_or_else(|| id.clone());
        return Used { icon: get("Icon"), id, name, ..Used::default() };
    }
    let name = if program.is_empty() { format!("Process {process}") } else { program };
    Used { id: name.clone(), name, ..Used::default() }
}

/// The app that a process was started for, from its control group. Those of a terminal have groups of their own, so
/// that they are not all called like that. See "Desktop environments" in the documentation of systemd.
fn group_app(groups: &str) -> Option<String> {
    let path = groups.lines().find_map(|line| line.strip_prefix("0::"))?;
    let unit = path.rsplit('/').next()?;
    let id = if let Some(unit) = unit.strip_suffix(".scope") {
        unit.strip_prefix("app-")?.rsplit_once('-')?.0
    } else {
        let unit = unit.strip_suffix(".service")?;
        let unit = unit.strip_prefix("app-").or_else(|| unit.strip_prefix("dbus-"))?;
        unit.split_once('@').map_or(unit, |(unit, _)| unit)
    };
    // The one that started it may come first.
    let id = unescape(id.rsplit('-').next()?);
    (!id.is_empty() && !id.contains('/')).then_some(id)
}

/// The way systemd writes a `-`: as `\x2d`.
fn unescape(text: &str) -> String {
    let mut parts = text.split("\\x");
    let mut bytes = parts.next().unwrap_or_default().as_bytes().to_vec();
    for part in parts {
        match part.get(..2).and_then(|code| u8::from_str_radix(code, 16).ok()) {
            Some(byte) => {
                bytes.push(byte);
                bytes.extend(&part.as_bytes()[2..]);
            }
            None => bytes.extend(part.as_bytes()),
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_networks_count() {
        let text = "Inter-|   Receive  |  Transmit\n face |bytes    packets errs|bytes\n    lo: 9 1 0 0 0 0 0 0 9 1 0 0 0 0 0 0\n\
                    wlan0: 100 1 0 0 0 0 0 0 20 1 0 0 0 0 0 0\nenp3s0:3 1 0 0 0 0 0 0 4 1 0 0 0 0 0 0\n";
        assert_eq!(sum(text, |name| name != "lo"), (103, 24));
    }

    /// The way the kernel tells about a connection.
    fn message(family: u8, own: &[u8], other: &[u8], cookie: u64, down: u64, up: u64) -> Vec<u8> {
        let mut body = vec![0; 72];
        body[0] = family;
        body[8..8 + own.len()].copy_from_slice(own);
        body[24..24 + other.len()].copy_from_slice(other);
        body[44..52].copy_from_slice(&cookie.to_ne_bytes());
        body[64..68].copy_from_slice(&1000_u32.to_ne_bytes());
        body[68..72].copy_from_slice(&77_u32.to_ne_bytes());
        // One of 5 bytes that isn't wanted, filled up to 8.
        body.extend([5, 0, 8, 0, 1, 0, 0, 0]);
        let mut info = vec![0; 232];
        info[120..128].copy_from_slice(&up.to_ne_bytes());
        info[128..136].copy_from_slice(&down.to_ne_bytes());
        body.extend((info.len() as u16 + 4).to_ne_bytes());
        body.extend(INFO.to_ne_bytes());
        body.extend(info);
        packet(BY_FAMILY, &body)
    }

    fn packet(kind: u16, body: &[u8]) -> Vec<u8> {
        let mut packet = ((HEADER + body.len()) as u32).to_ne_bytes().to_vec();
        packet.extend(kind.to_ne_bytes());
        packet.extend([0; 10]);
        packet.extend(body);
        packet
    }

    #[test]
    fn answers_of_the_kernel_are_read() {
        let v6 = |end| [&[0; 10][..], &[255, 255, 127, 0, 0, end]].concat();
        let answer = [
            message(2, &[10, 0, 0, 1], &[1, 1, 1, 1], 5, 300, 20),
            message(2, &[127, 0, 0, 1], &[127, 0, 0, 1], 6, 1, 1),
            message(2, &[10, 0, 0, 1], &[10, 0, 0, 1], 7, 1, 1),
            message(10, &v6(1), &v6(2), 8, 1, 1),
            message(10, &[32; 16], &[33; 16], 9, 4, 5),
        ]
        .concat();
        let mut found = Vec::new();
        assert!(!parse(&answer, &mut found).unwrap());
        assert_eq!(
            found,
            [
                Connection { number: 5, inode: 77, user: 1000, down: 300, up: 20 },
                Connection { number: 9, inode: 77, user: 1000, down: 4, up: 5 },
            ],
            "without those inside the computer"
        );
        assert!(parse(&packet(DONE, &0_i32.to_ne_bytes()), &mut found).unwrap());
        let refused = parse(&packet(ERROR, &(-2_i32).to_ne_bytes()), &mut found).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::NotFound);
        for end in 0..answer.len() {
            let _ = parse(&answer[..end], &mut found); // no panic if something is missing
        }
    }

    #[test]
    fn closed_connections_still_count() {
        let mut traffic = Traffic {
            connections: None,
            user: 1000,
            known: HashMap::from([(1, Known { down: 100, up: 10, app: Some("a".into()), tries: 1 })]),
            apps: HashMap::from([("a".into(), Used { id: "a".into(), ..Used::default() })]),
            processes: Vec::new(),
            is_first: false,
        };
        let connection = |number, user, down| Connection { number, inode: 0, user, down, up: 10 };
        traffic.count(vec![connection(1, 1000, 150), connection(2, 0, 999)]);
        assert_eq!((traffic.apps["a"].down, traffic.apps["a"].up), (50, 0));
        traffic.count(vec![]);
        assert_eq!(traffic.apps["a"].down, 50);
        assert!(traffic.known.is_empty(), "nothing is kept about closed ones");
    }

    #[test]
    fn a_group_tells_the_app() {
        let app = |unit: &str| group_app(&format!("0::/user.slice/app.slice/{unit}\n"));
        let is = |id: &str| Some(id.to_string());
        assert_eq!(
            app("app-com.google.Chrome.slice/app-com.google.Chrome-441028.scope"),
            is("com.google.Chrome")
        );
        assert_eq!(app("app-com.microsoft.VSCode@7d81a5bc.service"), is("com.microsoft.VSCode"));
        assert_eq!(app("app-flatpak-org.mozilla.firefox-12.scope"), is("org.mozilla.firefox"));
        assert_eq!(app("app-my\\x2dapp@autostart.service"), is("my-app"));
        assert_eq!(app("dbus-:1.2-org.kde.kdeconnect@0.service"), is("org.kde.kdeconnect"));
        assert_eq!(app("app-org.kde.konsole-9.scope/tab(12).scope"), None);
        assert_eq!(app("plasma-plasmashell.service"), None);
    }

    /// Shows what is measured on this computer: cargo test -p vstack-kde -- --ignored --nocapture real_apps
    #[test]
    #[ignore = "only shows something"]
    fn real_apps() {
        let mut traffic = Traffic::start();
        let mut speeds = vstack_app::traffic::Speeds::default();
        for _ in 0..8 {
            if let Some(shown) = traffic.read().and_then(|reading| speeds.add(reading)) {
                println!("SHOWN {shown}");
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        let used = fs::read_to_string("/proc/self/schedstat").unwrap();
        println!("processor time of all looks: {} ns", used.split(' ').next().unwrap());
    }
}
