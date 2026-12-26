//! What apps offer on the clipboard, and what we do. How to get there is different on each desktop.

use std::io::{self, Read};
use std::sync::Arc;
use std::time::Duration;

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use vstack_app::copy::{Contents, HINT, MARKER, Offer, Origin, contents, read, start_of};
use vstack_app::large::{self, Files};
use vstack_ipc::Item;

/// Chromium tells which page or extension a copy comes from.
const PAGE: &str = "chromium/x-source-url";
const EXTENSION: &str = "chrome-extension://";
const EXTENSION_ID: usize = 32;
/// An app that hands over nothing for this long has stopped answering. A large copy may take much longer,
/// as long as some of it keeps coming.
const PATIENCE: Duration = Duration::from_secs(10);
/// Programs that watch the clipboard read a new copy at once. Nobody pastes this fast.
pub const TOO_FAST: Duration = Duration::from_millis(100);
/// Some apps read a copy more than once to paste it.
pub const REST: Duration = Duration::from_millis(150);

/// Read a new copy, and add to `app` what is known about where it was made. None if it must not be saved.
pub fn capture(offer: &impl Offer, app: &mut Origin) -> io::Result<Option<(Item, Files)>> {
    // Before anything else, while there is an answer.
    if let Some(extension) = extension(offer)? {
        app.id = format!("{} {extension}", app.id);
    }
    read(offer)
}

/// The browser extension that this was copied from. Not the page: that is nobody's business. It may be a
/// password manager, so without an answer this fails, and nothing is saved.
fn extension(offer: &impl Offer) -> io::Result<Option<String>> {
    if !offer.mimes().iter().any(|mime| mime == PAGE) {
        return Ok(None);
    }
    let address = start_of(offer, PAGE, (EXTENSION.len() + EXTENSION_ID) as u64)?;
    if address.is_empty() {
        return Err(io::Error::other("the browser didn't tell where it comes from"));
    }
    Ok(String::from_utf8(address).ok().filter(|address| address.starts_with(EXTENSION)))
}

/// Everything to offer for an item, with our marks. It stays whole when the item is deleted.
pub fn formats(item: &Item, files: &Files, plain: bool, secret: bool) -> Vec<(String, Contents)> {
    let detached = files.iter().map(|(mime, file)| {
        let copy = large::detach(file).map_or_else(
            |error| {
                eprintln!("vstack: a large copy only lasts until it is deleted: {error}");
                file.clone()
            },
            Arc::new,
        );
        (mime.clone(), copy)
    });
    let mut formats = contents(item, &detached.collect(), plain);
    formats.push((MARKER.into(), Contents::Bytes(Arc::default())));
    if secret {
        // Other clipboard histories don't read these.
        formats.push((HINT.into(), Contents::Bytes(b"secret".as_slice().into())));
    }
    formats
}

/// Reads what another app writes, for as long as something keeps coming.
pub struct Patient {
    pipe: io::PipeReader,
    patience: Duration,
}

impl Patient {
    pub fn new(pipe: io::PipeReader) -> Self {
        Self { pipe, patience: PATIENCE }
    }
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

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::thread;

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
