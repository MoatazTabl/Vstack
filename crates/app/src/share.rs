//! Sends to other devices with LocalSend, and receives from them. This program never uses the network: `vstack-net`
//! does all of that, and only runs while something here needs it.

use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::mpsc::{self, Sender};
use std::thread;

use serde::Deserialize;
use serde_json::{Value, json};
use vstack_logic::files;
use vstack_logic::share::{Device, End, INCOMING, Order, Told, numbered};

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
    /// The name of the other device.
    with: String,
    title: String,
    state: State,
    done: u64,
    bytes: u64,
    /// To send it again with a PIN.
    again: Option<(String, Load)>,
    /// Whether it was sent with one already.
    had_pin: bool,
    /// What someone wants to send, if it is only a text.
    text: Option<String>,
    paths: Vec<String>,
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

    fn shown(&self) -> Value {
        let (state, text) = match &self.state {
            State::Asks => ("asks", String::new()),
            State::Waits => ("waits", tr!("Waiting until it is accepted there").into()),
            State::Moves => ("moves", tr!("%1 of %2", files::size(self.done), files::size(self.bytes))),
            State::Pin(false) => ("pin", tr!("It wants the PIN that is set there").into()),
            State::Pin(true) => ("pin", tr!("That was not the right PIN").into()),
            State::Over(Ok(())) if self.is_incoming() => ("done", tr!("Received").into()),
            State::Over(Ok(())) => ("done", tr!("Sent").into()),
            State::Over(Err(reason)) => ("failed", reason.clone()),
        };
        let part = if self.bytes == 0 { 0.0 } else { self.done as f64 / self.bytes as f64 };
        json!({"id": self.id, "incoming": self.is_incoming(), "with": self.with, "title": self.title,
            "state": state, "text": text, "part": part, "preview": self.text, "canShow": !self.paths.is_empty()})
    }
}

/// Something came, and has to be put where it belongs.
pub enum Came {
    Files { from: String, paths: Vec<String> },
    Text { from: String, text: String },
}

pub struct Share {
    mailbox: Mailbox,
    /// Tells what is of now from what was still on its way when `vstack-net` ended.
    number: u64,
    /// Nothing while it isn't needed.
    orders: Option<Sender<Order>>,
    is_visible: bool,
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
}

impl Share {
    pub fn new(mailbox: Mailbox, settings: &Settings) -> Self {
        clear_images();
        let mut share = Self {
            mailbox,
            number: 0,
            orders: None,
            is_visible: false,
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
        };
        share.settle();
        share
    }

    /// Whether the user sees all of this anyway.
    pub fn is_visible(&self) -> bool {
        self.is_visible
    }

    /// Whether something goes on that would end with this program.
    pub fn is_busy(&self) -> bool {
        self.mode != Mode::Off || self.transfers.iter().any(Transfer::runs)
    }

    /// Start `vstack-net` if it is needed now, or end it if it isn't any more.
    fn settle(&mut self) {
        let is_needed = self.is_visible || self.is_busy();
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
        self.order(Order::Hello { name: self.wished_name.clone(), identity, downloads });
        if self.is_visible {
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

    /// The page with the devices can be seen, or not any more.
    pub fn show(&mut self, visible: bool) {
        if visible != self.is_visible {
            self.is_visible = visible;
            let runs = self.orders.is_some();
            self.settle();
            if runs {
                self.order(Order::Look { on: visible });
            }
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
        // What has ended makes room for the devices.
        self.transfers.retain(|transfer| !matches!(transfer.state, State::Over(_)));
    }

    pub fn empty(&mut self) {
        self.basket = None;
    }

    /// The user wants to send it, although it looks like a password.
    pub fn allow(&mut self) {
        if let Some(basket) = &mut self.basket {
            basket.is_secret = false;
        }
    }

    pub fn send(&mut self, to: &str) {
        let Some(device) = self.devices.iter().find(|device| device.fingerprint == to) else { return };
        let Some(basket) = self.basket.take_if(|basket| !basket.is_secret) else { return };
        let transfer = Transfer {
            id: self.next,
            with: device.name.clone(),
            title: title(&basket.load),
            state: State::Waits,
            done: 0,
            bytes: 0,
            again: Some((to.into(), basket.load)),
            had_pin: false,
            text: None,
            paths: Vec::new(),
        };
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
        let Some((to, load)) = transfer.again.clone() else { return };
        transfer.state = State::Waits;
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

    pub fn answer(&mut self, id: u64, accept: bool) {
        let asks = |transfer: &&mut Transfer| transfer.id == id && transfer.state == State::Asks;
        if let Some(transfer) = self.transfers.iter_mut().find(asks) {
            transfer.state = State::Moves;
            self.order(Order::Answer { id, accept });
        }
    }

    /// What a transfer brought.
    pub fn paths(&self, id: u64) -> Vec<String> {
        let transfer = self.transfers.iter().find(|transfer| transfer.id == id);
        transfer.map(|transfer| transfer.paths.clone()).unwrap_or_default()
    }

    /// Returns what came, and whether someone asks for something now.
    pub fn hear(&mut self, number: u64, told: Option<Told>) -> (Option<Came>, bool) {
        if number != self.number || self.orders.is_none() {
            return (None, false); // from one that was ended
        }
        let Some(told) = told else {
            self.lose();
            return (None, false);
        };
        let mut result = (None, false);
        match told {
            Told::Ready { name, usual } => (self.name, self.has_usual_port) = (name, Some(usual)),
            Told::Unready { reason } => self.trouble = reason,
            Told::Receiving { on: true, until } => self.until = until,
            Told::Receiving { on: false, .. } => (self.mode, self.until) = (Mode::Off, None),
            Told::Devices { devices } => self.devices = devices,
            Told::Asked { id, from, names, count, bytes, text } => {
                let title = match &text {
                    Some(_) => tr!("A text").into(),
                    None if count == 1 => format!("{}, {}", names.concat(), files::size(bytes)),
                    None => format!("{}, {}", words::count("%n files", count as u64), files::size(bytes)),
                };
                let state = State::Asks;
                let transfer = Transfer {
                    id,
                    with: from,
                    title,
                    state,
                    done: 0,
                    bytes,
                    again: None,
                    had_pin: false,
                    text,
                    paths: Vec::new(),
                };
                self.transfers.insert(0, transfer);
                result.1 = true;
            }
            Told::Refused { from, bytes } => system().notify(&tr!(
                "%1 wanted to send %2, but there is not enough room for it.",
                from,
                files::size(bytes)
            )),
            Told::Moving { id, done, bytes } => {
                if let Some(transfer) = self.transfers.iter_mut().find(|transfer| transfer.id == id) {
                    // Before it is accepted nothing is sent.
                    if done > 0 && transfer.runs() {
                        transfer.state = State::Moves;
                    }
                    (transfer.done, transfer.bytes) = (done, bytes);
                }
            }
            Told::Ended { id, how, paths } => result.0 = self.end(id, how, paths),
        }
        self.settle();
        result
    }

    fn end(&mut self, id: u64, how: End, paths: Vec<PathBuf>) -> Option<Came> {
        let is_visible = self.is_visible;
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
                Some(text) => Some(Came::Text { from, text }),
                // Also those that came before the rest failed.
                None if !transfer.paths.is_empty() => {
                    Some(Came::Files { from, paths: transfer.paths.clone() })
                }
                None => None,
            };
        } else if !is_visible {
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
            old += usize::from(matches!(transfer.state, State::Over(_)));
            old <= OLD || !matches!(transfer.state, State::Over(_))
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
            let more = match &basket.load {
                Load::Files(paths) => paths.iter().map(|path| name(path)).collect::<Vec<_>>().join(", "),
                Load::Text(_) if basket.is_secret => String::new(),
                Load::Text(text) => text.chars().take(SHOWN).collect(),
            };
            json!({"title": title(&basket.load), "more": more, "secret": basket.is_secret})
        });
        let transfers: Vec<Value> = self.transfers.iter().map(Transfer::shown).collect();
        let mode = match self.mode {
            Mode::Off => "off",
            Mode::Minutes => "minutes",
            Mode::Always => "always",
        };
        json!({"mode": mode, "until": self.until, "name": self.name, "wishedName": self.wished_name,
            "usual": self.has_usual_port.unwrap_or(true), "trouble": self.trouble, "devices": self.devices,
            "basket": basket, "transfers": transfers})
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
        Load::Text(_) => tr!("A text").into(),
    }
}

/// Why it didn't work, or nothing.
fn reason(how: End, is_incoming: bool) -> Option<String> {
    Some(match how {
        End::Done => return None,
        End::Declined if is_incoming => tr!("Declined").into(),
        End::Declined => tr!("The other device declined, or doesn't receive now").into(),
        End::Cancelled => tr!("Cancelled").into(),
        End::Busy => tr!("The other device is busy with something else").into(),
        End::Pin => tr!("The other device wants a PIN").into(),
        End::Unreachable => tr!("The device can't be reached any more").into(),
        End::Stranger => tr!("Another device answered there, so nothing was sent").into(),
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
pub fn keep_text(text: &str) -> Result<PathBuf, String> {
    let folder = system().folders().downloads.as_ref().ok_or("there is no folder for it")?;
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
        let mut share = Share::new(Mailbox(mpsc::channel().0), &Settings::default());
        let (orders, told) = mpsc::channel();
        share.orders = Some(orders);
        share.is_visible = true;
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
        share.send("AB");
        assert!(told.try_recv().is_err() && share.shown()["basket"]["more"] == "");
        share.allow();
        share.send("unknown");
        assert!(told.try_recv().is_err());
        share.send("AB");
        assert!(
            matches!(told.try_recv(), Ok(Order::Send { id: 1, text: Some(text), .. }) if text == "secret")
        );
        assert_eq!((&share.shown()["basket"], state(&share)), (&Value::Null, json!("waits")));
    }

    #[test]
    fn a_pin_can_be_tried_again() {
        let (mut share, told) = share();
        share.put(Load::Files(vec!["/a/b.txt".into()]), false);
        share.send("AB");
        for text in ["It wants the PIN that is set there", "That was not the right PIN"] {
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
        // Something new makes room for the devices.
        share.put(Load::Text("a".into()), false);
        assert_eq!(share.shown()["transfers"], json!([]));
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
        assert!(share.hear(0, Some(asked(INCOMING))).1);
        share.answer(INCOMING, false);
        assert!(matches!(told.try_recv(), Ok(Order::Answer { id: INCOMING, accept: false })));
        let ended = |id, how| Some(Told::Ended { id, how, paths: Vec::new() });
        assert!(share.hear(0, ended(INCOMING, End::Declined)).0.is_none());
        share.hear(0, Some(asked(INCOMING + 1)));
        share.answer(INCOMING + 1, true);
        // From one that ended before.
        assert!(share.hear(7, ended(INCOMING + 1, End::Done)).0.is_none());
        let came = share.hear(0, ended(INCOMING + 1, End::Done)).0;
        assert!(matches!(came, Some(Came::Text { text, .. }) if text == "hi"));
    }

    #[test]
    fn it_only_runs_while_it_is_needed() {
        let (mut share, told) = share();
        share.receive(Mode::Minutes);
        assert!(matches!(told.try_recv(), Ok(Order::Receive { on: true, seconds: Some(600) })));
        share.show(false);
        assert!(share.orders.is_some() && share.is_busy());
        share.hear(0, Some(Told::Receiving { on: false, until: None }));
        assert!(share.orders.is_none() && !share.is_busy(), "the ten minutes are over");

        let (mut share, _told) = self::share();
        share.put(Load::Text("a".into()), false);
        share.send("AB");
        share.show(false);
        assert!(share.orders.is_some(), "something is still sent");
        share.hear(0, None);
        assert!(share.orders.is_none() && !share.is_busy(), "it ended by itself");
        assert_eq!(state(&share), "failed");
    }
}
