//! Notices every copy and offers saved ones, through ext-data-control. Never logs what was copied.

use std::fs;
use std::io::{self, Read, Write};
use std::os::fd::AsFd;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use smithay_client_toolkit::dispatch2::Dispatch2;
use smithay_client_toolkit::reexports::calloop::channel::Sender;
use smithay_client_toolkit::reexports::client::backend::ObjectData;
use smithay_client_toolkit::reexports::client::globals::{BindError, GlobalList};
use smithay_client_toolkit::reexports::client::protocol::wl_seat::WlSeat;
use smithay_client_toolkit::reexports::client::{Connection, QueueHandle};
use smithay_client_toolkit::reexports::protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1::{self, ExtDataControlDeviceV1},
    ext_data_control_manager_v1::ExtDataControlManagerV1,
    ext_data_control_offer_v1::{self, ExtDataControlOfferV1},
    ext_data_control_source_v1::{self, ExtDataControlSourceV1},
};
use vstack_ipc::Item;

use crate::bus::News;
use crate::desktop::{Desktop, Quiet};
use crate::{Mailbox, bus, lock};

const MAX_BYTES: usize = 100 * 1024; // per item, all formats together
const TEXT: &str = "text/plain;charset=utf-8";
const HINT: &str = "x-kde-passwordManagerHint";
const MARKER: &str = "application/x-vstack"; // recognises our own copies
/// KDE's own clipboard puts its latest copy back when the app that offered it closes. Saving that
/// would bring back copies that were removed here.
const PUT_BACK: &str = "application/x-kde-onlyReplaceEmpty";
/// At login, and when Plasma restarts, it does so twice, with the marker and without, in any order. The
/// first copy without it is not a new one if it comes this soon after the start, or after the one with
/// the marker.
const LOGIN: Duration = Duration::from_secs(15);
const LOGIN_REST: Duration = Duration::from_secs(1);
/// Programs that watch the clipboard read a new copy at once. Nobody pastes this fast.
const TOO_FAST: Duration = Duration::from_millis(100);
/// Some apps read a copy more than once to paste it.
const REST: Duration = Duration::from_millis(150);
/// Names an app may offer for each format we store, best first.
const SOURCES: [(&str, &[&str]); 3] = [
    (TEXT, &[TEXT, "UTF8_STRING", "text/plain"]),
    ("text/html", &["text/html"]),
    ("text/rtf", &["text/rtf", "application/rtf"]),
];

pub struct Clipboard {
    manager: ExtDataControlManagerV1,
    device: Option<ExtDataControlDeviceV1>,
    copies: Sender<Item>,
    /// Counts the copies, so one that was replaced while it was read can be dropped.
    latest: Arc<AtomicU64>,
    /// Until when the first copy may be one that was put back at login.
    login: Option<Instant>,
}

impl Clipboard {
    pub fn new(
        globals: &GlobalList,
        qh: &QueueHandle<Desktop>,
        copies: Sender<Item>,
    ) -> Result<Self, BindError> {
        let manager = globals.bind(qh, 1..=1, Quiet)?;
        Ok(Self {
            manager,
            device: None,
            copies,
            latest: Arc::default(),
            login: Some(Instant::now() + LOGIN),
        })
    }

    pub fn watch(&mut self, seat: &WlSeat, qh: &QueueHandle<Desktop>) {
        self.device.get_or_insert_with(|| self.manager.get_data_device(seat, qh, Device));
    }

    /// Put an item on the clipboard, in every saved format or as plain text only.
    pub fn offer(&self, item: &Item, plain: bool, qh: &QueueHandle<Desktop>) {
        self.offer_as(item, plain, None, qh);
    }

    /// The same, but tell when it was pasted or replaced.
    pub fn offer_next(&self, item: &Item, number: u64, news: Mailbox, qh: &QueueHandle<Desktop>) {
        self.offer_as(item, false, Some(Watch { number, start: Instant::now(), news }), qh);
    }

    fn offer_as(&self, item: &Item, plain: bool, watch: Option<Watch>, qh: &QueueHandle<Desktop>) {
        let Some(device) = &self.device else { return };
        let mut formats: Vec<(String, Arc<[u8]>)> = vec![(MARKER.into(), Arc::default())];
        let saved = item.formats.iter().find(|(mime, _)| mime == TEXT).map(|(_, bytes)| bytes.as_slice());
        let text: Arc<[u8]> = saved.unwrap_or(item.text.as_bytes()).into();
        formats.extend(SOURCES[0].1.iter().map(|name| (name.to_string(), text.clone())));
        if !plain {
            let rich = item.formats.iter().filter(|(mime, _)| mime != TEXT);
            formats.extend(rich.map(|(mime, bytes)| (mime.clone(), bytes.as_slice().into())));
        }
        if watch.is_some() {
            // KDE's own clipboard doesn't read these.
            formats.push((HINT.into(), b"secret".as_slice().into()));
        }
        let mimes: Vec<String> = formats.iter().map(|(mime, _)| mime.clone()).collect();
        let source = self.manager.create_data_source(qh, Source { formats, watch });
        mimes.into_iter().for_each(|mime| source.offer(mime));
        device.set_selection(Some(&source));
    }

    /// Plasma restarts, and will do the same as at login.
    pub fn expect_put_back(&mut self) {
        self.login = Some(Instant::now() + LOGIN);
    }

    fn capture(&mut self, offer: ExtDataControlOfferV1, paused: bool, conn: &Connection) {
        let now = Instant::now();
        if mimes(&offer).iter().any(|mime| mime == PUT_BACK) {
            self.login = self.login.map(|end| end.min(now + LOGIN_REST));
            return offer.destroy();
        }
        if self.login.take().is_some_and(|end| now < end) || paused {
            return offer.destroy();
        }
        let number = self.latest.fetch_add(1, Ordering::Relaxed) + 1;
        let (latest, copies, conn) = (self.latest.clone(), self.copies.clone(), conn.clone());
        // A thread, because the other app decides how long this takes.
        thread::spawn(move || {
            match read(&offer, &conn) {
                Ok(Some(item)) if latest.load(Ordering::Relaxed) == number => {
                    let _ = copies.send(item);
                }
                Ok(_) => {}
                Err(error) => eprintln!("vstack-kde: could not read a copy: {error}"),
            }
            offer.destroy();
            let _ = conn.flush();
        });
    }
}

fn read(offer: &ExtDataControlOfferV1, conn: &Connection) -> io::Result<Option<Item>> {
    let offered = mimes(offer);
    let offers = |name: &str| offered.iter().any(|mime| mime == name);
    // Handled in milestone 4. Such copies often carry text too, which must not be saved as a text item.
    let not_text = |mime: &String| {
        mime.starts_with("image/") || mime == "text/uri-list" || mime == "x-special/gnome-copied-files"
    };
    if offers(MARKER) || offered.iter().any(not_text) {
        return Ok(None);
    }
    if offers(HINT) && transfer(offer, HINT, 64, conn)?.trim_ascii() == b"secret" {
        return Ok(None);
    }
    let mut formats = Vec::new();
    let mut room = MAX_BYTES;
    for (mime, names) in SOURCES {
        let Some(name) = names.iter().find(|name| offers(name)) else { continue };
        let bytes = transfer(offer, name, room + 1, conn)?;
        if bytes.len() > room {
            bus::notify("That copy is over 100 KB, so it was not saved.");
            return Ok(None);
        }
        room -= bytes.len();
        if !bytes.is_empty() {
            formats.push((mime.to_string(), bytes));
        }
    }
    // shortcut: copies without plain text are skipped, convert HTML like the GNOME version does
    let Some((TEXT, bytes)) = formats.first().map(|(mime, bytes)| (mime.as_str(), bytes)) else {
        return Ok(None);
    };
    let text = String::from_utf8_lossy(bytes).replace('\0', "");
    let id = fs::read_to_string("/proc/sys/kernel/random/uuid")?.trim().to_string();
    Ok((!text.is_empty()).then_some(Item { id, text, pinned: false, formats }))
}

fn transfer(
    offer: &ExtDataControlOfferV1,
    mime: &str,
    limit: usize,
    conn: &Connection,
) -> io::Result<Vec<u8>> {
    let (reader, writer) = io::pipe()?;
    offer.receive(mime.to_string(), writer.as_fd());
    conn.flush().map_err(io::Error::other)?;
    drop(writer);
    let mut bytes = Vec::new();
    reader.take(limit as u64).read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub struct Device;
#[derive(Default)]
pub struct Offer(Mutex<Vec<String>>);
pub struct Source {
    formats: Vec<(String, Arc<[u8]>)>,
    watch: Option<Watch>,
}

/// Tells when an offer was used. Wayland doesn't say what for, so this is a good guess: apps only read
/// the clipboard to paste it.
struct Watch {
    number: u64,
    start: Instant,
    news: Mailbox,
}

fn mimes(offer: &ExtDataControlOfferV1) -> Vec<String> {
    use smithay_client_toolkit::reexports::client::Proxy;
    offer
        .data::<Offer>()
        .map_or_else(Vec::new, |Offer(mimes)| mimes.lock().unwrap_or_else(PoisonError::into_inner).clone())
}

impl Dispatch2<ExtDataControlDeviceV1, Desktop> for Device {
    fn event(
        &self,
        desktop: &mut Desktop,
        _: &ExtDataControlDeviceV1,
        event: ext_data_control_device_v1::Event,
        conn: &Connection,
        _: &QueueHandle<Desktop>,
    ) {
        use ext_data_control_device_v1::Event;
        match event {
            Event::Selection { id: Some(offer) } => {
                let paused = lock(&desktop.pause).left().is_some();
                desktop.clipboard.capture(offer, paused, conn);
            }
            Event::PrimarySelection { id: Some(offer) } => offer.destroy(),
            _ => {}
        }
    }

    fn event_created_child(_: u16, qh: &QueueHandle<Desktop>) -> Arc<dyn ObjectData> {
        qh.make_data::<ExtDataControlOfferV1, _>(Offer::default())
    }
}

impl Dispatch2<ExtDataControlOfferV1, Desktop> for Offer {
    fn event(
        &self,
        _: &mut Desktop,
        _: &ExtDataControlOfferV1,
        event: ext_data_control_offer_v1::Event,
        _: &Connection,
        _: &QueueHandle<Desktop>,
    ) {
        if let ext_data_control_offer_v1::Event::Offer { mime_type } = event {
            self.0.lock().unwrap_or_else(PoisonError::into_inner).push(mime_type);
        }
    }
}

impl Dispatch2<ExtDataControlSourceV1, Desktop> for Source {
    fn event(
        &self,
        _: &mut Desktop,
        source: &ExtDataControlSourceV1,
        event: ext_data_control_source_v1::Event,
        _: &Connection,
        _: &QueueHandle<Desktop>,
    ) {
        use ext_data_control_source_v1::Event;
        match event {
            Event::Send { mime_type, fd } => {
                if let Some((_, bytes)) = self.formats.iter().find(|(mime, _)| *mime == mime_type) {
                    let bytes = bytes.clone();
                    let is_content = ![MARKER, HINT].contains(&mime_type.as_str());
                    let watch =
                        self.watch.as_ref().filter(|watch| is_content && watch.start.elapsed() > TOO_FAST);
                    let watch = watch.map(|watch| (watch.number, watch.news.clone()));
                    // A thread, because the other app decides how fast it reads. It may also stop.
                    thread::spawn(move || {
                        let written = fs::File::from(fd).write_all(&bytes);
                        if let Some((number, news)) = watch.filter(|_| written.is_ok()) {
                            thread::sleep(REST);
                            news.send(News::Pasted(number));
                        }
                    });
                }
            }
            Event::Cancelled => {
                source.destroy();
                if let Some(watch) = &self.watch {
                    watch.news.send(News::Replaced(watch.number));
                }
            }
            _ => {}
        }
    }
}
