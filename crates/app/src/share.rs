//! Sends to other devices with LocalSend, and receives from them. This program never uses the network: `vstack-net`
//! does all of that, and only runs while something here needs it.

use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::Instant;

use serde::Deserialize;
use serde_json::{Value, json};
use vstack_logic::share::{Device, End, INCOMING, Order, Told, numbered};
use vstack_logic::{files, shelf, traffic};

use crate::settings::Settings;
use crate::shelf::image_name;
use crate::{Mailbox, News, network, state, system, tr, words};

/// How long others can ask, if not always.
const MINUTES: u64 = 10;
/// How many transfers that are over can still be seen.
const OLD: usize = 4;
/// Of a text, to see which one it is.
const SHOWN: usize = 300;

/// What `vstack-net share` hears and tells.
pub struct Link {
    pub from: Box<dyn Read + Send>,
    pub to: Box<dyn Write + Send>,
    /// Called after `to` is gone. It ends then.
    pub close: Box<dyn FnOnce() + Send>,
}

/// Start it as a child of our own, which is only possible where we may use the network.
pub fn run() -> io::Result<Link> {
    let mut command = network::helper()?;
    let mut child = command.arg("share").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    let (Some(to), Some(from)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(io::ErrorKind::BrokenPipe.into());
    };
    let close = move || drop(child.wait());
    Ok(Link { from: Box::new(from), to: Box::new(to), close: Box::new(close) })
}

/// Whether others may ask to send something.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Off,
    Minutes,
    Always,
}

/// Where the devices can be seen: in the window that sends something, or on the page with all of this.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    Window,
    Page,
}

/// What waits until the user picks a device.
#[derive(Clone, Debug, PartialEq)]
pub enum Load {
    Files(Vec<String>),
    Text(String),
}

struct Basket {
    load: Load,
    /// It looks like a password, and the user didn't say yet that it should be sent.
    is_secret: bool,
}

struct Transfer {
    id: u64,
    /// The fingerprint of the device that gets it, and its name or that of the one it comes from.
    to: String,
    with: String,
    /// What was sent together, so that a device shows how that goes and not something older.
    round: u64,
    /// Whether the card about something that comes was put away.
    is_hidden: bool,
    title: String,
    state: State,
    done: u64,
    bytes: u64,
    /// Once something was sent.
    pace: Option<Pace>,
    /// To send it again with a PIN.
    again: Option<Load>,
    /// Whether it was sent with one already.
    had_pin: bool,
    /// What someone wants to send, if it is only a text.
    text: Option<String>,
    paths: Vec<String>,
    /// Where it went in the end.
    note: String,
}

/// How fast something goes.
struct Pace {
    at: Instant,
    done: u64,
    /// In bytes per second. Zero until that is known.
    speed: f64,
}

impl Pace {
    /// So much was done at this time. Later seconds count more, but one alone doesn't make the time left jump.
    fn goes(&mut self, done: u64, at: Instant) {
        let passed = at.duration_since(self.at).as_secs_f64();
        if passed >= 1.0 {
            let now = done.saturating_sub(self.done) as f64 / passed;
            self.speed = if self.speed == 0.0 { now } else { 0.6 * self.speed + 0.4 * now };
            (self.at, self.done) = (at, done);
        }
    }

    fn left(&self, bytes: u64) -> String {
        match (bytes as f64 / self.speed).ceil() {
            seconds if !seconds.is_finite() => String::new(),
            seconds @ ..10.0 => tr!("%1 s left", seconds.max(1.0)),
            seconds @ ..58.0 => tr!("%1 s left", (seconds / 5.0).ceil() * 5.0),
            seconds => {
                let minutes = (seconds / 60.0).round() as u64;
                match (minutes / 60, minutes % 60) {
                    (0, minutes) => tr!("%1 min left", minutes),
                    (hours, minutes) => tr!("%1 h %2 min left", hours, minutes),
                }
            }
        }
    }
}

#[derive(PartialEq)]
enum State {
    /// The user has to decide.
    Asks,
    /// Someone there has to.
    Waits,
    Moves,
    /// The other device wants a PIN. Whether one was wrong already.
    Pin(bool),
    Over(Result<(), String>),
}

impl Transfer {
    fn is_incoming(&self) -> bool {
        self.id >= INCOMING
    }

    fn runs(&self) -> bool {
        matches!(self.state, State::Asks | State::Waits | State::Moves)
    }

    fn is_over(&self) -> bool {
        matches!(self.state, State::Over(_))
    }

    fn shown(&self, round: u64) -> Value {
        let (state, text) = match &self.state {
            State::Asks => ("asks", String::new()),
            State::Waits => ("waits", tr!("Waiting…").into()),
            State::Moves => ("moves", tr!("%1 of %2", files::size(self.done), files::size(self.bytes))),
            State::Pin(false) => ("pin", tr!("Wants a PIN").into()),
            State::Pin(true) => ("pin", tr!("Wrong PIN").into()),
            State::Over(Ok(())) if self.is_incoming() => ("done", self.note.clone()),
            State::Over(Ok(())) => ("done", tr!("Sent").into()),
            State::Over(Err(reason)) => ("failed", reason.clone()),
        };
        let part = if self.bytes == 0 { 0.0 } else { self.done as f64 / self.bytes as f64 };
        let pace = self.pace.as_ref().filter(|pace| self.state == State::Moves && pace.speed > 0.0);
        let speed = pace.map(|pace| traffic::speed(pace.speed));
        let left = pace.map(|pace| pace.left(self.bytes.saturating_sub(self.done)));
        json!({"id": self.id, "speed": speed, "left": left, "incoming": self.is_incoming(), "to": self.to, "with": self.with,
            "title": self.title, "state": state, "text": text, "part": part, "preview": self.text,
            "paths": files_shown(&self.paths), "size": files::size(self.bytes), "now": self.round == round || self.runs()})
    }
}

/// Something came, and has to be put where it belongs.
pub enum Came {
    Files { id: u64, paths: Vec<String> },
    Text { id: u64, from: String, text: String },
}

pub struct Share {
    mailbox: Mailbox,
    /// Tells what is of now from what was still on its way when `vstack-net` ended.
    number: u64,
    /// Nothing while it isn't needed.
    orders: Option<Sender<Order>>,
    seen: Vec<Place>,
    mode: Mode,
    /// Of `Mode::Minutes`, in seconds since 1970.
    until: Option<u64>,
    /// How others see this computer.
    wished_name: String,
    name: String,
    /// Nothing until it is known.
    has_usual_port: Option<bool>,
    trouble: String,
    devices: Vec<Device>,
    basket: Option<Basket>,
    /// The newest first.
    transfers: Vec<Transfer>,
    next: u64,
    round: u64,
    /// Where files go, or into the downloads if this is empty or isn't there.
    folder: String,
    /// The device that got something last comes first.
    last: String,
}

impl Share {
    pub fn new(mailbox: Mailbox, settings: &Settings) -> Self {
        clear_images();
        let mut share = Self {
            mailbox,
            number: 0,
            orders: None,
            seen: Vec::new(),
            mode: if settings.share_always { Mode::Always } else { Mode::Off },
            until: None,
            wished_name: settings.share_name.clone(),
            name: String::new(),
            has_usual_port: None,
            trouble: String::new(),
            devices: Vec::new(),
            basket: None,
            transfers: Vec::new(),
            next: 1,
            round: 0,
            folder: settings.share_folder.clone(),
            last: settings.share_last.clone(),
        };
        share.settle();
        share
    }

    /// The device that got something last.
    pub fn last(&self) -> &str {
        &self.last
    }

    fn is_busy(&self) -> bool {
        self.mode != Mode::Off || self.transfers.iter().any(Transfer::runs)
    }

    /// Whether something goes on, or is shown, that would end with this program.
    pub fn needs_us(&self) -> bool {
        self.is_busy() || self.transfers.iter().any(|transfer| transfer.is_incoming() && !transfer.is_hidden)
    }

    /// Start `vstack-net` if it is needed now, or end it if it isn't any more.
    fn settle(&mut self) {
        let is_needed = !self.seen.is_empty() || self.is_busy();
        if !is_needed {
            self.stop();
        } else if self.orders.is_none() {
            self.start();
        }
    }

    fn stop(&mut self) {
        // It ends when it hears nothing more.
        if self.orders.take().is_some() {
            self.number += 1;
            self.devices.clear();
            self.has_usual_port = None;
        }
        if self.basket.is_none() && self.transfers.iter().all(|transfer| transfer.again.is_none()) {
            clear_images();
        }
    }

    fn start(&mut self) {
        self.number += 1;
        self.trouble.clear();
        let folders = system().folders();
        let (Some(identity), Some(downloads)) = (folders.state("share-identity"), folders.downloads.clone())
        else {
            self.trouble = tr!("There is no folder for it").into();
            return;
        };
        let (orders, waiting) = mpsc::channel();
        let (number, news) = (self.number, self.mailbox.clone());
        thread::spawn(move || {
            let Link { from, mut to, close } = match system().share() {
                Ok(link) => link,
                Err(reason) => {
                    news.send(News::Share(number, Some(Told::Unready { reason })));
                    return news.send(News::Share(number, None));
                }
            };
            let reader = thread::spawn(move || {
                for line in BufReader::new(from).lines().map_while(Result::ok) {
                    match serde_json::from_str(&line) {
                        Ok(told) => news.send(News::Share(number, Some(told))),
                        Err(error) => eprintln!("vstack: vstack-net told something unknown: {error}"),
                    }
                }
                news.send(News::Share(number, None));
            });
            for order in waiting {
                let line = serde_json::to_string(&order).unwrap_or_default() + "\n";
                if to.write_all(line.as_bytes()).and_then(|()| to.flush()).is_err() {
                    break;
                }
            }
            drop(to);
            close();
            let _ = reader.join();
        });
        self.orders = Some(orders);
        let folder = self.folder();
        self.order(Order::Hello { name: self.wished_name.clone(), identity, downloads, folder });
        if !self.seen.is_empty() {
            self.order(Order::Look { on: true });
        }
        if self.mode != Mode::Off {
            self.tell_mode();
        }
    }

    fn order(&self, order: Order) {
        if let Some(orders) = &self.orders {
            let _ = orders.send(order); // or it ended, which is on its way as news
        }
    }

    fn tell_mode(&self) {
        let seconds = (self.mode == Mode::Minutes).then_some(MINUTES * 60);
        self.order(Order::Receive { on: self.mode != Mode::Off, seconds });
    }

    /// The devices can be seen there, or not any more.
    pub fn show(&mut self, place: Place, visible: bool) {
        let looked = !self.seen.is_empty();
        self.seen.retain(|&seen| seen != place);
        if visible {
            self.seen.push(place);
        } else {
            self.round += 1;
            if place == Place::Window {
                self.basket = None;
            }
        }
        let (looks, runs) = (!self.seen.is_empty(), self.orders.is_some());
        self.settle();
        if runs && looks != looked {
            self.order(Order::Look { on: looks });
        }
    }

    pub fn receive(&mut self, mode: Mode) {
        self.mode = mode;
        self.until = None;
        let runs = self.orders.is_some();
        self.settle();
        if runs {
            self.tell_mode();
        }
    }

    pub fn rename(&mut self, name: &str) {
        self.wished_name = name.trim().into();
        // The name is told right at the start.
        if !self.transfers.iter().any(Transfer::runs) {
            self.stop();
            self.settle();
        }
    }

    /// Something should be sent, but it isn't known where to yet.
    pub fn put(&mut self, load: Load, is_secret: bool) {
        self.basket = Some(Basket { load, is_secret });
        self.round += 1;
    }

    /// The user wants to send it, although it looks like a password.
    pub fn allow(&mut self) {
        if let Some(basket) = &mut self.basket {
            basket.is_secret = false;
        }
    }

    /// Send this, or what waits. That can go to several devices, one after another.
    pub fn send(&mut self, to: &str, load: Option<Load>) {
        let Some(device) = self.devices.iter().find(|device| device.fingerprint == to) else { return };
        let waits =
            || self.basket.as_ref().filter(|basket| !basket.is_secret).map(|basket| basket.load.clone());
        let Some(load) = load.or_else(waits) else { return };
        // A second click while it is sent.
        if self.transfers.iter().any(|transfer| transfer.to == to && transfer.runs()) {
            return;
        }
        let transfer = Transfer {
            id: self.next,
            to: to.into(),
            with: device.name.clone(),
            round: self.round,
            is_hidden: false,
            title: title(&load),
            state: State::Waits,
            done: 0,
            bytes: 0,
            pace: None,
            again: Some(load),
            had_pin: false,
            text: None,
            paths: Vec::new(),
            note: String::new(),
        };
        self.last = to.into();
        self.next += 1;
        self.transfers.insert(0, transfer);
        self.go(self.next - 1, None);
    }

    /// Again, with the PIN that the other device wants.
    pub fn send_with(&mut self, id: u64, pin: String) {
        self.go(id, Some(pin));
    }

    fn go(&mut self, id: u64, pin: Option<String>) {
        let Some(transfer) = self.transfers.iter_mut().find(|transfer| transfer.id == id) else { return };
        let Some(load) = transfer.again.clone() else { return };
        let to = transfer.to.clone();
        (transfer.state, transfer.pace) = (State::Waits, None);
        transfer.had_pin = pin.is_some();
        let (files, text) = match load {
            Load::Files(files) => (files.into_iter().map(PathBuf::from).collect(), None),
            Load::Text(text) => (Vec::new(), Some(text)),
        };
        self.settle();
        self.order(Order::Send { id, to, files, text, pin });
    }

    /// End a transfer, or don't show it any more if it has ended.
    pub fn cancel(&mut self, id: u64) {
        match self.transfers.iter().position(|transfer| transfer.id == id) {
            Some(index) if self.transfers[index].runs() => self.order(Order::Cancel { id }),
            Some(index) => drop(self.transfers.remove(index)),
            None => {}
        }
        self.settle();
    }

    /// Put the card about something that came away, with those before it that have ended.
    pub fn hide(&mut self, id: u64) {
        for transfer in &mut self.transfers {
            transfer.is_hidden |= transfer.id == id || transfer.is_over();
        }
    }

    /// Say where something that came is now.
    pub fn note(&mut self, id: u64, note: String) {
        if let Some(transfer) = self.transfers.iter_mut().find(|transfer| transfer.id == id) {
            transfer.note = note;
        }
    }

    fn folder(&self) -> Option<PathBuf> {
        (!self.folder.is_empty()).then(|| PathBuf::from(&self.folder))
    }

    /// Files go there from now on, or into the downloads if it is empty.
    pub fn save_in(&mut self, folder: &str) {
        self.folder = folder.into();
        self.order(Order::Save { folder: self.folder() });
    }

    /// What to tell about files that came.
    pub fn came_to(&self, paths: &[String], on_shelf: bool) -> String {
        let folder = paths.first().and_then(|path| Path::new(path).parent());
        let downloads = system().folders().downloads.as_deref();
        let is_missing = self.folder().is_some_and(|folder| !folder.is_dir());
        let name = match folder {
            _ if folder == downloads && is_missing => {
                return tr!("In Downloads, because %1 is missing", name(&self.folder));
            }
            _ if folder == downloads => tr!("Downloads").into(),
            // A disk on Windows has no name.
            Some(folder) => folder.file_name().unwrap_or(folder.as_os_str()).to_string_lossy().into_owned(),
            None => String::new(),
        };
        if on_shelf { tr!("In %1 and on the shelf", name) } else { tr!("In %1", name) }
    }

    /// The folder is only for this one.
    pub fn answer(&mut self, id: u64, accept: bool, folder: Option<PathBuf>) {
        let asks = |transfer: &&mut Transfer| transfer.id == id && transfer.state == State::Asks;
        if let Some(transfer) = self.transfers.iter_mut().find(asks) {
            transfer.state = State::Moves;
            transfer.is_hidden = !accept;
            self.order(Order::Answer { id, accept, folder });
        }
    }

    /// What a transfer brought.
    pub fn paths(&self, id: u64) -> Vec<String> {
        let transfer = self.transfers.iter().find(|transfer| transfer.id == id);
        transfer.map(|transfer| transfer.paths.clone()).unwrap_or_default()
    }

    /// Returns what came.
    pub fn hear(&mut self, number: u64, told: Option<Told>) -> Option<Came> {
        if number != self.number || self.orders.is_none() {
            return None; // from one that was ended
        }
        let Some(told) = told else {
            self.lose();
            return None;
        };
        let mut came = None;
        match told {
            Told::Ready { name, usual } => (self.name, self.has_usual_port) = (name, Some(usual)),
            Told::Unready { reason } => self.trouble = reason,
            Told::Receiving { on: true, until } => self.until = until,
            Told::Receiving { on: false, .. } => (self.mode, self.until) = (Mode::Off, None),
            Told::Devices { devices } => self.devices = devices,
            Told::Asked { id, from, names, count, bytes, text } => {
                let title = match &text {
                    Some(_) => tr!("Text").into(),
                    None if count == 1 => names.concat(),
                    None => words::count("%n files", count as u64),
                };
                let state = State::Asks;
                let transfer = Transfer {
                    id,
                    to: String::new(),
                    with: from,
                    round: 0,
                    is_hidden: false,
                    title,
                    state,
                    done: 0,
                    bytes,
                    pace: None,
                    again: None,
                    had_pin: false,
                    text,
                    paths: Vec::new(),
                    note: files::size(bytes),
                };
                self.transfers.insert(0, transfer);
            }
            Told::Refused { from, bytes } => system().notify(&tr!(
                "%1 wanted to send %2, but there is not enough room for it.",
                from,
                files::size(bytes)
            )),
            Told::Full { id } => {
                if let Some(transfer) = self.transfers.iter_mut().find(|transfer| transfer.id == id) {
                    transfer.state = State::Asks;
                    system().notify(tr!("There is not enough room in that folder."));
                }
            }
            Told::Moving { id, done, bytes } => {
                if let Some(transfer) = self.transfers.iter_mut().find(|transfer| transfer.id == id) {
                    // Before it is accepted nothing is sent.
                    if done > 0 && transfer.runs() {
                        transfer.state = State::Moves;
                    }
                    (transfer.done, transfer.bytes) = (done, bytes);
                    if done > 0 {
                        let now = Instant::now();
                        transfer.pace.get_or_insert(Pace { at: now, done, speed: 0.0 }).goes(done, now);
                    }
                }
            }
            Told::Ended { id, how, paths } => came = self.end(id, how, paths),
        }
        self.settle();
        came
    }

    fn end(&mut self, id: u64, how: End, paths: Vec<PathBuf>) -> Option<Came> {
        let is_seen = !self.seen.is_empty();
        let transfer = self.transfers.iter_mut().find(|transfer| transfer.id == id)?;
        let from = transfer.with.clone();
        transfer.state = match how {
            End::Pin if transfer.again.is_some() => State::Pin(transfer.had_pin),
            how => {
                transfer.again = None;
                State::Over(reason(how, transfer.is_incoming()).map_or(Ok(()), Err))
            }
        };
        let mut came = None;
        if transfer.is_incoming() {
            transfer.paths = paths.iter().map(|path| path.to_string_lossy().replace('\\', "/")).collect();
            let text = transfer.text.take().filter(|_| transfer.state == State::Over(Ok(())));
            came = match text {
                Some(text) => Some(Came::Text { id, from, text }),
                // Also those that came before the rest failed.
                None if !transfer.paths.is_empty() => Some(Came::Files { id, paths: transfer.paths.clone() }),
                None => None,
            };
        } else if !is_seen {
            match &transfer.state {
                State::Over(Ok(())) => system().notify(&tr!("%1 was sent to %2.", transfer.title, from)),
                State::Over(Err(reason)) => {
                    system().notify(&tr!("%1 was not sent to %2: %3", transfer.title, from, reason));
                }
                _ => {}
            }
        }
        let mut old = 0;
        self.transfers.retain(|transfer| {
            old += usize::from(transfer.is_over());
            old <= OLD || !transfer.is_over()
        });
        came
    }

    /// `vstack-net` ended without being asked to.
    fn lose(&mut self) {
        self.stop();
        if self.trouble.is_empty() {
            self.trouble = tr!("The part of Vstack that uses the network ended").into();
        }
        (self.mode, self.until) = (Mode::Off, None);
        let stopped: Vec<_> =
            self.transfers.iter().filter(|transfer| transfer.runs()).map(|transfer| transfer.id).collect();
        for id in stopped {
            self.end(id, End::Failed(self.trouble.clone()), Vec::new());
        }
    }

    pub fn shown(&self) -> Value {
        let basket = self.basket.as_ref().map(|basket| {
            let (paths, more) = match &basket.load {
                Load::Files(paths) => (&paths[..], size(paths)),
                Load::Text(_) if basket.is_secret => (&[][..], String::new()),
                Load::Text(text) => (&[][..], text.chars().take(SHOWN).collect()),
            };
            let is_files = matches!(basket.load, Load::Files(_));
            json!({"title": title(&basket.load), "more": more, "secret": basket.is_secret, "files": is_files,
                "paths": files_shown(paths)})
        });
        let transfers: Vec<Value> =
            self.transfers.iter().map(|transfer| transfer.shown(self.round)).collect();
        // All of it went where it should, so the window isn't needed any more.
        let mut sent =
            self.transfers.iter().filter(|transfer| transfer.round == self.round && !transfer.is_incoming());
        let is_sent = self.basket.is_some()
            && sent.clone().next().is_some()
            && sent.all(|transfer| transfer.state == State::Over(Ok(())));
        // One question at a time, or else how the last one goes.
        let mut cards: Vec<_> =
            self.transfers.iter().filter(|transfer| transfer.is_incoming() && !transfer.is_hidden).collect();
        cards.sort_by_key(|transfer| match transfer.state {
            State::Asks => 0,
            State::Over(_) => 2,
            _ => 1,
        });
        let card = cards.first().map(|transfer| transfer.shown(self.round));
        let downloads = system().folders().downloads.as_deref();
        let folder = self.folder().or_else(|| downloads.map(Path::to_path_buf)).unwrap_or_default();
        let folder = files::shorten(&folder.to_string_lossy());
        let mut devices: Vec<_> = self.devices.iter().collect();
        devices.sort_by_key(|device| device.fingerprint != self.last);
        let mode = match self.mode {
            Mode::Off => "off",
            Mode::Minutes => "minutes",
            Mode::Always => "always",
        };
        json!({"mode": mode, "until": self.until, "name": self.name, "wishedName": self.wished_name,
            "usual": self.has_usual_port.unwrap_or(true), "trouble": self.trouble, "folder": folder, "ownFolder": !self.folder.is_empty(),
            "noFolder": self.folder().is_some_and(|folder| !folder.is_dir()), "devices": devices,
            "basket": basket, "transfers": transfers, "sent": is_sent, "card": card})
    }
}

fn name(path: &str) -> &str {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or(path)
}

fn title(load: &Load) -> String {
    match load {
        Load::Files(paths) => match &paths[..] {
            [path] => name(path).into(),
            _ => words::count("%n files", paths.len() as u64),
        },
        Load::Text(_) => tr!("Text").into(),
    }
}

/// The first ones, to draw them.
fn files_shown(paths: &[String]) -> Vec<Value> {
    let file = |path: &String| json!({"uri": shelf::uri(path), "picture": files::is_picture(path)});
    paths.iter().take(3).map(file).collect()
}

/// Whether files can be made in there.
pub fn can_save_in(folder: &Path) -> bool {
    let file = folder.join(format!(".vstack-{}", std::process::id()));
    let made = fs::OpenOptions::new().write(true).create_new(true).open(&file).is_ok();
    made && fs::remove_file(file).is_ok()
}

/// Of all files together. Nothing if there is a folder, which would take time to measure.
fn size(paths: &[String]) -> String {
    let sizes =
        paths.iter().map(|path| fs::metadata(path).ok().filter(fs::Metadata::is_file).map(|file| file.len()));
    sizes.sum::<Option<u64>>().map(files::size).unwrap_or_default()
}

/// Why it didn't work, or nothing.
fn reason(how: End, is_incoming: bool) -> Option<String> {
    Some(match how {
        End::Done => return None,
        End::Declined if is_incoming => tr!("Declined").into(),
        End::Declined => tr!("Declined, or it doesn't receive now").into(),
        End::Cancelled => tr!("Cancelled").into(),
        End::Busy => tr!("Busy with something else").into(),
        End::Pin => tr!("Wants a PIN").into(),
        End::Unreachable => tr!("Can't be reached any more").into(),
        End::Stranger => tr!("Another device answered, so nothing was sent").into(),
        End::Stopped => tr!("The other device stopped").into(),
        End::TooMany => tr!("Those are too many files. Make a zip of them first").into(),
        End::Unreadable(name) => tr!("This can't be read: %1", name),
        End::Failed(error) => error,
    })
}

/// An image of the clipboard has no file of its own, so it gets one until it was sent.
pub fn keep_image(mime: &str, mut image: fs::File) -> io::Result<String> {
    let folder = images().ok_or(io::ErrorKind::NotFound)?;
    let path = folder.join(image_name(mime));
    state::write(&path, " ")?; // makes the folder too, and only the user can read it
    io::copy(&mut image, &mut fs::File::create(&path)?)?;
    Ok(path.to_string_lossy().replace('\\', "/"))
}

/// Save a text that came where files go.
pub fn keep_text(text: &str, folder: &str) -> Result<PathBuf, String> {
    let downloads = system().folders().downloads.as_deref();
    let chosen = Some(Path::new(folder)).filter(|folder| folder.is_dir());
    let folder = chosen.or(downloads).ok_or("there is no folder for it")?;
    fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    for number in 1..1000 {
        let name = "Text.txt".to_string();
        let file = folder.join(if number == 1 { name } else { numbered(&name, number) });
        match fs::OpenOptions::new().write(true).create_new(true).open(&file) {
            Ok(mut new) => {
                return new.write_all(text.as_bytes()).map(|()| file).map_err(|error| error.to_string());
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.to_string()),
        }
    }
    Err("there are too many of them".into())
}

fn images() -> Option<PathBuf> {
    system().folders().state("share")
}

fn clear_images() {
    for entry in images().and_then(|folder| fs::read_dir(folder).ok()).into_iter().flatten().flatten() {
        let _ = fs::remove_file(entry.path());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As if `vstack-net` ran, with what it is told.
    fn share() -> (Share, mpsc::Receiver<Order>) {
        crate::app::tests::fake();
        let settings = Settings { share_always: false, ..Settings::default() };
        let mut share = Share::new(Mailbox(mpsc::channel().0), &settings);
        let (orders, told) = mpsc::channel();
        share.orders = Some(orders);
        share.show(Place::Window, true);
        assert!(matches!(told.try_recv(), Ok(Order::Look { on: true })));
        let fingerprint = "AB".to_string();
        let device = Device {
            fingerprint,
            name: "Phone".into(),
            kind: "mobile".into(),
            address: "10.0.0.2".into(),
            encrypted: true,
        };
        share.hear(0, Some(Told::Devices { devices: vec![device] }));
        (share, told)
    }

    fn state(share: &Share) -> Value {
        share.shown()["transfers"][0]["state"].clone()
    }

    #[test]
    fn a_password_is_only_sent_after_another_question() {
        let (mut share, told) = share();
        share.put(Load::Text("secret".into()), true);
        share.send("AB", None);
        assert!(told.try_recv().is_err() && share.shown()["basket"]["more"] == "");
        share.allow();
        share.send("unknown", None);
        assert!(told.try_recv().is_err());
        share.send("AB", None);
        assert!(
            matches!(told.try_recv(), Ok(Order::Send { id: 1, text: Some(text), .. }) if text == "secret")
        );
        assert_eq!((state(&share), &share.shown()["sent"]), (json!("waits"), &json!(false)));
        // A second click doesn't send it twice.
        share.send("AB", None);
        assert!(told.try_recv().is_err());
        share.hear(0, Some(Told::Ended { id: 1, how: End::Done, paths: Vec::new() }));
        assert_eq!((share.last(), &share.shown()["sent"]), ("AB", &json!(true)));
    }

    #[test]
    fn a_pin_can_be_tried_again() {
        let (mut share, told) = share();
        share.put(Load::Files(vec!["/a/b.txt".into()]), false);
        share.send("AB", None);
        for text in ["Wants a PIN", "Wrong PIN"] {
            share.hear(0, Some(Told::Ended { id: 1, how: End::Pin, paths: Vec::new() }));
            assert_eq!((state(&share), &share.shown()["transfers"][0]["text"]), (json!("pin"), &json!(text)));
            share.send_with(1, "1234".into());
        }
        let pins: Vec<_> = told
            .try_iter()
            .filter_map(|order| if let Order::Send { pin, .. } = order { Some(pin) } else { None })
            .collect();
        assert_eq!(pins, [None, Some("1234".into()), Some("1234".into())]);
        share.hear(0, Some(Told::Ended { id: 1, how: End::Done, paths: Vec::new() }));
        assert_eq!(state(&share), "done");
        // The device shows only how the newest thing goes.
        assert_eq!(share.shown()["transfers"][0]["now"], true);
        share.put(Load::Text("a".into()), false);
        assert_eq!(share.shown()["transfers"][0]["now"], false);
    }

    #[test]
    fn only_what_is_accepted_is_kept() {
        let (mut share, told) = share();
        let asked = |id| Told::Asked {
            id,
            from: "Phone".into(),
            names: Vec::new(),
            count: 1,
            bytes: 2,
            text: Some("hi".into()),
        };
        share.hear(0, Some(asked(INCOMING)));
        assert_eq!(share.shown()["card"]["state"], "asks");
        share.answer(INCOMING, false, None);
        assert!(matches!(told.try_recv(), Ok(Order::Answer { id: INCOMING, accept: false, .. })));
        let ended = |id, how| Some(Told::Ended { id, how, paths: Vec::new() });
        assert!(share.hear(0, ended(INCOMING, End::Declined)).is_none());
        share.hear(0, Some(asked(INCOMING + 1)));
        share.answer(INCOMING + 1, true, None);
        // From one that ended before.
        assert!(share.hear(7, ended(INCOMING + 1, End::Done)).is_none());
        let came = share.hear(0, ended(INCOMING + 1, End::Done));
        assert!(matches!(came, Some(Came::Text { text, .. }) if text == "hi"));
        // What was declined has no card, and a question comes before what has ended.
        assert_eq!((&share.shown()["card"]["state"], share.needs_us()), (&json!("done"), true));
        share.hear(0, Some(asked(INCOMING + 2)));
        assert_eq!(share.shown()["card"]["id"], INCOMING + 2);
        share.answer(INCOMING + 2, false, None);
        share.hide(INCOMING + 1);
        assert_eq!(share.shown()["card"], Value::Null);
    }

    #[test]
    fn a_folder_without_room_asks_again() {
        let (mut share, told) = share();
        let names = vec!["a.txt".into()];
        let asked = Told::Asked { id: INCOMING, from: "Phone".into(), names, count: 1, bytes: 2, text: None };
        share.hear(0, Some(asked));
        share.answer(INCOMING, true, Some("/small".into()));
        assert!(
            matches!(told.try_recv(), Ok(Order::Answer { folder: Some(folder), .. }) if folder == Path::new("/small"))
        );
        share.hear(0, Some(Told::Full { id: INCOMING }));
        assert_eq!(share.shown()["card"]["state"], "asks");
    }

    #[test]
    fn it_says_where_files_are() {
        let (mut share, told) = share();
        let folder = std::env::temp_dir().join(format!("vstack-came-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        assert!(can_save_in(&folder) && !can_save_in(&folder.join("none")));
        let chosen = folder.to_string_lossy();
        share.save_in(&chosen);
        assert!(matches!(told.try_recv(), Ok(Order::Save { folder: Some(known) }) if known == folder));
        assert_eq!(share.shown()["noFolder"], false);
        assert_eq!(share.came_to(&[format!("{chosen}/a.txt")], false), format!("In {}", name(&chosen)));
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!((&share.shown()["noFolder"], &share.shown()["ownFolder"]), (&json!(true), &json!(true)));
        share.save_in("");
        assert!(matches!(told.try_recv(), Ok(Order::Save { folder: None })));
    }

    #[test]
    fn the_time_left_follows_the_speed() {
        let start = Instant::now();
        let at = |seconds| start + std::time::Duration::from_secs_f64(seconds);
        let mut pace = Pace { at: start, done: 0, speed: 0.0 };
        pace.goes(5_000_000, at(0.5));
        assert_eq!((pace.speed, pace.left(1)), (0.0, String::new()), "too early to tell");
        pace.goes(10_000_000, at(1.0));
        assert_eq!(traffic::speed(pace.speed), "10.0 MB/s");
        let left = [1, 42_000_000, 420_000_000, 700_000_000, 50_000_000_000].map(|bytes| pace.left(bytes));
        assert_eq!(left, ["1 s left", "5 s left", "45 s left", "1 min left", "1 h 23 min left"]);
        pace.goes(10_000_000, at(2.0));
        assert_eq!(traffic::speed(pace.speed), "6.0 MB/s", "it stood still for a second");
    }

    #[test]
    fn it_only_runs_while_it_is_needed() {
        let (mut share, told) = share();
        share.receive(Mode::Minutes);
        assert!(matches!(told.try_recv(), Ok(Order::Receive { on: true, seconds: Some(600) })));
        share.show(Place::Window, false);
        assert!(share.orders.is_some() && share.is_busy());
        share.hear(0, Some(Told::Receiving { on: false, until: None }));
        assert!(share.orders.is_none() && !share.is_busy(), "the ten minutes are over");

        let (mut share, _told) = self::share();
        share.put(Load::Text("a".into()), false);
        share.send("AB", None);
        share.show(Place::Window, false);
        assert!(share.orders.is_some(), "something is still sent");
        share.hear(0, None);
        assert!(share.orders.is_none() && !share.is_busy(), "it ended by itself");
        assert_eq!(state(&share), "failed");
    }
}
