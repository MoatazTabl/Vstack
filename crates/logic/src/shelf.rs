//! What is held on the shelf until it is dragged somewhere else. Of a file only its place is kept, so taking
//! it off the shelf never deletes it.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{files, links};

/// The oldest go first. Pinned ones stay.
const LIMIT: usize = 200;
/// How many shelves there can be.
const SHELVES: usize = 9;
/// Of one text.
pub const MAX_TEXT: usize = 1_000_000;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    File,
    Link,
    Text,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Held {
    pub id: u64,
    pub kind: Kind,
    /// The path, the address, or the text itself.
    pub value: String,
    /// Stays when the shelf is cleared, and is shown first.
    #[serde(default)]
    pub pinned: bool,
    /// The shelf that it is on.
    #[serde(default)]
    pub tab: u64,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Shelf {
    items: Vec<Held>,
    next: u64,
    /// The shelves besides the first one, which is number 0.
    more: Vec<u64>,
    /// The shelf that is shown.
    current: u64,
    /// What was removed last, with its places.
    #[serde(skip)]
    removed: Vec<(usize, Held)>,
    /// The shelf that was closed last, with its place in `more`.
    #[serde(skip)]
    closed: Option<(usize, u64)>,
}

impl Shelf {
    /// From what `write` gave. Something that can't be read is an empty shelf.
    pub fn read(text: &str) -> Self {
        serde_json::from_str(text).unwrap_or_default()
    }

    /// Empty for one empty shelf, which needs no file.
    pub fn write(&self) -> String {
        if self.items.is_empty() && self.more.is_empty() {
            return String::new();
        }
        serde_json::to_string(self).unwrap_or_default()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn can_undo(&self) -> bool {
        !self.removed.is_empty() || self.closed.is_some()
    }

    /// The number of each shelf, and how much is on it.
    pub fn tabs(&self) -> Vec<(u64, usize)> {
        let count = |tab| self.items.iter().filter(|held| held.tab == tab).count();
        [0].iter().chain(&self.more).map(|&tab| (tab, count(tab))).collect()
    }

    /// The shelf that is shown.
    pub fn current(&self) -> u64 {
        self.current
    }

    pub fn add_tab(&mut self) {
        if self.more.len() + 1 < SHELVES {
            self.next += 1;
            self.more.push(self.next);
            self.current = self.next;
        }
    }

    pub fn show_tab(&mut self, tab: u64) {
        if tab == 0 || self.more.contains(&tab) {
            self.current = tab;
        }
    }

    /// Close the shown shelf with all that is on it. The first one stays.
    pub fn close_tab(&mut self) {
        let Some(place) = self.more.iter().position(|&tab| tab == self.current) else { return };
        self.take(|held, tab| held.tab == tab);
        self.closed = Some((place, self.more.remove(place)));
        self.current = place.checked_sub(1).map_or(0, |before| self.more[before]);
    }

    /// Remove what matches, so it can come back with `undo`.
    fn take(&mut self, is_taken: impl Fn(&Held, u64) -> bool) {
        let tab = self.current;
        let places = self.items.iter().enumerate();
        let taken: Vec<_> = places
            .filter(|(_, held)| is_taken(held, tab))
            .map(|(place, held)| (place, held.clone()))
            .collect();
        self.items.retain(|held| !is_taken(held, tab));
        self.removed = taken;
        self.closed = None;
    }

    pub fn get(&self, id: u64) -> Option<&Held> {
        self.items.iter().find(|held| held.id == id)
    }

    /// A file or folder, by its path.
    pub fn add_file(&mut self, path: &str) {
        self.add(Kind::File, path);
    }

    /// A text, or the address that it only is.
    pub fn add_text(&mut self, text: &str) {
        if text.trim().is_empty() || text.len() > MAX_TEXT {
            return;
        }
        match links::address(text) {
            Some(address) => self.add(Kind::Link, &address),
            None => self.add(Kind::Text, text),
        }
    }

    fn add(&mut self, kind: Kind, value: &str) {
        let is_same = |held: &Held| held.tab == self.current && held.kind == kind && held.value == value;
        if value.is_empty() || self.items.iter().any(is_same) {
            return;
        }
        self.next += 1;
        self.items.push(Held { id: self.next, kind, value: value.into(), pinned: false, tab: self.current });
        if self.items.len() > LIMIT
            && let Some(oldest) = self.items.iter().position(|held| !held.pinned)
        {
            self.items.remove(oldest);
        }
    }

    pub fn remove(&mut self, id: u64) {
        if self.get(id).is_some() {
            self.take(|held, _| held.id == id);
        }
    }

    /// Everything on the shown shelf that isn't pinned.
    pub fn clear(&mut self) {
        if self.items.iter().any(|held| held.tab == self.current && !held.pinned) {
            self.take(|held, tab| held.tab == tab && !held.pinned);
        }
    }

    pub fn undo(&mut self) {
        if let Some((place, tab)) = self.closed.take() {
            self.more.insert(place.min(self.more.len()), tab);
            self.current = tab;
        }
        for (place, held) in std::mem::take(&mut self.removed) {
            self.items.insert(place.min(self.items.len()), held);
        }
    }

    pub fn pin(&mut self, id: u64) {
        if let Some(held) = self.items.iter_mut().find(|held| held.id == id) {
            held.pinned = !held.pinned;
        }
    }

    /// Forget those of these whose file isn't there any more, after it was moved somewhere else.
    pub fn moved(&mut self, ids: &[u64]) {
        self.items.retain(|held| {
            !(held.kind == Kind::File && ids.contains(&held.id) && !Path::new(&held.value).exists())
        });
    }

    /// The paths of the files on it, also of those that can still come back.
    pub fn paths(&self) -> impl Iterator<Item = &str> {
        let removed = self.removed.iter().map(|(_, held)| held);
        self.items.iter().chain(removed).filter(|held| held.kind == Kind::File).map(|held| &held.value[..])
    }

    /// What the window shows: the pinned ones, then the others, each the newest first.
    pub fn shown(&self) -> Vec<Value> {
        let here = |pinned| {
            self.items.iter().rev().filter(move |held| held.tab == self.current && held.pinned == pinned)
        };
        here(true).chain(here(false)).map(shown).collect()
    }
}

fn shown(held: &Held) -> Value {
    let value = &held.value;
    let (name, detail, uri, missing, picture) = match held.kind {
        Kind::File => {
            let short = files::shorten(value);
            let (name, folder) = files::split(&short);
            let missing = !Path::new(value).exists();
            (name.to_string(), folder.to_string(), uri(value), missing, !missing && files::is_picture(name))
        }
        Kind::Link => (value.clone(), String::new(), value.clone(), false, false),
        Kind::Text => {
            let line = value.trim().lines().next().unwrap_or_default();
            (line.chars().take(200).collect(), String::new(), String::new(), false, false)
        }
    };
    let text = if held.kind == Kind::File { "" } else { value };
    json!({"id": held.id, "kind": held.kind, "name": name, "detail": detail, "uri": uri, "text": text,
        "missing": missing, "picture": picture, "pinned": held.pinned, "path": if held.kind == Kind::File { value } else { "" }})
}

/// The address of a file, as other apps take it. The path has `/` on every system.
pub fn uri(path: &str) -> String {
    let mut uri = String::from("file://");
    if !path.starts_with('/') {
        uri.push('/'); // before the letter of a drive
    }
    for &byte in path.as_bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~/:".contains(&byte) {
            uri.push(byte.into());
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(shelf: &Shelf) -> Vec<String> {
        shelf.shown().iter().map(|row| row["name"].as_str().unwrap().into()).collect()
    }

    #[test]
    fn holds_each_thing_once() {
        let mut shelf = Shelf::default();
        shelf.add_file("/no/such/a b.txt");
        shelf.add_file("/no/such/a b.txt");
        shelf.add_text("https://example.com/page");
        shelf.add_text("two\nlines");
        shelf.add_text("  ");
        assert_eq!(names(&shelf), ["two", "https://example.com/page", "a b.txt"]);
        let rows = shelf.shown();
        assert_eq!((&rows[0]["kind"], &rows[1]["kind"]), (&json!("text"), &json!("link")));
        assert_eq!(
            (&rows[2]["uri"], &rows[2]["missing"]),
            (&json!("file:///no/such/a%20b.txt"), &json!(true))
        );
        assert_eq!(uri("C:/a#b"), "file:///C:/a%23b");
    }

    #[test]
    fn what_was_removed_comes_back_to_its_place() {
        let mut shelf = Shelf::default();
        ["a", "b", "c"].iter().for_each(|text| shelf.add_text(text));
        shelf.remove(2);
        assert_eq!(names(&shelf), ["c", "a"]);
        shelf.undo();
        assert_eq!(names(&shelf), ["c", "b", "a"]);
        shelf.clear();
        assert!(shelf.is_empty() && shelf.can_undo() && shelf.write().is_empty());
        shelf.undo();
        assert_eq!(names(&Shelf::read(&shelf.write())), ["c", "b", "a"]);
        assert!(Shelf::read("not json").is_empty());
    }

    #[test]
    fn several_shelves_keep_their_own_things_and_pinned_ones_stay() {
        let mut shelf = Shelf::default();
        shelf.add_text("a");
        shelf.add_text("b");
        shelf.pin(1);
        assert_eq!(names(&shelf), ["a", "b"], "the pinned one is first");
        shelf.clear();
        assert_eq!(names(&shelf), ["a"]);
        shelf.add_tab();
        assert!(names(&shelf).is_empty() && !shelf.write().is_empty());
        shelf.add_text("a");
        assert_eq!(shelf.tabs(), [(0, 1), (shelf.current(), 1)]);
        let second = shelf.current();
        shelf.close_tab();
        assert_eq!((shelf.current(), shelf.tabs().len()), (0, 1));
        shelf.close_tab();
        assert_eq!(shelf.tabs().len(), 1, "the first one stays");
        shelf.undo();
        assert_eq!((shelf.current(), names(&shelf)), (second, vec!["a".to_string()]));
        shelf.add_file("/no/such/file");
        let ids: Vec<u64> = shelf.shown().iter().map(|row| row["id"].as_u64().unwrap()).collect();
        shelf.moved(&ids);
        assert_eq!(names(&shelf), ["a"], "only the file that is gone leaves");
    }
}
