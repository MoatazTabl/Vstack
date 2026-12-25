//! Notices every copy and offers saved ones, through ext-data-control. Never logs what was copied.

use std::fs::File;
use std::io::{self, Read};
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
use vstack_ipc::Item;

use crate::desktop::{Desktop, Quiet};
use vstack_app::copy::{self, Contents, Copied, HINT, MARKER, Origin, contents, read, start_of};
use vstack_app::large::{self, Files};
use vstack_app::{Mailbox, News, lock};

/// Chromium tells which page or extension a copy comes from.
const PAGE: &str = "chromium/x-source-url";
const EXTENSION: &str = "chrome-extension://";
const EXTENSION_ID: usize = 32;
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
    /// `begun` is when the program started. If the clipboard is only turned on later, what is on it then was copied
    /// before that, but the next copy is a new one.
    pub fn new(
        globals: &GlobalList,
        qh: &QueueHandle<Desktop>,
        copies: Sender<Copied>,
        begun: Instant,
    ) -> Result<Self, BindError> {
        let manager = globals.bind(qh, 1..=1, Quiet)?;
        let login = (begun + LOGIN).max(Instant::now() + LOGIN_REST);
        Ok(Self { manager, device: None, copies, count: 0, login: Some(login) })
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

    fn capture(&mut self, offer: ExtDataControlOfferV1, mut app: Origin, ignored: bool, conn: &Connection) {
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
            match extension.and_then(|extension| Ok((extension, read(&Asked(&offer, &conn))?))) {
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
    let address = start_of(&Asked(offer, conn), PAGE, (EXTENSION.len() + EXTENSION_ID) as u64)?;
    if address.is_empty() {
        return Err(io::Error::other("the browser didn't tell where it comes from"));
    }
    Ok(String::from_utf8(address).ok().filter(|address| address.starts_with(EXTENSION)))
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

/// An offer, and the connection to ask for what is in it.
struct Asked<'a>(&'a ExtDataControlOfferV1, &'a Connection);

impl copy::Offer for Asked<'_> {
    fn mimes(&self) -> Vec<String> {
        mimes(self.0)
    }

    fn open(&self, mime: &str) -> io::Result<impl Read> {
        open(self.0, mime, self.1)
    }
}

pub struct Device;
#[derive(Default)]
pub struct Offer(Mutex<Vec<String>>);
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
    use std::io::Write;

    use super::*;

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
}
