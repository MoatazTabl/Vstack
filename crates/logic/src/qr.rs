//! QR codes, for a phone to scan. They are made here, so nothing goes over a network.

use qrcodegen::{QrCode, QrCodeEcc, QrSegment, Version};
use serde_json::{Value, json};

use crate::kind::Kind;
use crate::links;

/// 105 squares a side. In the preview, the squares of a larger one get too small for the camera of a phone.
const LARGEST: u8 = 22;
/// 73 squares a side. With what it takes to repair the part under the logo, a longer text would need more
/// and smaller ones than without it.
const LARGEST_WITH_LOGO: u8 = 14;

/// The squares line by line, "1" for a dark one, and how many are on each side. `logo` is how many of those
/// in the middle the logo can cover, or 0. Nothing if the text is too long.
pub fn code(text: &str, kind: Kind) -> Option<Value> {
    // With "https://", or a phone would only show the text of a link.
    let link = if kind == Kind::Link { links::address(text) } else { None };
    let segments = QrSegment::make_segments(link.as_deref().unwrap_or(text));
    // With more repair than asked for, if there is space.
    let encode = |repair, largest| {
        QrCode::encode_segments_advanced(&segments, repair, Version::MIN, Version::new(largest), None, true)
            .ok()
    };
    let (logo, code) = match encode(QrCodeEcc::High, LARGEST_WITH_LOGO) {
        // About a 16th of all squares, and 30% can be repaired. Odd like the size, to be in the middle.
        Some(code) => ((code.size() / 4) | 1, code),
        None => (0, encode(QrCodeEcc::Low, LARGEST)?),
    };
    let size = code.size();
    let squares = (0..size).flat_map(|y| (0..size).map(move |x| (x, y)));
    let squares: String = squares.map(|(x, y)| if code.get_module(x, y) { '1' } else { '0' }).collect();
    Some(json!({"size": size, "squares": squares, "logo": logo}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_becomes_squares() {
        let small = code("hello", Kind::Text).unwrap();
        let squares = small["squares"].as_str().unwrap();
        assert_eq!((&small["size"], squares.len()), (&json!(21), 21 * 21));
        assert!(squares.starts_with("11111110"), "the corner that a phone looks for");
        assert!(code("مرحبا يا عالم 🎉", Kind::Text).is_some());
    }

    #[test]
    fn a_link_gets_what_a_phone_needs_to_open_it() {
        assert_eq!(code("www.example.com\n", Kind::Link), code("https://www.example.com", Kind::Text));
        assert_ne!(code("www.example.com", Kind::Text), code("https://www.example.com", Kind::Text));
    }

    #[test]
    fn only_a_short_text_has_space_for_the_logo() {
        let logo = |length| code(&"a".repeat(length), Kind::Text).unwrap()["logo"].as_i64().unwrap();
        assert_eq!((logo(1), logo(190), logo(300), logo(1000)), (5, 19, 0, 0));
    }

    #[test]
    fn a_long_text_is_refused() {
        assert!(code(&"a".repeat(1000), Kind::Text).is_some());
        assert!(code(&"a".repeat(1004), Kind::Text).is_none());
    }
}
