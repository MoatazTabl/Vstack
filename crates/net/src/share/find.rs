//! How devices find each other: each says in a group of the network that it is there, and the others then tell it who
//! they are. If nothing comes, because a firewall or the router holds it back, every address nearby is asked.

use std::io::{self, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use if_addrs::{IfAddr, get_if_addrs};
use socket2::{Domain, Protocol, SockAddr, Socket, Type};

use super::http::{self, Body, Wire};
use super::{Found, Hub, Info, PORT, lock};

const GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 167);
/// One message is lost easily.
const PAUSES: [Duration; 3] =
    [Duration::from_millis(50), Duration::from_millis(400), Duration::from_millis(1200)];
/// How long to wait before asking every address.
const ANSWERS: Duration = Duration::from_millis(600);
/// How long until everything is asked again, while the list is open.
const ROUND: Duration = Duration::from_secs(8);
const LOOK: Duration = Duration::from_millis(200);
/// Networks may come and go while others can send to us.
const NETWORKS: Duration = Duration::from_secs(60);
/// For a device that isn't far.
const NEAR: Duration = Duration::from_millis(1200);
const ASKERS: usize = 64;
/// Answers to others at the same time.
const MAX_ANSWERS: usize = 16;

/// The address of this computer in each network, and the mask of that.
fn networks() -> Vec<(Ipv4Addr, Ipv4Addr)> {
    let all = get_if_addrs().unwrap_or_default();
    let of = |loopback: bool| -> Vec<_> {
        let networks = all.iter().filter(|network| network.is_loopback() == loopback);
        networks
            .filter_map(|network| match &network.addr {
                IfAddr::V4(address) => Some((address.ip, address.netmask)),
                IfAddr::V6(_) => None,
            })
            .collect()
    };
    // Tests stay on this computer.
    let networks = if cfg!(test) { Vec::new() } else { of(false) };
    // Another program on this computer can still be reached.
    if networks.is_empty() { of(true) } else { networks }
}

/// Whether an address is in the local network. Nobody else is talked to.
pub fn is_near(address: Ipv4Addr) -> bool {
    address.is_private()
        || address.is_loopback()
        || address.is_link_local()
        || networks().iter().any(|&(own, mask)| address & mask == own & mask && mask != Ipv4Addr::UNSPECIFIED)
}

/// Say that we are there, so that others tell who they are.
pub fn announce(hub: &Hub) {
    for pause in PAUSES {
        thread::sleep(pause);
        announce_once(hub);
    }
}

fn announce_once(hub: &Hub) {
    if hub.port.load(Ordering::Relaxed) == 0 {
        return;
    }
    let info = Info { announce: Some(true), ..hub.info() };
    let message = serde_json::to_vec(&info).unwrap_or_default();
    for (address, _) in networks() {
        // Without a way into one network, there may be one into the next.
        let _ = send(address, &message);
    }
}

fn send(from: Ipv4Addr, message: &[u8]) -> io::Result<()> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.bind(&SocketAddr::from((from, 0)).into())?;
    socket.set_multicast_if_v4(&from)?;
    socket.set_multicast_ttl_v4(1)?;
    socket.send_to(message, &SockAddr::from(SocketAddr::from((GROUP, PORT)))).map(drop)
}

/// Hear when others say that they are there.
pub fn listen(hub: &Arc<Hub>) {
    let answers = Arc::new(AtomicUsize::new(0));
    loop {
        let networks = networks();
        match group(&networks) {
            Ok(socket) => hear(hub, &socket, &networks, &answers),
            Err(_) => thread::sleep(NETWORKS), // there is no network
        }
        if hub.is_receiving() {
            announce(hub);
        }
    }
}

fn group(networks: &[(Ipv4Addr, Ipv4Addr)]) -> io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    // The LocalSend app may listen too.
    socket.set_reuse_address(true)?;
    #[cfg(unix)]
    socket.set_reuse_port(true)?;
    socket.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, PORT)).into())?;
    let joined =
        networks.iter().filter(|(address, _)| socket.join_multicast_v4(&GROUP, address).is_ok()).count();
    if joined == 0 {
        return Err(io::ErrorKind::NetworkUnreachable.into());
    }
    socket.set_read_timeout(Some(NETWORKS))?;
    Ok(socket.into())
}

/// Until the networks are different.
fn hear(hub: &Arc<Hub>, socket: &UdpSocket, networks: &[(Ipv4Addr, Ipv4Addr)], answers: &Arc<AtomicUsize>) {
    let mut bytes = [0; 4096];
    let mut looked = Instant::now();
    loop {
        let heard = socket.recv_from(&mut bytes);
        if looked.elapsed() >= NETWORKS {
            if self::networks() != networks {
                return;
            }
            looked = Instant::now();
        }
        let Ok((length, SocketAddr::V4(from))) = heard else {
            thread::sleep(Duration::from_millis(50)); // some errors would come again at once
            continue;
        };
        let Ok(info) = serde_json::from_slice::<Info>(&bytes[..length]) else { continue };
        let is_own = info.fingerprint.eq_ignore_ascii_case(&hub.identity.fingerprint);
        // Only those who want to share something have to know about us, or about each other.
        if is_own || !(hub.is_looking() || hub.is_receiving()) || !is_near(*from.ip()) {
            continue;
        }
        let wants_answer = info.announce != Some(false);
        hub.found(*from.ip(), info.clone());
        if wants_answer && answers.fetch_add(1, Ordering::Relaxed) < MAX_ANSWERS {
            let (hub, answers) = (hub.clone(), answers.clone());
            thread::spawn(move || {
                let _ = greet(&hub, *from.ip(), info.port.unwrap_or(PORT), info.is_encrypted());
                answers.fetch_sub(1, Ordering::Relaxed);
            });
        } else if wants_answer {
            answers.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

/// Look for devices until something else is wanted.
pub fn look(hub: &Arc<Hub>, number: u64) {
    let goes_on = || hub.looks.load(Ordering::Relaxed) == number;
    let wait = |until: Instant| {
        while goes_on() && Instant::now() < until {
            thread::sleep(LOOK);
        }
        goes_on()
    };
    loop {
        let begun = Instant::now();
        announce(hub);
        if !wait(Instant::now() + ANSWERS) {
            return;
        }
        // Those that didn't say anything may be gone.
        let silent: Vec<_> = lock(&hub.devices)
            .iter()
            .filter(|(_, found)| found.seen < begun)
            .map(|(fingerprint, found)| (fingerprint.clone(), found.clone()))
            .collect();
        for (fingerprint, Found { address, info, seen }) in silent {
            if greet(hub, address, info.port.unwrap_or(PORT), info.is_encrypted()).is_none() {
                let mut devices = lock(&hub.devices);
                if devices.get(&fingerprint).is_some_and(|found| found.seen == seen) {
                    devices.remove(&fingerprint);
                    hub.show(&devices);
                }
            }
        }
        if lock(&hub.devices).is_empty() && goes_on() {
            ask_all(hub, &goes_on);
        }
        if !wait(begun + ROUND) {
            return;
        }
    }
}

/// Ask every address nearby whether there is a device.
fn ask_all(hub: &Hub, goes_on: &(impl Fn() -> bool + Sync)) {
    let own = networks();
    let mut addresses: Vec<Ipv4Addr> = own
        .iter()
        // Not in a network that isn't one of a home or an office.
        .filter(|(address, _)| address.is_private())
        .flat_map(|(address, _)| {
            let [a, b, c, _] = address.octets();
            (1..255).map(move |last| Ipv4Addr::new(a, b, c, last))
        })
        .filter(|address| own.iter().all(|(own, _)| own != address))
        .collect();
    addresses.dedup();
    addresses.truncate(4 * 254);
    let next = AtomicUsize::new(0);
    thread::scope(|scope| {
        for _ in 0..ASKERS.min(addresses.len()) {
            scope.spawn(|| {
                while let Some(&address) = addresses.get(next.fetch_add(1, Ordering::Relaxed))
                    && goes_on()
                {
                    let _ = greet(hub, address, PORT, true);
                }
            });
        }
    });
}

/// Tell a device about us. It then tells about itself.
fn greet(hub: &Hub, address: Ipv4Addr, port: u16, is_encrypted: bool) -> Option<()> {
    let socket = TcpStream::connect_timeout(&(address, port).into(), NEAR).ok()?;
    socket.set_read_timeout(Some(NEAR * 2)).ok()?;
    socket.set_write_timeout(Some(NEAR * 2)).ok()?;
    let (wire, fingerprint) = if is_encrypted {
        hub.identity.connect(socket, None).ok()?
    } else {
        (Wire::Plain(socket), String::new())
    };
    let mut wire = BufReader::new(wire);
    let own = serde_json::to_string(&hub.info()).ok()?;
    post(&mut wire, address, "register", &own).ok()?;
    let head = http::read_head(&mut wire).ok()?;
    if http::status(&head.first) != Some(200) {
        return None;
    }
    let body = Body::of(&head, &mut wire).ok()?.text(16 * 1024).ok()?;
    let info: Info = serde_json::from_slice(&body).ok()?;
    let fingerprint = if is_encrypted { fingerprint } else { info.fingerprint };
    let protocol = if is_encrypted { "https" } else { "http" };
    hub.found(address, Info { fingerprint, port: Some(port), protocol: Some(protocol.into()), ..info });
    Some(())
}

/// Send a request with this JSON.
pub fn post(to: &mut BufReader<Wire>, address: Ipv4Addr, path: &str, json: &str) -> io::Result<()> {
    let length = json.len();
    let head = format!(
        "POST /api/localsend/v2/{path} HTTP/1.1\r\nHost: {address}\r\nContent-Type: application/json\r\n\
         Content-Length: {length}\r\nConnection: close\r\n\r\n"
    );
    to.get_mut().write_all(head.as_bytes())?;
    to.get_mut().write_all(json.as_bytes())?;
    to.get_mut().flush()
}
