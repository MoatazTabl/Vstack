//! What is taken from the clipboard for a copy, and what is offered to paste it again.

use crate::tr;
use std::fs::File;
use std::hash::{BuildHasher, RandomState};
use std::io::{self, Read, Write};
use std::sync::Arc;

use vstack_ipc::{Item, LARGE, MAX_BYTES};
use vstack_logic::files::{self, GNOME_FILES, URI_LIST};
use vstack_logic::html;

use crate::large::{self, Files, is_image};
use crate::system;

/// Of a long text. The rest can be pasted, but not found.
const MAX_TEXT: usize = 100_000;
/// Of a list of files.
const MAX_LIST: u64 = 1_000_000;
pub const TEXT: &str = "text/plain;charset=utf-8";
const HTML: &str = "text/html";
/// Its value is "secret" for passwords. Other systems have marks of their own, which are turned into this.
pub const HINT: &str = "x-kde-passwordManagerHint";
pub const MARKER: &str = "application/x-vstack"; // recognises our own copies
/// Names an app may offer for each format we store, best first.
const SOURCES: [(&str, &[&str]); 3] = [
    (TEXT, &[TEXT, "UTF8_STRING", "text/plain"]),
    (HTML, &[HTML]),
    ("text/rtf", &["text/rtf", "application/rtf"]),
];
/// Apps offer the same image in several formats. The ones that lose nothing and most apps can read go
/// first.
pub const IMAGES: [&str; 6] =
    ["image/png", "image/jpeg", "image/webp", "image/gif", "image/svg+xml", "image/bmp"];

/// A copy that was read completely.
pub struct Copied {
    /// Higher than those of all copies that were made before.
    pub number: u64,
    pub item: Item,
    pub files: Files,
    pub app: Origin,
}

/// Where something was copied.
#[derive(Default)]
pub struct Origin {
    /// Its id if it has no name.
    pub name: String,
    /// Also the one that had the focus just before.
    pub id: String,
}

/// What an app put on the clipboard.
pub trait Offer {
    fn mimes(&self) -> Vec<String>;
    /// Only for what is in `mimes`.
    fn open(&self, mime: &str) -> io::Result<impl Read>;
}

/// The start of something that isn't large.
pub fn start_of(offer: &impl Offer, mime: &str, limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    offer.open(mime)?.take(limit).read_to_end(&mut bytes)?;
    Ok(bytes)
}

#[derive(Clone)]
pub enum Contents {
    Bytes(Arc<[u8]>),
    File(Arc<File>),
}

impl Contents {
    pub fn write(&self, mut to: impl Write) -> io::Result<()> {
        match self {
            Self::Bytes(bytes) => to.write_all(bytes),
            Self::File(file) => io::copy(&mut large::Reader::new(file), &mut to).map(drop),
        }
    }
}

/// What to offer for an item: every saved format, or only its text.
pub fn contents(item: &Item, files: &Files, plain: bool) -> Vec<(String, Contents)> {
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

/// None if it must not be saved, or if there is nothing in it that can be.
pub fn read(offer: &impl Offer) -> io::Result<Option<(Item, Files)>> {
    let offered = offer.mimes();
    let offers = |name: &str| offered.iter().any(|mime| mime == name);
    if offers(MARKER) {
        return Ok(None);
    }
    if offers(HINT) {
        let hint = start_of(offer, HINT, 64)?;
        // No answer may mean that something else was copied by now, not that this is harmless.
        if hint.is_empty() || hint.starts_with(b"secret") {
            return Ok(None);
        }
    }
    let image = IMAGES.iter().find(|name| offers(name)).map(ToString::to_string);
    let image = image.or_else(|| offered.iter().find(|mime| is_image(mime)).cloned());
    let mut copy = Copy::default();
    if image.is_none() && offers(URI_LIST) {
        let list = start_of(offer, URI_LIST, MAX_LIST)?;
        let uris = files::uris(&list);
        if !uris.is_empty() && !files::is_web(&uris) {
            let paths: Vec<String> = uris.iter().map(|uri| files::shorten(&files::path(uri))).collect();
            let mut formats = vec![(URI_LIST.to_string(), list)];
            if offers(TEXT) {
                formats.push((TEXT.into(), start_of(offer, TEXT, MAX_LIST)?));
            }
            return item(paths.join("\n"), formats, Files::new());
        }
    }
    for (mime, names) in SOURCES {
        if let Some(name) = names.iter().find(|name| offers(name))
            && !copy.read(offer, name, mime)?
        {
            return Ok(None);
        }
    }
    copy.add_text()?;
    let text = copy.text()?;
    // Office apps offer a picture of what is copied too, and browsers the address of an image.
    let Some(image) = image.filter(|_| text.is_empty() || is_address(&text)) else {
        return if text.is_empty() { Ok(None) } else { item(text, copy.formats, copy.files) };
    };
    copy.formats.retain(|(mime, _)| mime == HTML);
    copy.files.clear();
    if !copy.read(offer, &image, &image)? {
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

/// Files that are offered to be pasted, by their addresses.
pub fn files_item(uris: &[String]) -> io::Result<(Item, Files)> {
    let text: Vec<String> = uris.iter().map(|uri| files::shorten(&files::path(uri))).collect();
    let list = (URI_LIST.to_string(), uris.join("\r\n").into_bytes());
    item(text.join("\n"), vec![list], Files::new())?.ok_or_else(|| io::ErrorKind::Other.into())
}

fn item(text: String, formats: Vec<(String, Vec<u8>)>, files: Files) -> io::Result<Option<(Item, Files)>> {
    let sizes = files.iter().map(|(mime, file)| Ok((mime.clone(), file.metadata()?.len())));
    let large = sizes.collect::<io::Result<_>>()?;
    Ok(Some((Item { id: new_id(), text, pinned: false, formats, large }, files)))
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
    fn read(&mut self, offer: &impl Offer, name: &str, mime: &str) -> io::Result<bool> {
        let mut pipe = offer.open(name)?;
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
            system().notify(tr!("That copy is over 50 MB, so it was not saved."));
        }
        Ok(self.bytes <= MAX_BYTES)
    }

    /// Some apps only copy HTML. Then its text is saved beside it, to show, find and paste it.
    fn add_text(&mut self) -> io::Result<()> {
        let is_text = |mime: &str| mime == TEXT;
        if self.formats.iter().any(|(mime, _)| is_text(mime))
            || self.files.iter().any(|(mime, _)| is_text(mime))
        {
            return Ok(());
        }
        let text = if let Some((_, bytes)) = self.formats.iter().find(|(mime, _)| mime == HTML) {
            html::to_text(&String::from_utf8_lossy(bytes))
        } else if let Some((_, file)) = self.files.iter().find(|(mime, _)| mime == HTML) {
            html::to_text(&large::text(file, MAX_BYTES)?)
        } else {
            return Ok(());
        };
        if text.trim().is_empty() {
            return Ok(());
        }
        if text.len() <= LARGE {
            self.formats.push((TEXT.into(), text.into()));
        } else {
            let mut file = large::unnamed()?;
            file.write_all(text.as_bytes())?;
            self.files.push((TEXT.into(), Arc::new(file)));
        }
        Ok(())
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

/// Never the same twice.
pub fn new_id() -> String {
    let random = |place: u8| RandomState::new().hash_one((place, std::time::SystemTime::now()));
    format!("{:016x}-{:016x}", random(0), random(1))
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

    #[test]
    fn an_image_has_no_text() {
        let image = [("image/png", "png"), (HTML, "<img>")];
        assert_eq!(offered(&image, "Image 1 × 1", true).len(), 2);
        assert!(is_address("https://example.com/a.png\n") && is_address("/tmp/a.png"));
        assert!(!is_address("A1\tB1") && !is_address("word"));
    }

    #[test]
    fn a_copy_with_only_html_has_its_text_too() {
        let html = |text: &str| Copy { formats: vec![(HTML.into(), text.into())], ..Copy::default() };
        let mut copy = html("<p>a <b>bold</b> word</p>");
        copy.add_text().unwrap();
        assert_eq!(copy.text().unwrap(), "a bold word");
        assert_eq!(copy.formats[0].1, b"<p>a <b>bold</b> word</p>");
        let mut long = html(&"<p>word</p>".repeat(20_000));
        long.add_text().unwrap();
        assert!(long.formats.len() == 1 && long.text().unwrap().starts_with("word\nword"));
        // The address of an image, from a browser.
        let mut image = html("<img src=\"https://example.com/a.png\">");
        image.add_text().unwrap();
        assert!(image.text().unwrap().is_empty());
    }

    #[test]
    fn ids_are_never_the_same() {
        let ids: std::collections::HashSet<String> = (0..10_000).map(|_| new_id()).collect();
        assert_eq!(ids.len(), 10_000);
    }
}
