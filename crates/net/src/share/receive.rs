//! What other devices may ask this computer for: who it is, and whether they may send something. Only one of them can
//! send at a time, and only what was accepted.

use std::collections::HashMap;
use std::io::{self, BufReader, ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use ring::digest::{Context, SHA256};
use serde::Deserialize;
use serde_json::json;
use vstack_logic::share::{End, INCOMING, MAX_FILES, Told, alias, message, place};

use super::http::{self, Body, Wire};
use super::save::{self, Folder, Part, random};
use super::send::{TELL, tell_cancelled};
use super::tls::hex;
use super::{Found, Hub, Info, PATIENCE, PORT, find, lock};

const MAX_CONNECTIONS: usize = 64;
/// Of the list of files. Each is a few hundred bytes.
const MAX_LIST: u64 = 8_000_000;
/// Nobody decided for so long, so the answer is no.
const DECIDE: Duration = Duration::from_secs(300);
/// How soon a decision is noticed.
const ASK: Duration = Duration::from_millis(150);
/// For how long nothing may come before the other device counts as gone.
const SILENCE: Duration = Duration::from_secs(40);
/// Before a file that came damaged is given up.
const TRIES: u32 = 3;
/// How many names are told.
const NAMES: usize = 5;

/// What one device sends or wants to send.
pub struct Session {
    pub id: u64,
    /// Only the other device knows it, and only once this was accepted.
    secret: String,
    from: Found,
    is_accepted: AtomicBool,
    answer: Mutex<Option<bool>>,
    is_over: AtomicBool,
    files: Mutex<HashMap<String, Expected>>,
    folder: Mutex<Folder>,
    paths: Mutex<Vec<PathBuf>>,
    done: AtomicU64,
    bytes: u64,
    told: Mutex<Instant>,
    /// When something came last.
    alive: Mutex<Instant>,
}

struct Expected {
    name: String,
    bytes: u64,
    sha256: Option<String>,
    token: String,
    state: State,
    tries: u32,
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Waits,
    Comes,
    Done,
    Failed,
}

#[derive(Deserialize)]
struct Asked {
    info: Info,
    files: HashMap<String, About>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct About {
    file_name: String,
    size: u64,
    #[serde(default)]
    file_type: String,
    #[serde(default)]
    sha256: Option<String>,
    #[serde(default)]
    preview: Option<String>,
}

impl Session {
    /// Where its files go.
    pub fn root(&self) -> PathBuf {
        lock(&self.folder).root().into()
    }
}

/// Wait for others. Returns the port.
pub fn listen(hub: &Arc<Hub>) -> io::Result<u16> {
    let bind = |port| TcpListener::bind((Ipv4Addr::UNSPECIFIED, port));
    let mut listener = bind(PORT);
    // One of us that just ended may still have it.
    for _ in 0..5 {
        if listener.is_err() {
            thread::sleep(Duration::from_millis(100));
            listener = bind(PORT);
        }
    }
    // Otherwise it is the LocalSend app. Those that find us are told another port.
    let listener = listener.or_else(|_| bind(0))?;
    let port = listener.local_addr()?.port();
    hub.port.store(port, Ordering::Relaxed);
    let hub = hub.clone();
    thread::spawn(move || {
        let connections = Arc::new(AtomicUsize::new(0));
        for socket in listener.incoming() {
            let Ok(socket) = socket else {
                thread::sleep(Duration::from_millis(100)); // too many are open
                continue;
            };
            let Some(address) = peer(&socket).filter(|&address| find::is_near(address)) else { continue };
            if connections.fetch_add(1, Ordering::Relaxed) >= MAX_CONNECTIONS {
                connections.fetch_sub(1, Ordering::Relaxed);
                continue;
            }
            let (hub, connections) = (hub.clone(), connections.clone());
            thread::spawn(move || {
                let _ = serve(&hub, socket, address); // it went away
                connections.fetch_sub(1, Ordering::Relaxed);
            });
        }
    });
    Ok(port)
}

fn peer(socket: &TcpStream) -> Option<Ipv4Addr> {
    match socket.peer_addr().ok()?.ip() {
        IpAddr::V4(address) => Some(address),
        IpAddr::V6(address) => address.to_ipv4_mapped(),
    }
}

fn serve(hub: &Arc<Hub>, socket: TcpStream, address: Ipv4Addr) -> io::Result<()> {
    socket.set_read_timeout(Some(PATIENCE))?;
    socket.set_write_timeout(Some(PATIENCE))?;
    socket.set_nodelay(true)?;
    let mut wire = BufReader::new(hub.identity.accept(socket)?);
    let head = http::read_head(&mut wire)?;
    let (method, path, query) = http::target(&head.first).ok_or(ErrorKind::InvalidData)?;
    let get = |name: &str| query.iter().find(|(known, _)| known == name).map(|(_, value)| value.as_str());
    let own = || serde_json::to_string(&hub.info()).unwrap_or_default();
    let (status, body) = match (method, path.strip_prefix("/api/localsend/v2/").unwrap_or_default()) {
        ("GET", "info") => (200, own()),
        ("POST", "register") => {
            let info = Body::of(&head, &mut wire)?.text(16 * 1024)?;
            if let Ok(info) = serde_json::from_slice(&info) {
                hub.found(address, info);
            }
            (200, own())
        }
        ("POST", "prepare-upload") => {
            let asked = Body::of(&head, &mut wire)?.text(MAX_LIST)?;
            match serde_json::from_slice(&asked) {
                Ok(asked) => prepare(hub, &mut wire, address, asked),
                Err(_) => refuse(400, "Invalid body"),
            }
        }
        ("POST", "upload") => {
            let body = Body::of(&head, &mut wire)?;
            match (get("sessionId"), get("fileId"), get("token")) {
                (Some(session), Some(file), Some(token)) => upload(hub, body, address, session, file, token),
                _ => refuse(400, "Missing parameters"),
            }
        }
        ("POST", "cancel") => {
            cancelled(hub, address, get("sessionId"));
            (200, String::new())
        }
        _ => refuse(404, "Not found"),
    };
    http::answer(wire.into_inner(), status, &body);
    Ok(())
}

fn refuse(status: u16, reason: &str) -> (u16, String) {
    (status, json!({"message": reason}).to_string())
}

/// Ask whether this may come, and wait for the answer.
fn prepare(hub: &Arc<Hub>, wire: &mut BufReader<Wire>, address: Ipv4Addr, asked: Asked) -> (u16, String) {
    static NEXT: AtomicU64 = AtomicU64::new(INCOMING);
    if !hub.is_receiving() {
        return refuse(403, "Receiving is turned off");
    }
    if asked.files.is_empty() || asked.files.len() > MAX_FILES {
        return refuse(400, "No files, or too many");
    }
    let bytes = asked.files.values().fold(0, |sum: u64, file| sum.saturating_add(file.size));
    let mut abouts: Vec<_> = asked.files.values().collect();
    abouts.sort_by(|a, b| a.file_name.cmp(&b.file_name));
    let text = match abouts[..] {
        [file] => message(&file.file_type, file.size, file.preview.as_deref()).map(str::to_string),
        _ => None,
    };
    let from = alias(&asked.info.alias);
    let root = hub.root();
    if text.is_none() && !save::has_room(&root, bytes) {
        hub.tell(&Told::Refused { from, bytes });
        return refuse(403, "Not enough room");
    }
    let names = abouts.iter().take(NAMES).filter_map(|file| place(&file.file_name).pop()).collect();
    let count = abouts.len();
    let Ok(secret) = random() else { return refuse(500, "") };
    let mut files = HashMap::new();
    for (id, about) in asked.files {
        let Ok(token) = random() else { return refuse(500, "") };
        let About { file_name: name, size: bytes, sha256, .. } = about;
        files.insert(id, Expected { name, bytes, sha256, token, state: State::Waits, tries: 0 });
    }
    let session = Arc::new(Session {
        id: NEXT.fetch_add(1, Ordering::Relaxed),
        secret,
        from: Found { address, info: asked.info, seen: Instant::now() },
        is_accepted: AtomicBool::new(false),
        answer: Mutex::default(),
        is_over: AtomicBool::new(false),
        files: Mutex::new(files),
        folder: Mutex::new(Folder::new(&root)),
        paths: Mutex::default(),
        done: AtomicU64::new(0),
        bytes,
        told: Mutex::new(Instant::now()),
        alive: Mutex::new(Instant::now()),
    });
    {
        let mut current = lock(&hub.session);
        if current.is_some() {
            return refuse(409, "Blocked by another session");
        }
        *current = Some(session.clone());
    }
    let is_text = text.is_some();
    hub.tell(&Told::Asked { id: session.id, from, names, count, bytes, text });
    match decision(&session, wire) {
        Some(true) if is_text => {
            end(hub, &session, End::Done);
            (204, String::new())
        }
        Some(true) => {
            let tokens: HashMap<String, String> =
                lock(&session.files).iter().map(|(id, file)| (id.clone(), file.token.clone())).collect();
            *lock(&session.alive) = Instant::now();
            session.is_accepted.store(true, Ordering::Relaxed);
            let (hub, watched) = (hub.clone(), session.clone());
            thread::spawn(move || watch(&hub, &watched));
            (200, json!({"sessionId": session.secret, "files": tokens}).to_string())
        }
        Some(false) => {
            end(hub, &session, End::Declined);
            refuse(403, "Rejected")
        }
        None => {
            end(hub, &session, End::Stopped);
            refuse(403, "Cancelled")
        }
    }
}

/// Nothing if the other device doesn't wait any more.
fn decision(session: &Session, wire: &mut BufReader<Wire>) -> Option<bool> {
    let begun = Instant::now();
    wire.get_ref().socket().set_read_timeout(Some(ASK)).ok()?;
    let answer = loop {
        if let Some(answer) = *lock(&session.answer) {
            break Some(answer);
        }
        if session.is_over.load(Ordering::Relaxed) {
            break None;
        }
        if begun.elapsed() > DECIDE {
            break Some(false);
        }
        // It has nothing more to say until it hears from us, except that it goes away.
        match wire.read(&mut [0]) {
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            _ => break None,
        }
    };
    wire.get_ref().socket().set_read_timeout(Some(PATIENCE)).ok()?;
    answer
}

/// The user decided.
pub fn decide(hub: &Hub, id: u64, accept: bool, folder: Option<PathBuf>) {
    if let Some(session) = lock(&hub.session).as_ref().filter(|session| session.id == id) {
        if let Some(folder) = folder.filter(|_| accept && lock(&session.answer).is_none()) {
            if !save::has_room(&folder, session.bytes) {
                return hub.tell(&Told::Full { id });
            }
            *lock(&session.folder) = Folder::new(&folder);
        }
        lock(&session.answer).get_or_insert(accept);
    }
}

/// The user doesn't want it any more.
pub fn cancel(hub: &Arc<Hub>, id: u64) {
    let Some(session) = lock(&hub.session).clone().filter(|session| session.id == id) else { return };
    if !session.is_accepted.load(Ordering::Relaxed) {
        return decide(hub, id, false, None);
    }
    end(hub, &session, End::Cancelled);
    let hub = hub.clone();
    thread::spawn(move || {
        let fingerprint = &session.from.info.fingerprint;
        tell_cancelled(&hub, &session.from, fingerprint, &session.secret);
    });
}

/// The other device doesn't want to send any more, or to receive what we send.
fn cancelled(hub: &Hub, address: Ipv4Addr, secret: Option<&str>) {
    let session = lock(&hub.session).clone().filter(|session| {
        // It doesn't know the secret before it was accepted.
        let is_meant = match secret {
            Some(secret) => secret == session.secret,
            None => !session.is_accepted.load(Ordering::Relaxed),
        };
        session.from.address == address && is_meant
    });
    if let Some(session) = session {
        if session.is_accepted.load(Ordering::Relaxed) {
            end(hub, &session, End::Stopped);
        } else {
            session.is_over.store(true, Ordering::Relaxed);
        }
    } else if let Some(secret) = secret {
        lock(&hub.sends).values().for_each(|sending| sending.stop(secret));
    }
}

/// End it, if it hasn't ended yet. What comes for it after that is thrown away.
fn end(hub: &Hub, session: &Session, how: End) {
    let is_current = lock(&hub.session).take_if(|current| current.id == session.id).is_some();
    session.is_over.store(true, Ordering::Relaxed);
    if is_current {
        hub.tell(&Told::Ended { id: session.id, how, paths: lock(&session.paths).clone() });
    }
}

/// The other device may just vanish between two files.
fn watch(hub: &Hub, session: &Session) {
    while !session.is_over.load(Ordering::Relaxed) {
        if lock(&session.alive).elapsed() > SILENCE {
            return end(hub, session, End::Stopped);
        }
        thread::sleep(Duration::from_secs(1));
    }
}

fn upload(hub: &Hub, body: Body, address: Ipv4Addr, secret: &str, id: &str, token: &str) -> (u16, String) {
    let session = lock(&hub.session).clone().filter(|session| {
        session.is_accepted.load(Ordering::Relaxed)
            && session.secret == secret
            && session.from.address == address
    });
    let stranger = || refuse(403, "Invalid token or IP address");
    let Some(session) = session else { return stranger() };
    let (name, bytes, sha256) = {
        let mut files = lock(&session.files);
        let Some(file) = files.get_mut(id).filter(|file| file.token == token && file.state == State::Waits)
        else {
            return stranger();
        };
        file.state = State::Comes;
        file.tries += 1;
        (file.name.clone(), file.bytes, file.sha256.clone())
    };
    let mut came = 0;
    let result = save(hub, &session, body, &name, bytes, sha256.as_deref(), &mut came);
    let state = match &result {
        Ok(()) => State::Done,
        Err(Trouble::Damaged) => State::Waits,
        Err(_) => State::Failed,
    };
    if state != State::Done {
        session.done.fetch_sub(came, Ordering::Relaxed);
    }
    let (is_over, has_failed) = {
        let mut files = lock(&session.files);
        if let Some(file) = files.get_mut(id) {
            file.state = if state == State::Waits && file.tries >= TRIES { State::Failed } else { state };
        }
        (
            files.values().all(|file| matches!(file.state, State::Done | State::Failed)),
            files.values().any(|file| file.state == State::Failed),
        )
    };
    if let Err(Trouble::Here(error)) = &result {
        // The other files wouldn't fit or be allowed either.
        end(hub, &session, End::Failed(error.to_string()));
    } else if is_over {
        end(hub, &session, if has_failed { End::Stopped } else { End::Done });
    }
    match result {
        Ok(()) => (200, String::new()),
        Err(Trouble::Damaged) => refuse(422, "Checksum mismatch"),
        Err(_) => refuse(500, "The file could not be saved"),
    }
}

enum Trouble {
    /// It can't be written.
    Here(io::Error),
    /// It didn't come, or not what was announced.
    There,
    Damaged,
}

fn save(
    hub: &Hub,
    session: &Session,
    mut body: Body,
    name: &str,
    bytes: u64,
    sha256: Option<&str>,
    came: &mut u64,
) -> Result<(), Trouble> {
    let (part, mut file) = Part::new(&session.root()).map_err(Trouble::Here)?;
    let mut sum = sha256.filter(|sum| !sum.is_empty()).map(|sum| (sum, Context::new(&SHA256)));
    let mut buffer = vec![0; 128 * 1024];
    loop {
        let read = body.read(&mut buffer).map_err(|_| Trouble::There)?;
        if session.is_over.load(Ordering::Relaxed) {
            return Err(Trouble::There);
        }
        if read == 0 {
            break;
        }
        *came += read as u64;
        session.done.fetch_add(read as u64, Ordering::Relaxed);
        if *came > bytes {
            return Err(Trouble::There); // more than was accepted
        }
        file.write_all(&buffer[..read]).map_err(Trouble::Here)?;
        if let Some((_, sum)) = &mut sum {
            sum.update(&buffer[..read]);
        }
        let now = Instant::now();
        *lock(&session.alive) = now;
        let mut told = lock(&session.told);
        if now.duration_since(*told) >= TELL {
            *told = now;
            let done = session.done.load(Ordering::Relaxed);
            hub.tell(&Told::Moving { id: session.id, done, bytes: session.bytes });
        }
    }
    if *came != bytes {
        return Err(Trouble::There);
    }
    if sum.is_some_and(|(expected, sum)| !hex(sum.finish().as_ref()).eq_ignore_ascii_case(expected)) {
        return Err(Trouble::Damaged);
    }
    drop(file);
    let path = lock(&session.folder).keep(part, name).map_err(Trouble::Here)?;
    let mut paths = lock(&session.paths);
    if !paths.contains(&path) {
        paths.push(path);
    }
    Ok(())
}
