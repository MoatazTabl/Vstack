//! Fills the clipboard. GNOME only lets the window with the focus do that, but programs that use X11 may always, and
//! can offer several formats. So this talks to Xwayland, which GNOME starts when it is needed.

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use vstack_app::copy::{Contents, HINT, MARKER};
use vstack_app::large::read_at;
use vstack_app::{Mailbox, News, lock};
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ConnectionExt, CreateWindowAux, EventMask, PropMode, SELECTION_NOTIFY_EVENT,
    SelectionNotifyEvent, SelectionRequestEvent, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// Xwayland takes at most 16 MB at once.
const PART: usize = 4 * 1024 * 1024;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        CLIPBOARD,
        TARGETS,
    }
}

/// What is on the clipboard until something else is.
struct Offer {
    window: Window,
    formats: Vec<(Atom, Contents)>,
    marks: [Atom; 2],
    number: Option<u64>,
    pasting: bool,
    /// When it was last read, as `now` tells it.
    read: i64,
}

/// Microseconds on the clock that GNOME Shell has too.
fn now() -> i64 {
    let time = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    time.tv_sec * 1_000_000 + time.tv_nsec / 1000
}

struct Server {
    conn: RustConnection,
    root: Window,
    atoms: Atoms,
    offer: Mutex<Option<Offer>>,
    news: Mailbox,
}

/// Connects to Xwayland for the first offer, and again if that has ended.
pub struct Offers {
    server: Arc<Mutex<Option<Arc<Server>>>>,
    news: Mailbox,
}

impl Offers {
    pub fn new(news: Mailbox) -> Self {
        Self { server: Arc::default(), news }
    }

    /// Put these formats on the clipboard. With a number, tell when the offer was replaced.
    pub fn offer(&self, formats: &[(String, Contents)], number: Option<u64>) -> Result<()> {
        let server = self.server()?;
        server.offer(formats, number)
    }

    /// Only a read following Ctrl+V counts. Chrome can read the offer well after the key went up.
    /// `since` is when that was. An app can be faster than this message, so a read after that counts too.
    pub fn pasting(&self, number: u64, since: i64) {
        let Some(server) = lock(&self.server).clone() else { return };
        if let Some(offer) = lock(&server.offer).as_mut().filter(|offer| offer.number == Some(number)) {
            if offer.read >= since {
                server.pasted(number);
                return;
            }
            offer.pasting = true;
        } else {
            return;
        }
        thread::spawn(move || {
            thread::sleep(Duration::from_secs(1));
            if let Some(offer) = lock(&server.offer).as_mut().filter(|offer| offer.number == Some(number))
                && offer.pasting
            {
                offer.pasting = false;
                server.news.send(News::Unread(number));
            }
        });
    }

    fn server(&self) -> Result<Arc<Server>> {
        let mut known = lock(&self.server);
        if let Some(server) = &*known {
            return Ok(server.clone());
        }
        let (conn, screen) = x11rb::connect(None)?;
        let root = conn.setup().roots[screen].root;
        let atoms = Atoms::new(&conn)?.reply()?;
        let server = Arc::new(Server { conn, root, atoms, offer: Mutex::default(), news: self.news.clone() });
        *known = Some(server.clone());
        let (serving, slot) = (server.clone(), self.server.clone());
        thread::spawn(move || {
            if let Err(error) = serving.serve() {
                eprintln!("vstack: the connection to Xwayland ended: {error}");
            }
            *lock(&slot) = None;
            if let Some(number) = lock(&serving.offer).take().and_then(|offer| offer.number) {
                serving.news.send(News::Replaced(number));
            }
        });
        Ok(server)
    }
}

impl Server {
    fn offer(&self, formats: &[(String, Contents)], number: Option<u64>) -> Result<()> {
        let conn = &self.conn;
        let atom =
            |name: &str| -> Result<Atom> { Ok(conn.intern_atom(false, name.as_bytes())?.reply()?.atom) };
        let formats: Vec<_> = formats
            .iter()
            .map(|(mime, contents)| Ok((atom(mime)?, contents.clone())))
            .collect::<Result<_>>()?;
        // A new window each time, so it is certain which offer was replaced.
        let window = conn.generate_id()?;
        let (kind, looks) = (WindowClass::INPUT_ONLY, CreateWindowAux::new());
        conn.create_window(0, window, self.root, 0, 0, 1, 1, 0, kind, 0, &looks)?;
        let marks = [atom(MARKER)?, atom(HINT)?];
        let before =
            lock(&self.offer).replace(Offer { window, formats, marks, number, pasting: false, read: 0 });
        conn.set_selection_owner(window, self.atoms.CLIPBOARD, x11rb::CURRENT_TIME)?.check()?;
        if let Some(before) = before {
            conn.destroy_window(before.window)?;
            if let Some(number) = before.number {
                self.news.send(News::Replaced(number));
            }
        }
        conn.flush()?;
        Ok(())
    }

    /// Until Xwayland ends.
    fn serve(&self) -> Result<()> {
        loop {
            match self.conn.wait_for_event()? {
                Event::SelectionRequest(request) => self.answer(&request)?,
                Event::SelectionClear(event) => {
                    let replaced = lock(&self.offer).take_if(|offer| offer.window == event.owner);
                    if let Some(offer) = replaced {
                        self.conn.destroy_window(offer.window)?;
                        if let Some(number) = offer.number {
                            self.news.send(News::Replaced(number));
                        }
                    }
                }
                _ => {} // also errors, about windows that are gone by now
            }
            self.conn.flush()?;
        }
    }

    /// Soon, because the app may ask for another format too.
    fn pasted(&self, number: u64) {
        let news = self.news.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(25));
            news.send(News::Pasted(number));
        });
    }

    fn answer(&self, request: &SelectionRequestEvent) -> Result<()> {
        let property = if request.property == x11rb::NONE { request.target } else { request.property };
        let known = lock(&self.offer).as_mut().filter(|offer| offer.window == request.owner).map(|offer| {
            let targets: Vec<Atom> = offer.formats.iter().map(|(format, _)| *format).collect();
            let found = offer.formats.iter().find(|(format, _)| *format == request.target);
            let read = found.is_some() && !offer.marks.contains(&request.target);
            if read {
                offer.read = now();
            }
            let pasted = read && offer.pasting;
            if pasted {
                offer.pasting = false;
            }
            (targets, found.map(|(_, contents)| contents.clone()), offer.number.filter(|_| pasted))
        });
        let to = request.requestor;
        let answered = match known {
            Some((mut targets, ..)) if request.target == self.atoms.TARGETS => {
                targets.push(self.atoms.TARGETS);
                self.conn.change_property32(PropMode::REPLACE, to, property, AtomEnum::ATOM, &targets)?;
                true
            }
            Some((_, Some(contents), pasted)) => {
                self.send(to, property, request.target, &contents)?;
                if let Some(number) = pasted {
                    self.pasted(number);
                }
                true
            }
            _ => false,
        };
        let notice = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: request.time,
            requestor: to,
            selection: request.selection,
            target: request.target,
            property: if answered { property } else { x11rb::NONE },
        };
        self.conn.send_event(false, to, EventMask::NO_EVENT, notice)?;
        Ok(())
    }

    /// All of it, before the other one hears of it. The usual way for something large is to let it ask for each part,
    /// but then GNOME 50 and 51 stop after the first one: `flush` in `meta-x11-selection-input-stream.c` forgets
    /// who waits for the second one.
    fn send(&self, to: Window, property: Atom, kind: Atom, contents: &Contents) -> Result<()> {
        let mut part = vec![0; PART];
        let mut sent = 0;
        loop {
            let bytes = match contents {
                Contents::Bytes(bytes) => &bytes[sent.min(bytes.len())..(sent + PART).min(bytes.len())],
                Contents::File(file) => {
                    let count = read_at(file, &mut part, sent as u64)?;
                    &part[..count]
                }
            };
            let mode = if sent == 0 { PropMode::REPLACE } else { PropMode::APPEND };
            if sent > 0 && bytes.is_empty() {
                return Ok(());
            }
            self.conn.change_property8(mode, to, property, kind, bytes)?;
            if bytes.is_empty() {
                return Ok(());
            }
            sent += bytes.len();
        }
    }
}
