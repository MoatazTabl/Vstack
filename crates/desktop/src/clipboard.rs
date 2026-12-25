//! Reads what was copied, and offers what is pasted.

use std::io::{self, Read};
use std::thread;

use vstack_app::copy::{self, Contents, Copied, Offer, Origin};
use vstack_app::large::Files;
use vstack_app::{Mailbox, News, trace};
use vstack_ipc::Item;

use crate::qt;

const PNG: &str = "image/png";

/// Everything that is on the clipboard at the moment.
struct Taken {
    formats: Vec<(String, Vec<u8>)>,
    image: Option<qt::Image>,
}

impl Offer for Taken {
    fn mimes(&self) -> Vec<String> {
        let image = self.image.iter().map(|_| PNG.to_string());
        self.formats.iter().map(|(mime, _)| mime.clone()).chain(image).collect()
    }

    fn open(&self, mime: &str) -> io::Result<impl Read> {
        let bytes = match (&self.image, self.formats.iter().find(|(name, _)| name == mime)) {
            (_, Some((_, bytes))) => bytes.clone(),
            (Some(image), None) if mime == PNG => image.png(),
            _ => Vec::new(),
        };
        Ok(io::Cursor::new(bytes))
    }
}

/// Save the copy with this number. On the thread of the interface, because only that one may ask Qt.
// shortcut: an app that is slow to hand over its copy holds up the interface, so read in a program of its own
// if that turns out to happen
pub fn save(number: u64, app: Origin, news: Mailbox) {
    let types = qt::types();
    let image = types.iter().any(|mime| mime == PNG).then(qt::Image::take).flatten();
    let formats = types.into_iter().filter(|mime| mime != PNG).map(|mime| {
        let bytes = qt::read(&mime);
        (mime, bytes)
    });
    let taken = Taken { formats: formats.filter(|(_, bytes)| !bytes.is_empty()).collect(), image };
    trace(&format!("copy {number} taken"));
    thread::spawn(move || match copy::read(&taken) {
        Ok(Some((item, files))) => news.send(News::Copied(Copied { number, item, files, app })),
        Ok(None) => {}
        Err(error) => eprintln!("vstack: could not read a copy: {error}"),
    });
}

/// Put an item on the clipboard, in every saved format or as plain text only.
pub fn offer(item: &Item, files: &Files, plain: bool, secret: bool, number: u64) {
    let read = |contents: &Contents| {
        let mut bytes = Vec::new();
        contents.write(&mut bytes)?;
        Ok::<_, io::Error>(bytes)
    };
    let formats = copy::contents(item, files, plain).into_iter().filter_map(|(mime, contents)| {
        let bytes = read(&contents).inspect_err(|error| eprintln!("vstack: {mime} is missing: {error}"));
        Some((mime, bytes.ok()?))
    });
    qt::offer(&formats.collect::<Vec<_>>(), number, secret);
}
