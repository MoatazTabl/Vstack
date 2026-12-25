//! QR codes, for a phone to scan. They are made here, so nothing goes over a network.

use qrcodegen::{QrCode, QrCodeEcc, QrSegment, Version};
use serde_json::{Value, json};

use crate::kind::Kind;
use crate::links;

/// 105 squares a side. In the preview, the squares of a larger one get too small for the camera of a phone.
const LARGEST: u8 = 22;

/// The squares line by line, "1" for a dark one, and how many are on each side. Nothing if the text is
/// too long.
pub fn code(text: &str, kind: Kind) -> Option<Value> {
    // With "https://", or a phone would only show the text of a link.
    let link = if kind == Kind::Link { links::address(text) } else { None };
    let segments = QrSegment::make_segments(link.as_deref().unwrap_or(text));
    // It repairs more errors than that if there is space for it.
    let code = QrCode::encode_segments_advanced(
        &segments,
        QrCodeEcc::Low,
        Version::MIN,
        Version::new(LARGEST),
        None,
        true,
    )
    .ok()?;
    let size = code.size();
    let squares = (0..size).flat_map(|y| (0..size).map(move |x| (x, y)));
    let squares: String = squares.map(|(x, y)| if code.get_module(x, y) { '1' } else { '0' }).collect();
    Some(json!({"size": size, "squares": squares}))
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
    fn a_long_text_is_refused() {
        assert!(code(&"a".repeat(1000), Kind::Text).is_some());
        assert!(code(&"a".repeat(1004), Kind::Text).is_none());
    }
}
