//! Sends files or a text to a device: first what it is about, and once someone accepts that there, every file.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufReader, ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Value, json};
use socket2::{SockRef, TcpKeepalive};
use vstack_logic::share::{End, MAX_FILES, MAX_TEXT, Told};

use super::find::post;
use super::http::{self, Body, Wire, encode};
use super::tls::Refusal;
use super::{Found, Hub, PATIENCE, PORT, lock};

const CONNECT: Duration = Duration::from_secs(5);
/// How often to tell how much was sent.
pub const TELL: Duration = Duration::from_millis(200);

/// One transfer, so that it can be ended from outside.
#[derive(Default)]
pub struct Sending {
    is_cancelled: AtomicBool,
    /// The other device doesn't want more.
    is_stopped: AtomicBool,
    /// The connection that is used now.
    socket: Mutex<Option<TcpStream>>,
    /// How the other device calls this, once it accepted.
    session: Mutex<Option<String>>,
}

impl Sending {
    pub fn cancel(&self) {
        self.is_cancelled.store(true, Ordering::Relaxed);
        self.hang_up();
    }

    /// If it is this one, the other device ended it.
    pub fn stop(&self, session: &str) {
        if lock(&self.session).as_deref() == Some(session) {
            self.is_stopped.store(true, Ordering::Relaxed);
            self.hang_up();
        }
    }

    fn hang_up(&self) {
        if let Some(socket) = &*lock(&self.socket) {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }

    /// Why it can't go on.
    fn end(&self, otherwise: End) -> End {
        if self.is_cancelled.load(Ordering::Relaxed) {
            End::Cancelled
        } else if self.is_stopped.load(Ordering::Relaxed) {
            End::Stopped
        } else {
            otherwise
        }
    }
}

enum Source {
    File(PathBuf),
    Text(String),
}

/// Something to send, and what the other device calls it.
struct Piece {
    name: String,
    bytes: u64,
    source: Source,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Accepted {
    session_id: String,
    /// What allows to send each file, by its number. Those that aren't wanted are missing.
    files: HashMap<String, String>,
}

pub fn send(
    hub: &Hub,
    id: u64,
    sending: &Sending,
    to: &str,
    files: &[PathBuf],
    text: Option<String>,
    pin: Option<&str>,
) -> End {
    let Some(found) = lock(&hub.devices).get(&to.to_uppercase()).cloned() else { return End::Unreachable };
    let pieces = match text {
        Some(text) => {
            vec![Piece { name: "Text.txt".into(), bytes: text.len() as u64, source: Source::Text(text) }]
        }
        None => match collect(files) {
            Ok(pieces) => pieces,
            Err(how) => return how,
        },
    };
    match try_send(hub, id, sending, &found, to, &pieces, pin) {
        Ok(()) => End::Done,
        Err(how) => {
            let how = sending.end(how);
            if let Some(session) = lock(&sending.session).take()
                && how != End::Stopped
            {
                tell_cancelled(hub, &found, to, &session);
            }
            how
        }
    }
}

fn try_send(
    hub: &Hub,
    id: u64,
    sending: &Sending,
    found: &Found,
    to: &str,
    pieces: &[Piece],
    pin: Option<&str>,
) -> Result<(), End> {
    let bytes = pieces.iter().map(|piece| piece.bytes).sum();
    let files: serde_json::Map<String, Value> = pieces
        .iter()
        .enumerate()
        .map(|(number, piece)| {
            let number = number.to_string();
            let mut file = json!({"id": number, "fileName": piece.name, "size": piece.bytes,
                "fileType": kind(&piece.name)});
            if let Source::Text(text) = &piece.source
                && text.len() <= MAX_TEXT
            {
                file["preview"] = text.as_str().into();
            }
            (number, file)
        })
        .collect();
    let request = json!({"info": hub.info(), "files": files}).to_string();
    let path = match pin {
        Some(pin) => format!("prepare-upload?pin={}", encode(pin)),
        None => "prepare-upload".into(),
    };
    let broken = |_| End::Stopped;
    let mut wire = connect(hub, sending, found, to)?;
    hub.tell(&Told::Moving { id, done: 0, bytes });
    post(&mut wire, found.address, &path, &request).map_err(broken)?;
    // Someone has to accept it there, which takes as long as it takes.
    let socket = wire.get_ref().socket();
    let _ = socket.set_read_timeout(None);
    let alive = TcpKeepalive::new().with_time(PATIENCE).with_interval(Duration::from_secs(5));
    let _ = SockRef::from(socket).set_tcp_keepalive(&alive);
    let head = http::read_head(&mut wire).map_err(broken)?;
    let _ = wire.get_ref().socket().set_read_timeout(Some(PATIENCE));
    let accepted: Accepted = match http::status(&head.first) {
        Some(204) => return Ok(()), // a text is there already
        Some(200) => {
            let body = Body::of(&head, &mut wire).and_then(|body| body.text(4_000_000)).map_err(broken)?;
            serde_json::from_slice(&body).map_err(|error| End::Failed(error.to_string()))?
        }
        Some(401) => return Err(End::Pin),
        Some(403) => return Err(End::Declined),
        Some(409) => return Err(End::Busy),
        Some(429) => return Err(End::Failed("HTTP 429".into())),
        _ => return Err(End::Failed(head.first)),
    };
    wire.into_inner().close();
    *lock(&sending.session) = Some(accepted.session_id.clone());
    let wanted: Vec<_> = pieces
        .iter()
        .enumerate()
        .filter_map(|(number, piece)| Some((number, piece, accepted.files.get(&number.to_string())?)))
        .collect();
    let mut progress = Progress {
        hub,
        id,
        done: 0,
        bytes: wanted.iter().map(|(_, piece, _)| piece.bytes).sum(),
        told: None,
    };
    for (number, piece, token) in wanted {
        let path = format!(
            "upload?sessionId={}&fileId={number}&token={}",
            encode(&accepted.session_id),
            encode(token)
        );
        upload(hub, sending, found, to, piece, &path, &mut progress)?;
    }
    *lock(&sending.session) = None;
    Ok(())
}

struct Progress<'a> {
    hub: &'a Hub,
    id: u64,
    done: u64,
    bytes: u64,
    told: Option<Instant>,
}

impl Progress<'_> {
    fn add(&mut self, bytes: usize) {
        self.done += bytes as u64;
        if self.told.is_none_or(|told| told.elapsed() >= TELL) {
            self.told = Some(Instant::now());
            self.hub.tell(&Told::Moving { id: self.id, done: self.done, bytes: self.bytes });
        }
    }
}

fn upload(
    hub: &Hub,
    sending: &Sending,
    found: &Found,
    to: &str,
    piece: &Piece,
    path: &str,
    progress: &mut Progress,
) -> Result<(), End> {
    let unreadable = || End::Unreadable(piece.name.clone());
    let mut source: Box<dyn Read> = match &piece.source {
        Source::Text(text) => Box::new(text.as_bytes()),
        Source::File(path) => Box::new(File::open(path).map_err(|_| unreadable())?.take(piece.bytes)),
    };
    let mut wire = connect(hub, sending, found, to)?;
    let head = format!(
        "POST /api/localsend/v2/{path} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/octet-stream\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n",
        found.address, piece.bytes
    );
    let mut left = piece.bytes;
    let mut buffer = vec![0; 128 * 1024];
    let mut result = wire.get_mut().write_all(head.as_bytes());
    while left > 0 && result.is_ok() {
        let read = source.read(&mut buffer).map_err(|_| unreadable())?;
        if read == 0 {
            return Err(unreadable()); // it became shorter
        }
        left -= read as u64;
        result = wire.get_mut().write_all(&buffer[..read]);
        progress.add(read);
        if sending.is_cancelled.load(Ordering::Relaxed) || sending.is_stopped.load(Ordering::Relaxed) {
            return Err(End::Stopped);
        }
    }
    // If it broke off, the other device may have said why.
    let _ = result.and_then(|()| wire.get_mut().flush());
    let head = http::read_head(&mut wire).map_err(|_| End::Stopped)?;
    match http::status(&head.first) {
        Some(200 | 204) => Ok(()),
        Some(403) => Err(End::Stopped),
        _ => Err(End::Failed(head.first)),
    }
}

fn connect(hub: &Hub, sending: &Sending, found: &Found, to: &str) -> Result<BufReader<Wire>, End> {
    let port = found.info.port.unwrap_or(PORT);
    let socket =
        TcpStream::connect_timeout(&(found.address, port).into(), CONNECT).map_err(|_| End::Unreachable)?;
    let _ = socket.set_nodelay(true);
    let _ = socket.set_read_timeout(Some(PATIENCE));
    let _ = socket.set_write_timeout(Some(PATIENCE));
    *lock(&sending.socket) = socket.try_clone().ok();
    // It may have been cancelled just before there was something to hang up.
    if sending.is_cancelled.load(Ordering::Relaxed) || sending.is_stopped.load(Ordering::Relaxed) {
        return Err(End::Stopped);
    }
    if !found.info.is_encrypted() {
        return Ok(BufReader::new(Wire::Plain(socket)));
    }
    match hub.identity.connect(socket, Some(to)) {
        Ok((wire, _)) => Ok(BufReader::new(wire)),
        Err(Refusal::Stranger) => Err(End::Stranger),
        Err(Refusal::Broken(error)) if error.kind() == ErrorKind::InvalidData => {
            Err(End::Failed(error.to_string()))
        }
        Err(Refusal::Broken(_)) => Err(End::Unreachable),
    }
}

/// The other device would wait for the rest.
pub fn tell_cancelled(hub: &Hub, found: &Found, to: &str, session: &str) {
    if let Ok(mut wire) = connect(hub, &Sending::default(), found, to) {
        let path = format!("cancel?sessionId={}", encode(session));
        if post(&mut wire, found.address, &path, "").is_ok() {
            let _ = http::read_head(&mut wire);
        }
    }
}

/// All files, also those in folders.
fn collect(paths: &[PathBuf]) -> Result<Vec<Piece>, End> {
    let mut pieces = Vec::new();
    for path in paths {
        let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        add(&mut pieces, path, name)?;
    }
    if pieces.is_empty() {
        // Only empty folders.
        let first = paths.first().map(|path| path.display().to_string()).unwrap_or_default();
        return Err(End::Unreadable(first));
    }
    Ok(pieces)
}

fn add(pieces: &mut Vec<Piece>, path: &Path, name: String) -> Result<(), End> {
    let unreadable = |_| End::Unreadable(name.clone());
    let about = fs::metadata(path).map_err(unreadable)?;
    if about.is_dir() {
        for entry in fs::read_dir(path).map_err(unreadable)? {
            let entry = entry.map_err(unreadable)?;
            // A link in a folder could lead back into it, or to something that nobody wanted to send.
            if entry.file_type().is_ok_and(|kind| kind.is_file() || kind.is_dir()) {
                add(pieces, &entry.path(), format!("{name}/{}", entry.file_name().to_string_lossy()))?;
            }
        }
        return Ok(());
    }
    if !about.is_file() {
        return Err(End::Unreadable(name)); // reading a device or a pipe may never end
    }
    File::open(path).map_err(unreadable)?; // better now than after others were sent
    if pieces.len() >= MAX_FILES {
        return Err(End::TooMany);
    }
    pieces.push(Piece { name, bytes: about.len(), source: Source::File(path.into()) });
    Ok(())
}

/// What the other device puts beside the name. Phones save pictures and films where such things belong.
fn kind(name: &str) -> &'static str {
    let extension = name.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase());
    match extension.as_deref().unwrap_or_default() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "avif" => "image/avif",
        "svg" => "image/svg+xml",
        "bmp" => "image/bmp",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "ogg" | "opus" => "audio/ogg",
        "flac" => "audio/flac",
        "wav" => "audio/wav",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "apk" => "application/vnd.android.package-archive",
        "txt" | "md" | "log" => "text/plain",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::super::save;
    use super::*;

    #[test]
    fn folders_are_sent_with_all_that_is_in_them() {
        let folder = save::tests::folder("collect");
        fs::create_dir_all(folder.join("Trip/day 1")).unwrap();
        fs::write(folder.join("Trip/day 1/a.jpg"), "abc").unwrap();
        fs::write(folder.join("Trip/b.txt"), "").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&folder, folder.join("Trip/loop")).unwrap();
        let mut pieces = collect(&[folder.join("Trip")]).ok().unwrap();
        pieces.sort_by(|a, b| a.name.cmp(&b.name));
        let names: Vec<_> = pieces.iter().map(|piece| (piece.name.as_str(), piece.bytes)).collect();
        assert_eq!(names, [("Trip/b.txt", 0), ("Trip/day 1/a.jpg", 3)]);
        assert_eq!(collect(&[folder.join("no")]).err(), Some(End::Unreadable("no".into())));
        fs::remove_dir_all(folder).unwrap();
    }
}
