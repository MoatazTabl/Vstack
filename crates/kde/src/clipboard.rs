//! Notices every copy and offers saved ones, through ext-data-control. Never logs what was copied.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::fd::AsFd;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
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
use vstack_ipc::{Item, LARGE, MAX_BYTES};

use crate::bus::News;
use crate::desktop::{Desktop, Quiet};
use crate::files::{self, GNOME_FILES, URI_LIST};
use crate::large::{self, Files, is_image};
use crate::paste::App;
use crate::{Mailbox, bus, lock};

/// Of a long text. The rest can be pasted, but not found.
const MAX_TEXT: usize = 100_000;
/// Of a list of files.
const MAX_LIST: u64 = 1_000_000;
pub const TEXT: &str = "text/plain;charset=utf-8";
const HTML: &str = "text/html";
const HINT: &str = "x-kde-passwordManagerHint";
/// Chromium tells which page or extension a copy comes from.
const PAGE: &str = "chromium/x-source-url";
const EXTENSION: &str = "chrome-extension://";
const EXTENSION_ID: usize = 32;
const MARKER: &str = "application/x-vstack"; // recognises our own copies
/// KDE's own clipboard puts its latest copy back when the app that offered it closes. Saving that
/// would bring back copies that were removed here.
const PUT_BACK: &str = "application/x-kde-onlyReplaceEmpty";
/// At login, and when Plasma restarts, it does so twice, with the marker and without, in any order. The
/// first copy without it is not a new one if it comes this soon after the start, or after the one with
/// the marker.
const LOGIN: Duration = Duration::from_secs(15);
const LOGIN_REST: Duration = Duration::from_secs(1);
/// An app that hands over nothing for this long has stopped answering. A large copy may take much longer,
/// as long as some of it keeps coming.
const PATIENCE: Duration = Duration::from_secs(10);
/// Programs that watch the clipboard read a new copy at once. Nobody pastes this fast.
const TOO_FAST: Duration = Duration::from_millis(100);
/// Some apps read a copy more than once to paste it.
const REST: Duration = Duration::from_millis(150);
/// Names an app may offer for each format we store, best first.
const SOURCES: [(&str, &[&str]); 3] = [
    (TEXT, &[TEXT, "UTF8_STRING", "text/plain"]),
    (HTML, &[HTML]),
    ("text/rtf", &["text/rtf", "application/rtf"]),
];
/// Apps offer the same image in several formats. The ones that lose nothing and most apps can read go
/// first.
const IMAGES: [&str; 6] =
    ["image/png", "image/jpeg", "image/webp", "image/gif", "image/svg+xml", "image/bmp"];

/// A copy that was read completely.
pub struct Copied {
    /// Higher than those of all copies that were made before.
    pub number: u64,
    pub item: Item,
    pub files: Files,
    pub app: App,
}

pub struct Clipboard {
    manager: ExtDataControlManagerV1,
    device: Option<ExtDataControlDeviceV1>,
    copies: Sender<Copied>,
    /// Counts the copies, because they aren't always complete in the order they were made.
    count: u64,
    /// Until when the first copy may be one that was put back at login.
    login: Option<Instant>,
}

impl Clipboard {
    pub fn new(
        globals: &GlobalList,
        qh: &QueueHandle<Desktop>,
        copies: Sender<Copied>,
    ) -> Result<Self, BindError> {
        let manager = globals.bind(qh, 1..=1, Quiet)?;
        Ok(Self { manager, device: None, copies, count: 0, login: Some(Instant::now() + LOGIN) })
    }

    pub fn watch(&mut self, seat: &WlSeat, qh: &QueueHandle<Desktop>) {
        self.device.get_or_insert_with(|| self.manager.get_data_device(seat, qh, Device));
    }

    /// Put an item on the clipboard, in every saved format or as plain text only.
    pub fn offer(&self, item: &Item, files: &Files, plain: bool, secret: bool, qh: &QueueHandle<Desktop>) {
        self.offer_as(item, files, plain, secret, None, qh);
    }

    /// The same, but tell when it was pasted or replaced.
    pub fn offer_next(
        &self,
        item: &Item,
        files: &Files,
        number: u64,
        news: Mailbox,
        qh: &QueueHandle<Desktop>,
    ) {
        self.offer_as(item, files, false, true, Some(Watch { number, start: Instant::now(), news }), qh);
    }

    fn offer_as(
        &self,
        item: &Item,
        files: &Files,
        plain: bool,
        secret: bool,
        watch: Option<Watch>,
        qh: &QueueHandle<Desktop>,
    ) {
        let Some(device) = &self.device else { return };
        let detached = files.iter().map(|(mime, file)| {
            let copy = large::detach(file).map_or_else(
                |error| {
                    eprintln!("vstack-kde: a large copy only lasts until it is deleted: {error}");
                    file.clone()
                },
                Arc::new,
            );
            (mime.clone(), copy)
        });
        let mut formats = contents(item, &detached.collect(), plain);
        formats.push((MARKER.into(), Contents::Bytes(Arc::default())));
        if secret {
            // KDE's own clipboard doesn't read these.
            formats.push((HINT.into(), Contents::Bytes(b"secret".as_slice().into())));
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

    fn capture(&mut self, offer: ExtDataControlOfferV1, mut app: App, ignored: bool, conn: &Connection) {
        let now = Instant::now();
        if mimes(&offer).iter().any(|mime| mime == PUT_BACK) {
            self.login = self.login.map(|end| end.min(now + LOGIN_REST));
            return offer.destroy();
        }
        if self.login.take().is_some_and(|end| now < end) || ignored {
            return offer.destroy();
        }
        self.count += 1;
        let (number, copies, conn) = (self.count, self.copies.clone(), conn.clone());
        // A thread, because the other app decides how long this takes. It goes on after something else was
        // copied. What is only asked for then comes back empty.
        thread::spawn(move || {
            // Before anything else, while there is an answer.
            let extension = extension(&offer, &conn);
            match extension.and_then(|extension| Ok((extension, read(&offer, &conn)?))) {
                Ok((extension, Some((item, files)))) => {
                    if let Some(extension) = extension {
                        app.id = format!("{} {extension}", app.id);
                    }
                    let _ = copies.send(Copied { number, item, files, app });
                }
                Ok((_, None)) => {}
                Err(error) => eprintln!("vstack-kde: could not read a copy: {error}"),
            }
            offer.destroy();
            let _ = conn.flush();
        });
    }
}

/// The browser extension that this was copied from. Not the page: that is nobody's business. It may be a
/// password manager, so without an answer this fails, and nothing is saved.
fn extension(offer: &ExtDataControlOfferV1, conn: &Connection) -> io::Result<Option<String>> {
    if !mimes(offer).iter().any(|mime| mime == PAGE) {
        return Ok(None);
    }
    let address = transfer(offer, PAGE, (EXTENSION.len() + EXTENSION_ID) as u64, conn)?;
    if address.is_empty() {
        return Err(io::Error::other("the browser didn't tell where it comes from"));
    }
    Ok(String::from_utf8(address).ok().filter(|address| address.starts_with(EXTENSION)))
}

/// What to offer for an item: every saved format, or only its text.
fn contents(item: &Item, files: &Files, plain: bool) -> Vec<(String, Contents)> {
    let bytes = |bytes: &[u8]| Contents::Bytes(bytes.into());
    let small = item.formats.iter().map(|(mime, saved)| (mime.clone(), bytes(saved)));
    let large = files.iter().map(|(mime, file)| (mime.clone(), Contents::File(file.clone())));
    let mut formats: Vec<(String, Contents)> = small.chain(large).collect();
    if formats.iter().any(|(mime, _)| is_image(mime)) {
        return formats; // it has no text
    }
    let list = item.formats.iter().find(|(mime, _)| mime == URI_LIST).map(|(_, list)| files::uris(list));
    let saved = formats.iter().position(|(mime, _)| mime == TEXT).map(|index| formats.remove(index).1);
    let text = saved.unwrap_or_else(|| match &list {
        Some(uris) => {
            bytes(uris.iter().map(|uri| files::path(uri)).collect::<Vec<_>>().join("\n").as_bytes())
        }
        None => bytes(item.text.as_bytes()),
    });
    if plain {
        formats.clear();
    } else if let Some(uris) = list {
        // Always a copy: files that were cut are only moved once.
        formats.push((GNOME_FILES.into(), bytes(format!("copy\n{}", uris.join("\n")).as_bytes())));
    }
    formats.extend(SOURCES[0].1.iter().map(|name| (name.to_string(), text.clone())));
    formats
}

fn read(offer: &ExtDataControlOfferV1, conn: &Connection) -> io::Result<Option<(Item, Files)>> {
    let offered = mimes(offer);
    let offers = |name: &str| offered.iter().any(|mime| mime == name);
    if offers(MARKER) {
        return Ok(None);
    }
    if offers(HINT) {
        let hint = transfer(offer, HINT, 64, conn)?;
        // No answer may mean that something else was copied by now, not that this is harmless.
        if hint.is_empty() || hint.starts_with(b"secret") {
            return Ok(None);
        }
    }
    let image = IMAGES.iter().find(|name| offers(name)).map(ToString::to_string);
    let image = image.or_else(|| offered.iter().find(|mime| is_image(mime)).cloned());
    let mut copy = Copy::default();
    if image.is_none() && offers(URI_LIST) {
        let list = transfer(offer, URI_LIST, MAX_LIST, conn)?;
        let uris = files::uris(&list);
        if !uris.is_empty() && !files::is_web(&uris) {
            let paths: Vec<String> = uris.iter().map(|uri| files::shorten(&files::path(uri))).collect();
            let mut formats = vec![(URI_LIST.to_string(), list)];
            if offers(TEXT) {
                formats.push((TEXT.into(), transfer(offer, TEXT, MAX_LIST, conn)?));
            }
            return item(paths.join("\n"), formats, Files::new());
        }
    }
    for (mime, names) in SOURCES {
        if let Some(name) = names.iter().find(|name| offers(name))
            && !copy.read(offer, name, mime, conn)?
        {
            return Ok(None);
        }
    }
    let text = copy.text()?;
    // Office apps offer a picture of what is copied too, and browsers the address of an image.
    let Some(image) = image.filter(|_| text.is_empty() || is_address(&text)) else {
        // shortcut: copies without plain text are skipped, convert HTML like the GNOME version does
        return if text.is_empty() { Ok(None) } else { item(text, copy.formats, copy.files) };
    };
    copy.formats.retain(|(mime, _)| mime == HTML);
    copy.files.clear();
    if !copy.read(offer, &image, &image, conn)? {
        return Ok(None);
    }
    // Always a file, or there would be two ways to show an image.
    if let Some((mime, bytes)) = copy.formats.pop_if(|(mime, _)| *mime == image) {
        let mut file = large::unnamed()?;
        file.write_all(&bytes)?;
        copy.files.push((mime, Arc::new(file)));
    }
    let Some((_, file)) = copy.files.first() else { return Ok(None) };
    let text = match large::dimensions(file) {
        Some((width, height)) => format!("Image {width} × {height}"),
        None => "Image".into(),
    };
    item(text, copy.formats, copy.files)
}

/// A new item that is only this text.
pub fn text_item(text: &str) -> io::Result<(Item, Files)> {
    let (mut formats, mut files) = (Vec::new(), Files::new());
    if text.len() <= LARGE {
        formats.push((TEXT.into(), text.into()));
    } else {
        let mut file = large::unnamed()?;
        file.write_all(text.as_bytes())?;
        files.push((TEXT.into(), Arc::new(file)));
    }
    item(text.chars().take(MAX_TEXT).collect(), formats, files)?.ok_or_else(|| io::ErrorKind::Other.into())
}

fn item(text: String, formats: Vec<(String, Vec<u8>)>, files: Files) -> io::Result<Option<(Item, Files)>> {
    let id = fs::read_to_string("/proc/sys/kernel/random/uuid")?.trim().to_string();
    let sizes = files.iter().map(|(mime, file)| Ok((mime.clone(), file.metadata()?.len())));
    let large = sizes.collect::<io::Result<_>>()?;
    Ok(Some((Item { id, text, pinned: false, formats, large }, files)))
}

/// Whether a text is only the address or the path of something.
fn is_address(text: &str) -> bool {
    let text = text.trim();
    !text.contains(char::is_whitespace) && (text.contains("://") || text.starts_with(['/', '~']))
}

/// What was read from an offer so far.
#[derive(Default)]
struct Copy {
    formats: Vec<(String, Vec<u8>)>,
    files: Files,
    bytes: u64,
}

impl Copy {
    /// Returns false, and tells the user, if everything together is too large.
    fn read(
        &mut self,
        offer: &ExtDataControlOfferV1,
        name: &str,
        mime: &str,
        conn: &Connection,
    ) -> io::Result<bool> {
        let mut pipe = open(offer, name, conn)?;
        let mut start = Vec::new();
        (&mut pipe).take(LARGE as u64 + 1).read_to_end(&mut start)?;
        if start.len() <= LARGE {
            self.bytes += start.len() as u64;
            if !start.is_empty() {
                self.formats.push((mime.into(), start));
            }
        } else {
            let mut file = large::unnamed()?;
            file.write_all(&start)?;
            let room = (MAX_BYTES + 1).saturating_sub(self.bytes + start.len() as u64);
            self.bytes += start.len() as u64 + io::copy(&mut pipe.take(room), &mut file)?;
            self.files.push((mime.into(), Arc::new(file)));
        }
        if self.bytes > MAX_BYTES {
            bus::notify("That copy is over 50 MB, so it was not saved.");
        }
        Ok(self.bytes <= MAX_BYTES)
    }

    /// Enough of the text to show and search it.
    fn text(&self) -> io::Result<String> {
        if let Some((_, bytes)) = self.formats.iter().find(|(mime, _)| mime == TEXT) {
            return Ok(String::from_utf8_lossy(bytes).replace('\0', ""));
        }
        let Some((_, file)) = self.files.iter().find(|(mime, _)| mime == TEXT) else {
            return Ok(String::new());
        };
        Ok(large::text(file, 4 * MAX_TEXT as u64)?.chars().take(MAX_TEXT).collect())
    }
}

fn open(offer: &ExtDataControlOfferV1, mime: &str, conn: &Connection) -> io::Result<Patient> {
    let (pipe, writer) = io::pipe()?;
    offer.receive(mime.to_string(), writer.as_fd());
    conn.flush().map_err(io::Error::other)?;
    Ok(Patient { pipe, patience: PATIENCE })
}

/// Reads what another app writes, for as long as something keeps coming.
struct Patient {
    pipe: io::PipeReader,
    patience: Duration,
}

impl Read for Patient {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let patience = Timespec::try_from(self.patience).map_err(io::Error::other)?;
        // A signal may interrupt this. Whoever reads tries again then.
        if poll(&mut [PollFd::new(&self.pipe, PollFlags::IN)], Some(&patience))? == 0 {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "the app stopped answering"));
        }
        self.pipe.read(bytes)
    }
}

/// The start of something that isn't large.
fn transfer(offer: &ExtDataControlOfferV1, mime: &str, limit: u64, conn: &Connection) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    open(offer, mime, conn)?.take(limit).read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub struct Device;
#[derive(Default)]
pub struct Offer(Mutex<Vec<String>>);
#[derive(Clone)]
enum Contents {
    Bytes(Arc<[u8]>),
    File(Arc<File>),
}

impl Contents {
    fn write(&self, mut to: File) -> io::Result<()> {
        match self {
            Self::Bytes(bytes) => to.write_all(bytes),
            Self::File(file) => io::copy(&mut large::reopen(file)?, &mut to).map(drop),
        }
    }
}

pub struct Source {
    formats: Vec<(String, Contents)>,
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
                // Now, because some apps hide right after copying.
                let source = desktop.paster.source();
                let ignored =
                    lock(&desktop.pause).left().is_some() || desktop.paster.comes_from(&desktop.excluded);
                desktop.clipboard.capture(offer, source, ignored, conn);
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
                if let Some((_, contents)) = self.formats.iter().find(|(mime, _)| *mime == mime_type) {
                    let contents = contents.clone();
                    let is_content = ![MARKER, HINT].contains(&mime_type.as_str());
                    let watch =
                        self.watch.as_ref().filter(|watch| is_content && watch.start.elapsed() > TOO_FAST);
                    let watch = watch.map(|watch| (watch.number, watch.news.clone()));
                    // A thread, because the other app decides how fast it reads. It may also stop.
                    thread::spawn(move || {
                        let written = contents.write(File::from(fd));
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

#[cfg(test)]
mod tests {
    use super::*;

    fn offered(formats: &[(&str, &str)], text: &str, plain: bool) -> Vec<(String, String)> {
        let formats =
            formats.iter().map(|(mime, text)| (mime.to_string(), text.as_bytes().to_vec())).collect();
        let item = Item { id: String::new(), text: text.into(), pinned: false, formats, large: Vec::new() };
        let mut all = contents(&item, &Files::new(), plain);
        all.retain(|(mime, _)| !["UTF8_STRING", "text/plain"].contains(&mime.as_str()));
        let text = |contents| match contents {
            Contents::Bytes(bytes) => String::from_utf8(bytes.to_vec()).unwrap(),
            Contents::File(_) => panic!(),
        };
        all.into_iter().map(|(mime, contents)| (mime, text(contents))).collect()
    }

    #[test]
    fn files_are_offered_as_a_copy() {
        let list = [(URI_LIST, "file:///tmp/a%20b\r\nfile:///c\r\n")];
        let all = offered(&list, "/tmp/a b\n/c", false);
        assert_eq!(all[0], (URI_LIST.into(), list[0].1.into()));
        assert_eq!(all[1], (GNOME_FILES.into(), "copy\nfile:///tmp/a%20b\nfile:///c".into()));
        assert_eq!(all[2], (TEXT.into(), "/tmp/a b\n/c".into()));
        assert_eq!(offered(&list, "", true), [all[2].clone()]);
    }

    /// Reads from an app that writes this many parts, this far apart, and then waits before it is done.
    fn read_from(parts: usize, pause: u64, rest: u64) -> io::Result<usize> {
        let (pipe, mut writer) = io::pipe().unwrap();
        let app = thread::spawn(move || {
            for _ in 0..parts {
                thread::sleep(Duration::from_millis(pause));
                let _ = writer.write_all(b"part");
            }
            thread::sleep(Duration::from_millis(rest));
        });
        let read = Patient { pipe, patience: Duration::from_millis(250) }.read_to_end(&mut Vec::new());
        app.join().unwrap();
        read
    }

    #[test]
    fn a_slow_app_has_time_as_long_as_it_goes_on() {
        assert_eq!(read_from(12, 50, 0).unwrap(), 48, "much longer than it may be silent");
        assert_eq!(read_from(1, 0, 600).unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert_eq!(read_from(0, 0, 600).unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert_eq!(read_from(0, 0, 0).unwrap(), 0);
    }

    #[test]
    fn an_image_has_no_text() {
        let image = [("image/png", "png"), (HTML, "<img>")];
        assert_eq!(offered(&image, "Image 1 × 1", true).len(), 2);
        assert!(is_address("https://example.com/a.png\n") && is_address("/tmp/a.png"));
        assert!(!is_address("A1\tB1") && !is_address("word"));
    }
}
