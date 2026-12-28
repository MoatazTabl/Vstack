//! What the kernel counts for the network module: all bytes of each network, and those of each socket. The latter needs
//! special rights, so a helper asks for them, see `crates/traffic`. Without it there are only the bytes of each TCP
//! connection of this user: the kernel doesn't count UDP by itself.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::net::{IpAddr, Ipv6Addr};
use std::os::unix::fs::DirEntryExt;
use std::path::{Path, PathBuf};
use std::time::Instant;
use vstack_app::tr;

use rustix::fd::OwnedFd;
use rustix::net::{self, AddressFamily, RecvFlags, SendFlags, SocketFlags, SocketType, netlink};

use vstack_app::network::Meter;
use vstack_app::traffic::{Reading, Used};
use vstack_traffic::{Helper, Row};

use crate::apps;

/// How often to look for the program of a connection. Some are hidden, and looking takes the most time of all.
const TRIES: u8 = 3;

/// The apps of so many sockets are remembered, also if they are quiet.
const SOCKETS: usize = 4 << 10;

pub struct Traffic {
    /// Nothing if it isn't installed, or ended.
    helper: Option<Helper>,
    /// The keys in `apps` for the sockets that it told about, by the numbers that the kernel gives them. Nothing for
    /// those that are of no app.
    sockets: HashMap<u64, Option<String>>,
    /// The control groups by their numbers. Nothing for those that are gone.
    groups: HashMap<u64, Option<String>>,
    /// Nothing if the kernel doesn't tell. It isn't asked again until the module is turned on again.
    connections: Option<OwnedFd>,
    user: u32,
    /// Without the helper: those that are open, by the number that the kernel gives them.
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
        let helper = Helper::start().inspect_err(|error| {
            eprintln!("vstack: only TCP is counted for each app, without the helper vstack-traffic: {error}");
        });
        Self {
            helper: helper.ok(),
            sockets: HashMap::new(),
            groups: HashMap::new(),
            connections: connections.inspect_err(|error| cant_tell(&(*error).into())).ok(),
            user: rustix::process::getuid().as_raw(),
            known: HashMap::new(),
            apps: HashMap::new(),
            processes: Vec::new(),
            is_first: true,
        }
    }

    /// Give every app what its sockets carried since the last time, over TCP and all else.
    fn count_all(&mut self, rows: &[Row]) {
        if rows.iter().any(|row| !self.sockets.contains_key(&row.socket)) {
            self.look_up(rows);
        }
        for row in rows {
            if let Some(Some(app)) = self.sockets.get(&row.socket)
                && let Some(app) = self.apps.get_mut(app)
            {
                app.down += row.down;
                app.up += row.up;
            }
        }
        if self.sockets.len() > SOCKETS {
            let active: HashSet<u64> = rows.iter().map(|row| row.socket).collect();
            self.sockets.retain(|socket, _| active.contains(socket));
        }
    }

    /// Find the apps of new sockets.
    fn look_up(&mut self, rows: &[Row]) {
        let new: Vec<&Row> = rows.iter().filter(|row| !self.sockets.contains_key(&row.socket)).collect();
        let open = self.connections.as_ref().and_then(|socket| sockets(socket).ok()).unwrap_or_default();
        let open: HashMap<u64, Owner> = open.into_iter().map(|owner| (owner.number, owner)).collect();
        let own = new.iter().filter_map(|row| open.get(&row.socket));
        let own = own.filter(|owner| owner.user == self.user && owner.inode != 0);
        let found: HashMap<u64, u32> = {
            let wanted = own.map(|owner| (owner.inode, owner.number)).collect();
            self.find(wanted).into_iter().collect()
        };
        for row in new {
            // The helper doesn't know the user of a connection that somebody else began.
            let user = open.get(&row.socket).map_or(row.user, |owner| owner.user.into());
            let app = match found.get(&row.socket) {
                Some(process) => Some(app_of(*process)),
                // Closed by now, or of another user.
                None => self.group(row.group).and_then(|group| app_in(&group, user, self.user.into())),
            };
            let id = app.map(|app| {
                let id = app.id.clone();
                self.apps.entry(id.clone()).or_insert(app);
                id
            });
            self.sockets.insert(row.socket, id);
        }
    }

    /// The path of a control group, such as `/system.slice/NetworkManager.service`.
    fn group(&mut self, number: u64) -> Option<String> {
        if !self.groups.contains_key(&number) {
            self.groups = groups().into_iter().map(|(number, path)| (number, Some(path))).collect();
            self.groups.entry(number).or_default();
        }
        self.groups[&number].clone()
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
    fn app_traffic(&self) -> Option<&'static str> {
        if self.helper.is_some() { Some("kernel") } else { self.connections.as_ref().map(|_| "tcp") }
    }

    fn read(&mut self) -> Option<Reading> {
        let rows = self.helper.as_mut().map(Helper::read);
        // At the same moment: finding the apps may take a while, and an app can't use more than all together.
        let (text, at) = (fs::read_to_string("/proc/net/dev").ok()?, Instant::now());
        match rows {
            Some(Ok(rows)) => self.count_all(&rows),
            Some(Err(error)) => {
                eprintln!("vstack: only TCP is counted for each app from now on: {error}");
                self.helper = None;
            }
            None => {}
        }
        if self.helper.is_none()
            && let Some(socket) = &self.connections
        {
            match connections(socket) {
                Ok(connections) => self.count(connections),
                Err(error) => {
                    cant_tell(&error);
                    self.connections = None;
                }
            }
        }
        // Not those of a VPN or a container: what they carry goes through a real one too.
        let (down, up) = sum(&text, |name| Path::new("/sys/class/net").join(name).join("device").exists());
        let is_known = self.helper.is_some() || self.connections.is_some();
        let apps = is_known.then(|| self.apps.values().cloned().collect());
        Some(Reading { at, down, up, networks: networks(&text), apps })
    }
}

fn cant_tell(error: &io::Error) {
    // After an update of the kernel it can't load what this needs any more.
    eprintln!(
        "vstack: the network use of each app isn't known, perhaps until a restart of the computer: {error}"
    );
}

/// Each network with the bytes down and up, also a VPN. Not those between containers and this computer.
fn networks(text: &str) -> Vec<(String, u64, u64)> {
    let rows = text.lines().filter_map(|line| {
        let (name, numbers) = line.split_once(':')?;
        let name = name.trim();
        let numbers: Vec<u64> = numbers.split_whitespace().map_while(|number| number.parse().ok()).collect();
        let (down, up) = (*numbers.first()?, *numbers.get(8)?);
        let is = |starts: &[&str]| starts.iter().any(|start| name.starts_with(start));
        if name == "lo" || is(&["veth", "docker", "br-", "virbr", "vnet", "podman"]) || down + up == 0 {
            return None;
        }
        let kind = if is(&["wl"]) {
            "Wi-Fi"
        } else if is(&["en", "eth"]) {
            tr!("Cable")
        } else if is(&["tun", "tap", "wg", "ppp", "proton", "tailscale"]) {
            "VPN"
        } else if is(&["ww"]) {
            tr!("Mobile")
        } else {
            return Some((name.to_string(), down, up));
        };
        Some((format!("{kind} ({name})"), down, up))
    });
    rows.collect()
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
const UDP: u8 = 17;
const INFO: u16 = 2;
/// Not those that wait for one, or are only remembered after their end: they carry nothing.
const STATES: u32 = !(1 << 10 | 1 << 6 | 1 << 12);

/// Whose socket it is.
#[derive(Debug, PartialEq)]
struct Owner {
    number: u64,
    /// 0 once its process has closed it.
    inode: u32,
    user: u32,
}

/// All TCP connections of the computer.
fn connections(socket: &OwnedFd) -> io::Result<Vec<Connection>> {
    ask(socket, TCP, STATES, connection)
}

/// All sockets of the computer. Those of UDP mostly have no connection.
fn sockets(socket: &OwnedFd) -> io::Result<Vec<Owner>> {
    let mut found = ask(socket, TCP, STATES, owner)?;
    found.extend(ask(socket, UDP, u32::MAX, owner)?);
    Ok(found)
}

fn ask<T>(
    socket: &OwnedFd,
    protocol: u8,
    states: u32,
    read: impl Fn(&[u8]) -> Option<T>,
) -> io::Result<Vec<T>> {
    let mut found = Vec::new();
    let mut answer = vec![0; 64 << 10];
    for family in [AddressFamily::INET, AddressFamily::INET6] {
        net::send(socket, &request(family.as_raw() as u8, protocol, states), SendFlags::empty())?;
        loop {
            let (length, _) = net::recv(socket, answer.as_mut_slice(), RecvFlags::empty())?;
            if length == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            if parse(&answer[..length], &mut found, &read)? {
                break;
            }
        }
    }
    Ok(found)
}

fn request(family: u8, protocol: u8, states: u32) -> Vec<u8> {
    let length = HEADER + 56;
    let mut request = Vec::with_capacity(length);
    request.extend((length as u32).to_ne_bytes());
    request.extend(BY_FAMILY.to_ne_bytes());
    request.extend(DUMP.to_ne_bytes());
    request.extend([0; 8]);
    request.extend([family, protocol, 1 << (INFO - 1), 0]);
    request.extend(states.to_ne_bytes());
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
fn parse<T>(mut data: &[u8], found: &mut Vec<T>, read: impl Fn(&[u8]) -> Option<T>) -> io::Result<bool> {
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
            BY_FAMILY => found.extend(read(message)),
            _ => {}
        }
        data = cut(data, length);
    }
    Ok(false)
}

fn owner(message: &[u8]) -> Option<Owner> {
    let small = |at| bytes(message, at).map(u32::from_ne_bytes);
    Some(Owner { number: number(message, 44)?, user: small(64)?, inode: small(68)? })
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

/// Its use is still 0.
pub fn app_of(process: u32) -> Used {
    let groups = fs::read_to_string(format!("/proc/{process}/cgroup")).unwrap_or_default();
    let file = fs::read_link(format!("/proc/{process}/exe")).unwrap_or_default();
    let program = file.file_name().and_then(|name| name.to_str()).unwrap_or_default();
    // An update may have replaced it.
    let program = program.strip_suffix(" (deleted)").unwrap_or(program).to_string();
    let group = groups.lines().find_map(|line| line.strip_prefix("0::"));
    for id in group
        .and_then(group_app)
        .into_iter()
        .chain(Some(program.clone()).filter(|program| !program.is_empty()))
    {
        if let Some(app) = installed(id) {
            return app;
        }
    }
    called(if program.is_empty() { format!("Process {process}") } else { program })
}

fn called(name: String) -> Used {
    Used { id: name.clone(), name, ..Used::default() }
}

/// Nothing if it has no desktop file.
fn installed(id: String) -> Option<Used> {
    let entry = apps::entry(&id)?;
    let get = |key| apps::value(&entry, key).unwrap_or_default().to_string();
    let name = Some(get("Name")).filter(|name| !name.is_empty()).unwrap_or_else(|| id.clone());
    Some(Used { icon: get("Icon"), id, name, ..Used::default() })
}

/// The app that had a socket, if only its control group and its user are known. Nothing if that isn't certain.
fn app_in(group: &str, user: u64, own: u64) -> Option<Used> {
    if let Some(service) = service(group) {
        return Some(called(service));
    }
    // Such as `sudo pacman` in a terminal.
    if user != own
        && let Some(name) = only_program(programs(group, user))
    {
        return Some(called(name));
    }
    group_app(group).and_then(installed)
}

/// A service of the system.
fn service(group: &str) -> Option<String> {
    let unit = group.strip_prefix("/system.slice/")?.rsplit('/').next()?.strip_suffix(".service")?;
    Some(unescape(unit.split_once('@').map_or(unit, |(unit, _)| unit))).filter(|name| !name.is_empty())
}

/// What a user runs in a control group.
fn programs(group: &str, user: u64) -> Vec<String> {
    let processes = fs::read_to_string(format!("{GROUPS}{group}/cgroup.procs")).unwrap_or_default();
    let name = |process: &str| {
        let about = fs::read_to_string(format!("/proc/{process}/status")).ok()?;
        let value = |key| about.lines().find_map(|line| line.strip_prefix(key)).map(str::trim);
        // The second one is what it may do now.
        let is_theirs = value("Uid:")?.split_whitespace().nth(1)?.parse() == Ok(user);
        is_theirs.then(|| value("Name:").unwrap_or_default().to_string())
    };
    processes.lines().filter_map(name).collect()
}

/// Nothing if it could be several. Those that only start others don't count.
fn only_program(mut names: Vec<String>) -> Option<String> {
    names.retain(|name| {
        !["sudo", "sudo-rs", "su", "doas", "sh", "bash", "zsh", "fish"].contains(&name.as_str())
    });
    names.sort();
    names.dedup();
    names.pop().filter(|name| names.is_empty() && !name.is_empty())
}

const GROUPS: &str = "/sys/fs/cgroup";

/// The paths of all control groups. The number of one is that of its folder.
fn groups() -> HashMap<u64, String> {
    let mut found = HashMap::new();
    let mut left = vec![PathBuf::from(GROUPS)];
    while let Some(folder) = left.pop() {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                let path = entry.path();
                if let Some(group) = path.to_str().and_then(|path| path.strip_prefix(GROUPS)) {
                    found.insert(entry.ino(), group.to_string());
                }
                left.push(path);
            }
        }
    }
    found
}

/// The app that a process was started for, from its control group. Those of a terminal have groups of their own, so
/// that they are not all called like that. See "Desktop environments" in the documentation of systemd.
fn group_app(path: &str) -> Option<String> {
    let unit = path.rsplit('/').next()?;
    let id = if let Some(unit) = unit.strip_suffix(".scope") {
        if let Some(pid) = unit.strip_prefix("app-ghostty-surface-transient-")
            && !pid.is_empty()
            && pid.bytes().all(|byte| byte.is_ascii_digit())
        {
            return Some("com.mitchellh.ghostty".into());
        }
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
        assert_eq!(networks(text), [("Wi-Fi (wlan0)".into(), 100, 20), ("Cable (enp3s0)".into(), 3, 4)]);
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
        assert!(!parse(&answer, &mut found, connection).unwrap());
        assert_eq!(
            found,
            [
                Connection { number: 5, inode: 77, user: 1000, down: 300, up: 20 },
                Connection { number: 9, inode: 77, user: 1000, down: 4, up: 5 },
            ],
            "without those inside the computer"
        );
        assert!(parse(&packet(DONE, &0_i32.to_ne_bytes()), &mut found, connection).unwrap());
        let refused = parse(&packet(ERROR, &(-2_i32).to_ne_bytes()), &mut found, connection).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::NotFound);
        for end in 0..answer.len() {
            let _ = parse(&answer[..end], &mut found, connection); // no panic if something is missing
        }
    }

    #[test]
    fn closed_connections_still_count() {
        let mut traffic = Traffic {
            helper: None,
            sockets: HashMap::new(),
            groups: HashMap::new(),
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
        let app = |unit: &str| group_app(&format!("/user.slice/app.slice/{unit}"));
        let is = |id: &str| Some(id.to_string());
        assert_eq!(
            app("app-com.google.Chrome.slice/app-com.google.Chrome-441028.scope"),
            is("com.google.Chrome")
        );
        assert_eq!(app("app-com.microsoft.VSCode@7d81a5bc.service"), is("com.microsoft.VSCode"));
        assert_eq!(app("app-flatpak-org.mozilla.firefox-12.scope"), is("org.mozilla.firefox"));
        assert_eq!(app("app-my\\x2dapp@autostart.service"), is("my-app"));
        assert_eq!(app("app-ghostty-surface-transient-183622.scope"), is("com.mitchellh.ghostty"));
        assert_eq!(app("dbus-:1.2-org.kde.kdeconnect@0.service"), is("org.kde.kdeconnect"));
        assert_eq!(app("app-org.kde.konsole-9.scope/tab(12).scope"), None);
        assert_eq!(app("plasma-plasmashell.service"), None);
    }

    #[test]
    fn sockets_that_the_helper_tells_about_count() {
        let mut traffic = Traffic {
            helper: None,
            sockets: HashMap::from([(1, Some("a".into())), (2, None)]),
            groups: HashMap::from([
                (7, Some("/system.slice/NetworkManager.service".into())),
                (8, Some("/user.slice/unknown.scope".into())),
            ]),
            connections: None,
            user: 1000,
            known: HashMap::new(),
            apps: HashMap::from([("a".into(), Used { id: "a".into(), ..Used::default() })]),
            processes: Vec::new(),
            is_first: false,
        };
        let row = |socket, group, down| Row { socket, group, user: 0, down, up: 1 };
        traffic.count_all(&[row(1, 8, 100), row(2, 8, 50), row(3, 7, 30), row(4, 8, 9)]);
        traffic.count_all(&[row(1, 8, 100), row(3, 7, 30)]);
        let used = |app: &str| (traffic.apps[app].down, traffic.apps[app].up);
        assert_eq!((used("a"), used("NetworkManager")), ((200, 2), (60, 2)));
        assert_eq!(traffic.apps.len(), 2, "the others are of no app that is known");
        assert_eq!(traffic.sockets[&4], None, "it isn't looked up again");
    }

    #[test]
    fn only_a_certain_name_is_used() {
        let only = |names: &[&str]| only_program(names.iter().map(|name| name.to_string()).collect());
        assert_eq!(only(&["sudo", "pacman", "pacman"]).as_deref(), Some("pacman"));
        assert_eq!(only(&["curl", "wget"]), None);
        assert_eq!(only(&["sudo", "bash"]), None);
        assert_eq!(service("/system.slice/systemd-resolved.service").as_deref(), Some("systemd-resolved"));
        assert_eq!(service("/system.slice/system-a.slice/a@1.service").as_deref(), Some("a"));
        assert_eq!(service("/user.slice/a.service"), None);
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
