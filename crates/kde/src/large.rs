//! Contents that are too large to keep in memory, such as images. They stay files all the way from the
//! app that offers them to the daemon, and back to the app that they are pasted into.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::{AsRawFd, IntoRawFd};
use std::os::unix::fs::FileExt;
use std::sync::{Arc, Mutex};

use rustix::fs::{MemfdFlags, memfd_create};

use crate::{bus, lock};

/// The MIME type of each, in the same order as in the item.
pub type Files = Vec<Typed>;
type Typed = (String, Arc<File>);

/// Images that the daemon may not have yet, by the id of their item.
static NEW: Mutex<Option<HashMap<String, Typed>>> = Mutex::new(None);

/// A file without a name, which is gone once nobody has it open.
pub fn unnamed() -> io::Result<File> {
    Ok(memfd_create("vstack", MemfdFlags::CLOEXEC)?.into())
}

/// The same file, read from its start. Others may be in the middle of it.
pub fn reopen(file: &File) -> io::Result<File> {
    File::open(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

/// A copy in memory. The daemon overwrites its own file when the item is deleted, but what is on the
/// clipboard has to stay whole.
pub fn detach(file: &File) -> io::Result<File> {
    let mut copy = unnamed()?;
    io::copy(&mut reopen(file)?, &mut copy)?;
    Ok(copy)
}

/// All of it as text.
pub fn text(file: &File, limit: u64) -> io::Result<String> {
    let mut bytes = Vec::new();
    reopen(file)?.take(limit).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).replace('\0', ""))
}

pub fn is_image(mime: &str) -> bool {
    mime.starts_with("image/")
}

/// Remember an image until the daemon has it.
pub fn remember(id: &str, files: &Files) {
    if let Some(image) = files.iter().find(|(mime, _)| is_image(mime)) {
        lock(&NEW).get_or_insert_default().insert(id.into(), image.clone());
    }
}

pub fn forget(id: &str) {
    lock(&NEW).get_or_insert_default().remove(id);
}

/// The image of an item, and its type. Not from the thread of the interface, because it may have to wait
/// for the daemon.
pub fn image(id: &str) -> Option<(String, File)> {
    let new = lock(&NEW).as_ref().and_then(|new| new.get(id).cloned());
    match new {
        Some((mime, file)) => Some((mime, reopen(&file).ok()?)),
        None => bus::image(id),
    }
}

/// The same, for Qt to read and close. Below 0 if there is none.
///
/// # Safety
/// `id` ends with a zero.
#[unsafe(no_mangle)]
unsafe extern "C" fn vstack_picture(id: *const std::ffi::c_char) -> std::ffi::c_int {
    // SAFETY: the caller promises that.
    let id = unsafe { std::ffi::CStr::from_ptr(id) }.to_string_lossy();
    image(&id).map_or(-1, |(_, file)| file.into_raw_fd())
}

/// The width and height of an image, if its format is one of the common ones.
pub fn dimensions(file: &File) -> Option<(u32, u32)> {
    let mut start = [0; 32];
    let length = file.read_at(&mut start, 0).ok()?;
    let start = &start[..length];
    let number = |at: usize, bytes: usize, little: bool| {
        let bytes = start.get(at..at + bytes)?;
        let add = |sum: u32, byte: &u8| sum << 8 | u32::from(*byte);
        Some(if little { bytes.iter().rev().fold(0, add) } else { bytes.iter().fold(0, add) })
    };
    let size = if start.starts_with(b"\x89PNG") {
        (number(16, 4, false)?, number(20, 4, false)?)
    } else if start.starts_with(b"GIF8") {
        (number(6, 2, true)?, number(8, 2, true)?)
    } else if start.starts_with(b"BM") {
        // The height is negative if the first line is the one at the top.
        (number(18, 4, true)?, number(22, 4, true)?.cast_signed().unsigned_abs())
    } else if start.starts_with(b"RIFF") {
        match start.get(12..16)? {
            b"VP8 " => (number(26, 2, true)? & 0x3fff, number(28, 2, true)? & 0x3fff),
            b"VP8L" => {
                let bits = number(21, 4, true)?;
                ((bits & 0x3fff) + 1, (bits >> 14 & 0x3fff) + 1)
            }
            b"VP8X" => (number(24, 3, true)? + 1, number(27, 3, true)? + 1),
            _ => return None,
        }
    } else if start.starts_with(b"\xff\xd8") {
        jpeg(file)?
    } else {
        return None;
    };
    (size.0 > 0 && size.1 > 0).then_some(size)
}

/// It is in one of the parts at the start, after others of any length.
fn jpeg(file: &File) -> Option<(u32, u32)> {
    let mut at = 2;
    for _ in 0..100 {
        let mut part = [0; 9];
        file.read_exact_at(&mut part, at).ok()?;
        let [0xff, kind, high, low, _, h1, h0, w1, w0] = part else { return None };
        if matches!(kind, 0xc0..=0xcf) && ![0xc4, 0xc8, 0xcc].contains(&kind) {
            return Some((u16::from_be_bytes([w1, w0]).into(), u16::from_be_bytes([h1, h0]).into()));
        }
        at += 2 + u64::from(u16::from_be_bytes([high, low]));
    }
    None
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn size_of(bytes: &[u8]) -> Option<(u32, u32)> {
        let mut file = unnamed().unwrap();
        file.write_all(bytes).unwrap();
        dimensions(&file)
    }

    #[test]
    fn the_size_of_an_image_is_found() {
        assert_eq!(size_of(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\x05\x56\0\0\x03\0\x08"), Some((1366, 768)));
        assert_eq!(size_of(b"GIF89a\x10\0\x20\x01"), Some((16, 288)));
        let mut jpeg = b"\xff\xd8\xff\xe1\x9c\x42".to_vec();
        jpeg.extend([0; 40_000]);
        jpeg.extend(b"\xff\xc2\0\x11\x08\x02\x58\x03\x20\x03");
        assert_eq!(size_of(&jpeg), Some((800, 600)));
        assert_eq!(size_of(b"RIFF....WEBPVP8X....\0\0\0\0\x7f\x07\0\x37\x04\0"), Some((1920, 1080)));
        for broken in [&b"\x89PNG"[..], b"", b"<svg/>", b"\xff\xd8\xff"] {
            assert_eq!(size_of(broken), None);
        }
    }

    #[test]
    fn a_copy_outlives_the_original() {
        let mut file = unnamed().unwrap();
        file.write_all(b"image").unwrap();
        let copy = detach(&file).unwrap();
        file.write_all_at(&[0; 5], 0).unwrap();
        assert_eq!(text(&copy, 99).unwrap(), "image");
    }

    #[test]
    fn each_reader_starts_at_the_beginning() {
        let mut file = unnamed().unwrap();
        file.write_all("مرحبا".as_bytes()).unwrap();
        assert_eq!((text(&file, 99).unwrap(), text(&file, 4).unwrap()), ("مرحبا".into(), "مر".into()));
    }
}
