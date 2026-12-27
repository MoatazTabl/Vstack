//! The texts for the user in their language. They are written in English in the code, and `ui/ar.json` has them in
//! Arabic. The interface reads the same files, see `Words` in ui.cpp, and tests/words.test.mjs checks them.
//! `%1` to `%9` are values, and `%n` is a number that decides about the form of the words around it.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(untagged)]
enum Word {
    Same(String),
    /// By number. See `form`.
    Forms(Vec<String>),
}

type Words = HashMap<String, Word>;

static IS_ARABIC: AtomicBool = AtomicBool::new(false);
static ARABIC: LazyLock<Words> = LazyLock::new(|| {
    let mut words = read(include_str!("../../../ui/ar.json"));
    for word in words.values_mut() {
        match word {
            Word::Same(word) => *word = from_right(word),
            Word::Forms(forms) => forms.iter_mut().for_each(|form| *form = from_right(form)),
        }
    }
    words
});
/// Only what has a number.
static ENGLISH: LazyLock<Words> = LazyLock::new(|| read(include_str!("../../../ui/en.json")));

fn read(json: &str) -> Words {
    serde_json::from_str(json).expect("a test reads the same file")
}

/// Keep the order of values and names in Latin letters. The same as in `Words` in ui.cpp.
fn from_right(text: &str) -> String {
    let mut whole = String::new();
    if text.starts_with(|first: char| first.is_ascii_alphabetic()) {
        whole.push('\u{200f}');
    }
    let mut rest = text;
    while let Some(place) = rest.find('%') {
        let (before, value) = rest.split_at(place);
        whole.push_str(before);
        if value[1..].starts_with(|value: char| value.is_ascii_digit()) {
            whole.push_str(&format!("\u{2068}{}\u{2069}", &value[..2]));
            rest = &value[2..];
        } else {
            whole.push('%');
            rest = &value[1..];
        }
    }
    whole + rest
}

/// Use Arabic from now on, or English.
pub fn use_arabic(arabic: bool) {
    IS_ARABIC.store(arabic, Ordering::Relaxed);
}

pub fn is_arabic() -> bool {
    IS_ARABIC.load(Ordering::Relaxed)
}

/// Which form a number needs: for one, two, a few, many and all others in Arabic, for one and all others in English.
fn form(number: u64, arabic: bool) -> usize {
    match (number, number % 100) {
        (1, _) => 0,
        _ if !arabic => 1,
        (2, _) => 1,
        (_, 3..=10) => 2,
        (_, 11..=99) => 3,
        _ => 4,
    }
}

fn find(text: &'static str, number: u64) -> &'static str {
    let arabic = is_arabic();
    let words: &'static Words = if arabic { &ARABIC } else { &ENGLISH };
    match words.get(text) {
        Some(Word::Same(word)) => word,
        Some(Word::Forms(forms)) => forms.get(form(number, arabic)).map_or(text, String::as_str),
        None => text,
    }
}

/// A text without values.
pub fn tr(text: &'static str) -> &'static str {
    if is_arabic() { find(text, 0) } else { text }
}

/// Put these values where `%1` and so on are.
pub fn fill(text: &'static str, values: &[&dyn Display]) -> String {
    put(tr(text), |place| {
        values.get(place.to_digit(10)?.checked_sub(1)? as usize).map(|value| value.to_string())
    })
}

/// Put this number where `%n` is.
pub fn count(text: &'static str, number: u64) -> String {
    let written = match number {
        0..1000 => number.to_string(),
        1000..1_000_000 => format!("{},{:03}", number / 1000, number % 1000),
        _ => format!("{},{:03},{:03}", number / 1_000_000, number / 1000 % 1000, number % 1000),
    };
    put(find(text, number), |place| (place == 'n').then(|| written.clone()))
}

fn put(text: &str, value: impl Fn(char) -> Option<String>) -> String {
    let mut whole = String::new();
    let mut parts = text.split('%');
    whole.push_str(parts.next().unwrap_or_default());
    for part in parts {
        match part.chars().next().and_then(&value) {
            Some(value) => {
                whole.push_str(&value);
                whole.push_str(&part[1..]);
            }
            None => {
                whole.push('%');
                whole.push_str(part);
            }
        }
    }
    whole
}

/// Several facts in one line. In Arabic it reads from the right, also if a name in Latin letters comes first.
pub fn list(parts: &[&str]) -> String {
    let mut parts =
        parts.iter().filter(|part| !part.is_empty()).map(|part| part.to_string()).collect::<Vec<_>>();
    if !is_arabic() || parts.len() < 2 {
        return parts.join(", ");
    }
    parts.iter_mut().for_each(|part| *part = format!("\u{2068}{part}\u{2069}"));
    format!("\u{200f}{}", parts.join("، "))
}

/// `tr!("Saved as %1", path)`
#[macro_export]
macro_rules! tr {
    ($text:literal) => { $crate::words::tr($text) };
    ($text:literal, $($value:expr),+) => { $crate::words::fill($text, &[$(&$value),+]) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_put_in() {
        assert_eq!(fill("%2 and %1, 100% of %3", &[&"a", &"%1"]), "%1 and a, 100% of %3");
        assert_eq!((count("%n files", 1), count("%n files", 1234)), ("1 file".into(), "1,234 files".into()));
        assert_eq!(count("%n files", 0), "0 files");
        assert_eq!(list(&["", "a", "b"]), "a, b");
        assert_eq!(
            [1, 2, 3, 10, 11, 99, 100, 102, 103, 0].map(|n| form(n, true)),
            [0, 1, 2, 2, 3, 3, 4, 4, 2, 4]
        );
    }
}
