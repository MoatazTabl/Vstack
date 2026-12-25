//! Contents that are too large to keep in memory, such as images. They stay files.

use std::fs::File;
use std::io;
use std::sync::Arc;

/// The MIME type of each, in the same order as in the item.
pub type Files = Vec<Typed>;
pub type Typed = (String, Arc<File>);

pub fn is_image(mime: &str) -> bool {
    mime.starts_with("image/")
}

/// Read from this place on. Others may be in the middle of the same file.
pub fn read_at(file: &File, bytes: &mut [u8], place: u64) -> io::Result<usize> {
    #[cfg(unix)]
    return std::os::unix::fs::FileExt::read_at(file, bytes, place);
    #[cfg(windows)]
    return std::os::windows::fs::FileExt::seek_read(file, bytes, place);
}

/// The width and height of an image, if its format is one of the common ones.
pub fn dimensions(file: &File) -> Option<(u32, u32)> {
    let mut start = [0; 32];
    let length = read_at(file, &mut start, 0).ok()?;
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
        if read_at(file, &mut part, at).ok()? < part.len() {
            return None;
        }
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
    use std::fs;

    use super::*;

    fn size_of(bytes: &[u8]) -> Option<(u32, u32)> {
        let path = std::env::temp_dir().join(format!("vstack-image-{}", std::process::id()));
        fs::write(&path, bytes).unwrap();
        let size = dimensions(&File::open(&path).unwrap());
        fs::remove_file(path).unwrap();
        size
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
}
