//! What Vstack and `vstack-net share` tell each other, one as a line of JSON after the other, and what is allowed to
//! come from another device. How devices find each other and what they say is in `crates/net`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Those that come from other devices have higher numbers than the ones that Vstack sends.
pub const INCOMING: u64 = 1 << 32;
/// A longer text goes as a file. The same as in the LocalSend app, which shows a text in one piece.
pub const MAX_TEXT: usize = 16 * 1024;
/// In one transfer. More should be one archive.
pub const MAX_FILES: usize = 5000;
/// Of the name of one file or folder, in bytes.
const MAX_NAME: usize = 200;
const MAX_EXTENSION: usize = 20;
/// Folders inside of each other.
const MAX_DEPTH: usize = 32;
const MAX_ALIAS: usize = 40;

/// What Vstack wants. It ends when it hears nothing more.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "do", rename_all = "lowercase")]
pub enum Order {
    /// The first one. What identifies this computer is kept in the file.
    Hello {
        /// How others see this computer. Its own name if this is empty.
        name: String,
        identity: PathBuf,
        /// Made if it isn't there.
        downloads: PathBuf,
        /// Where files go instead, as long as it is there.
        #[serde(default)]
        folder: Option<PathBuf>,
    },
    /// Files go there from now on, or into the downloads again.
    Save { folder: Option<PathBuf> },
    /// Look for devices, or stop that.
    Look { on: bool },
    /// Let others ask whether they may send something, for so many seconds or until this changes.
    Receive { on: bool, seconds: Option<u64> },
    /// To the device with this fingerprint. Either files and folders, or a text.
    Send {
        id: u64,
        to: String,
        #[serde(default)]
        files: Vec<PathBuf>,
        text: Option<String>,
        pin: Option<String>,
    },
    /// End a transfer in either direction.
    Cancel { id: u64 },
    /// Whether something may come.
    Answer {
        id: u64,
        accept: bool,
        /// Only for this one.
        #[serde(default)]
        folder: Option<PathBuf>,
    },
}

/// What becomes of that.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "told", rename_all = "lowercase")]
pub enum Told {
    /// Others can reach this computer, or why not. Without the usual port, some don't find it.
    Ready {
        name: String,
        usual: bool,
    },
    Unready {
        reason: String,
    },
    /// Until when others may ask, in seconds since 1970. Forever without that.
    Receiving {
        on: bool,
        until: Option<u64>,
    },
    /// All that were found.
    Devices {
        devices: Vec<Device>,
    },
    /// Someone wants to send this. `Answer` is needed.
    Asked {
        id: u64,
        from: String,
        /// The first ones.
        names: Vec<String>,
        count: usize,
        bytes: u64,
        /// This is all, if it is a text.
        text: Option<String>,
    },
    /// Someone wanted to send so much, but there is no room for it.
    Refused {
        from: String,
        bytes: u64,
    },
    /// It was accepted, but there is no room in that folder, so it still needs an `Answer`.
    Full {
        id: u64,
    },
    /// So much of it has arrived.
    Moving {
        id: u64,
        done: u64,
        bytes: u64,
    },
    /// Nothing more comes for this one.
    Ended {
        id: u64,
        how: End,
        /// What came, without what is inside of folders that came too.
        #[serde(default)]
        paths: Vec<PathBuf>,
    },
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Device {
    /// Identifies it, also with another name or address.
    pub fingerprint: String,
    pub name: String,
    /// "mobile", "desktop", "web", "headless" or "server".
    pub kind: String,
    /// Its address, to tell two with the same name from each other.
    pub address: String,
    /// Whether nobody else in the network can read what is sent. The other device decides that.
    pub encrypted: bool,
}

/// How a transfer ended.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum End {
    Done,
    /// The one who was asked said no.
    Declined,
    /// Here.
    Cancelled,
    /// The other device receives something else.
    Busy,
    /// It wants a number that it shows, or another one than it got.
    Pin,
    /// It isn't there any more.
    Unreachable,
    /// Something else answers there now, with the same address.
    Stranger,
    /// The other device broke off.
    Stopped,
    TooMany,
    /// This can't be read here.
    Unreadable(String),
    Failed(String),
}

/// How another device calls itself, as far as that can be shown.
pub fn alias(name: &str) -> String {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let name: String = name.chars().filter(|&char| !is_misleading(char)).collect();
    let name = name.trim_end();
    if name.is_empty() { "?".into() } else { name.chars().take(MAX_ALIAS).collect() }
}

/// Where a file that another device sends belongs: folders, and then its name. It never leads somewhere else, is
/// never hidden, and looks like what it is.
pub fn place(name: &str) -> Vec<String> {
    let mut parts: Vec<String> = name.split(['/', '\\']).filter_map(part).collect();
    if parts.len() > MAX_DEPTH {
        parts.drain(..parts.len() - MAX_DEPTH);
    }
    if parts.is_empty() { vec!["file".into()] } else { parts }
}

fn part(name: &str) -> Option<String> {
    let name: String = name.chars().filter(|&char| !is_misleading(char)).collect();
    let mut name = name.trim().trim_start_matches('.').trim().to_string();
    if cfg!(windows) || cfg!(target_os = "macos") {
        name = name.replace(':', "_");
    }
    if cfg!(windows) {
        name = name.replace(['*', '?', '"', '<', '>', '|'], "_");
        name.truncate(name.trim_end_matches(['.', ' ']).len());
        let stem = name.split('.').next().unwrap_or_default().trim_end().to_uppercase();
        let is_numbered =
            |device: &str| stem.strip_prefix(device).is_some_and(|number| number.len() == 1 && number != "0");
        if ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str()) || is_numbered("COM") || is_numbered("LPT") {
            name.insert(0, '_');
        }
    }
    let (stem, extension) = split(&name);
    if name.len() > MAX_NAME {
        name = format!("{}{extension}", start(stem, MAX_NAME - extension.len()).trim_end());
    }
    (!name.is_empty()).then_some(name)
}

/// The name for the second or a later file that would have the same one.
pub fn numbered(name: &str, number: u32) -> String {
    let (stem, extension) = split(name);
    format!("{stem} ({number}){extension}")
}

/// Before the ending, and that with its dot.
fn split(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if dot > 0 && name.len() - dot <= MAX_EXTENSION => name.split_at(dot),
        _ => (name, ""),
    }
}

/// Not more bytes than this, and no half characters.
fn start(text: &str, bytes: usize) -> &str {
    let end = (0..=bytes.min(text.len())).rev().find(|&end| text.is_char_boundary(end));
    &text[..end.unwrap_or(0)]
}

/// Control characters, and those that turn the direction of a text, with which `exe.gpj` looks like `jpg.exe`.
fn is_misleading(char: char) -> bool {
    char.is_control()
        || matches!(char, '\u{200B}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
}

/// The text, if one device sends another only that. A longer one is cut off there, and comes as a file.
pub fn message<'a>(kind: &str, bytes: u64, preview: Option<&'a str>) -> Option<&'a str> {
    preview.filter(|text| kind.starts_with("text/") && !text.is_empty() && text.len() as u64 == bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_stay_inside_the_folder() {
        assert_eq!(place("photo.jpg"), ["photo.jpg"]);
        assert_eq!(place("Trip/day 1/photo.jpg"), ["Trip", "day 1", "photo.jpg"]);
        assert_eq!(place("../../.ssh/authorized_keys"), ["ssh", "authorized_keys"]);
        assert_eq!(place("/etc/passwd"), ["etc", "passwd"]);
        assert_eq!(place(r"..\..\Startup\a.exe"), ["Startup", "a.exe"]);
        assert_eq!(place(".bashrc"), ["bashrc"]);
        for name in ["", "/", "..", "./.", "\0", " . / .. "] {
            assert_eq!(place(name), ["file"], "{name:?}");
        }
        assert_eq!(place(&"a/".repeat(500)).len(), MAX_DEPTH);
    }

    #[test]
    fn names_look_like_what_they_are() {
        assert_eq!(place("photo\u{202E}gpj.exe"), ["photogpj.exe"]);
        assert_eq!(place("a\nb\u{7}.txt"), ["ab.txt"]);
        assert_eq!(place("صورة.jpg"), ["صورة.jpg"]);
        assert_eq!(place("👨\u{200D}👩.png"), ["👨\u{200D}👩.png"]);
    }

    #[test]
    fn long_names_keep_their_ending() {
        let name = &place(&format!("{}.jpeg", "ص".repeat(300)))[0];
        assert!(name.len() <= MAX_NAME && name.ends_with("ص.jpeg"), "{name}");
        assert!(place(&"a".repeat(300))[0].len() == MAX_NAME);
        assert!(place(&format!("a.{}", "b".repeat(300)))[0].len() == MAX_NAME);
    }

    #[test]
    fn a_second_file_gets_a_number() {
        assert_eq!(numbered("photo.jpg", 2), "photo (2).jpg");
        assert_eq!(numbered("Makefile", 3), "Makefile (3)");
    }

    #[test]
    fn devices_can_be_told_apart() {
        assert_eq!(alias("Nice\nOrange \u{202E} "), "Nice Orange");
        assert_eq!(alias("\0"), "?");
        assert_eq!(alias(&"a".repeat(500)).len(), MAX_ALIAS);
    }

    #[test]
    fn only_a_whole_text_is_a_message() {
        assert_eq!(message("text/plain", 5, Some("hello")), Some("hello"));
        assert_eq!(message("text/plain", 4_000_000, Some("hello")), None);
        assert_eq!(message("image/png", 5, Some("hello")), None);
        assert_eq!(message("text/plain", 0, None), None);
    }

    #[test]
    fn both_sides_understand_each_other() {
        let order = Order::Send { id: 1, to: "AB".into(), files: vec!["/a".into()], text: None, pin: None };
        assert_eq!(serde_json::from_str::<Order>(&serde_json::to_string(&order).unwrap()).unwrap(), order);
        for how in [End::Done, End::Unreadable("a".into()), End::Failed("x".into())] {
            let told = Told::Ended { id: INCOMING, how, paths: Vec::new() };
            assert_eq!(serde_json::from_str::<Told>(&serde_json::to_string(&told).unwrap()).unwrap(), told);
        }
    }
}
