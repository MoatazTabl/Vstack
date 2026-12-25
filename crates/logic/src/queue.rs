//! Changes on their way to the daemon, in order. While it is down they wait here, and removals also
//! on disk, or removed copies would come back after a logout. Same rules and the same file as in
//! `extension/queue.js` and `extension/daemon.js`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use std::{fs, io};

use serde::{Deserialize, Serialize};
use vstack_ipc::{Item, UNDO};

use crate::large::Files;
use crate::state;

const MAX_WAITING: usize = 1000;
/// Of large contents, which are in memory until the daemon has them.
const MAX_WAITING_BYTES: u64 = 200_000_000;
/// When to try a refused change again.
pub const RETRY_REFUSED: Duration = Duration::from_secs(60);

/// What the daemon has to do to the full history.
#[derive(Clone)]
pub enum Change {
    /// The files are what is too large for the item itself.
    Add(Item, Files),
    Touch(String),
    /// The same because it was pasted, at this time in seconds since 1970.
    Paste {
        id: String,
        at: i64,
    },
    /// Tell the name of the app that an item was copied from. The source is its id, or empty if that
    /// doesn't matter anymore.
    App {
        id: String,
        app: String,
        source: String,
    },
    Lasting(Lasting),
}

/// Changes that must survive a logout. They hold no clipboard contents.
#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Lasting {
    Remove {
        id: String,
    },
    /// Undo a removal.
    Restore {
        id: String,
    },
    Pin {
        id: String,
        pinned: bool,
    },
    /// The user says whether it is a password or key.
    Secret {
        id: String,
        secret: bool,
    },
    Clear {
        /// Tells it apart from others. 0 in files of older versions.
        #[serde(default)]
        number: i64,
    },
    /// Undo the clear with this number.
    Unclear {
        #[serde(default)]
        number: i64,
    },
}

impl Change {
    pub fn remove(id: String) -> Self {
        Self::Lasting(Lasting::Remove { id })
    }

    pub fn pin(id: String, pinned: bool) -> Self {
        Self::Lasting(Lasting::Pin { id, pinned })
    }

    pub fn secret(id: String, secret: bool) -> Self {
        Self::Lasting(Lasting::Secret { id, secret })
    }

    pub fn clear(number: i64) -> Self {
        Self::Lasting(Lasting::Clear { number })
    }

    pub fn unclear(number: i64) -> Self {
        Self::Lasting(Lasting::Unclear { number })
    }

    pub fn restore(id: String) -> Self {
        Self::Lasting(Lasting::Restore { id })
    }

    fn id(&self) -> Option<&str> {
        match self {
            Self::Add(item, _) => Some(&item.id),
            Self::Touch(id)
            | Self::Paste { id, .. }
            | Self::App { id, .. }
            | Self::Lasting(
                Lasting::Remove { id }
                | Lasting::Restore { id }
                | Lasting::Pin { id, .. }
                | Lasting::Secret { id, .. },
            ) => Some(id),
            Self::Lasting(Lasting::Clear { .. } | Lasting::Unclear { .. }) => None,
        }
    }

    fn is_clear(&self) -> bool {
        matches!(self, Self::Lasting(Lasting::Clear { .. }))
    }

    /// Whether the list has to be loaded again after it: older pinned items move up, or the popup may never
    /// have had what comes back.
    pub fn reloads(&self) -> bool {
        matches!(self, Self::Lasting(Lasting::Clear { .. } | Lasting::Unclear { .. }))
    }

    fn is_pin(&self) -> bool {
        matches!(self, Self::Lasting(Lasting::Pin { .. }))
    }

    fn new_pin(&self) -> Option<(String, bool)> {
        match self {
            Self::Lasting(Lasting::Pin { id, pinned }) => Some((id.clone(), *pinned)),
            _ => None,
        }
    }

    fn is_restore(&self) -> bool {
        matches!(self, Self::Lasting(Lasting::Restore { .. }))
    }

    /// Whether this undoes that change.
    fn undoes(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Lasting(Lasting::Restore { id }), Self::Lasting(Lasting::Remove { id: removed })) => {
                id == removed
            }
            (
                Self::Lasting(Lasting::Unclear { number }),
                Self::Lasting(Lasting::Clear { number: cleared }),
            ) => number == cleared,
            _ => false,
        }
    }

    /// Whether `later` would do something else if it overtook this one.
    fn blocks(&self, later: &Self) -> bool {
        // No id: a clear, or the end of one.
        self.id().is_none()
            || self.id() == later.id()
            || (later.is_clear() && (self.is_pin() || self.is_restore()))
    }
}

struct Waiting {
    change: Change,
    refused: Option<Instant>,
}

/// A removal that can still be undone.
struct Removal {
    change: Change,
    time: Instant,
    /// The changes that it made pointless. The daemon never heard of them.
    dropped: Vec<Waiting>,
}

pub struct Queue {
    waiting: Vec<Waiting>,
    removals: Vec<Removal>,
    file: Option<PathBuf>,
    /// What the file holds.
    saved: String,
}

impl Queue {
    /// Starts with what the last session left in the file.
    pub fn open(file: Option<PathBuf>) -> Self {
        let mut queue = Self { waiting: Vec::new(), removals: Vec::new(), file, saved: String::new() };
        match queue.file.as_ref().map(fs::read_to_string) {
            Some(Ok(saved)) => {
                match serde_json::from_str::<Vec<Lasting>>(&saved) {
                    Ok(changes) => changes.into_iter().for_each(|change| queue.push(Change::Lasting(change))),
                    Err(error) => eprintln!("vstack: the waiting changes can't be read: {error}"),
                }
                queue.saved = saved;
            }
            Some(Err(error)) if error.kind() != io::ErrorKind::NotFound => {
                eprintln!("vstack: the waiting changes can't be read: {error}");
            }
            _ => {}
        }
        queue
    }

    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    pub fn push(&mut self, change: Change) {
        self.removals.retain(|removal| removal.time.elapsed() <= UNDO);
        let undone = self.removals.iter().rposition(|removal| change.undoes(&removal.change));
        let again = undone.map(|index| self.removals.remove(index).dropped);
        let pins: HashMap<String, bool> =
            self.waiting.iter().filter_map(|old| old.change.new_pin()).collect();
        let pointless = |old: &mut Waiting| match (&change, &old.change) {
            (Change::Lasting(Lasting::Remove { id }), old) => old.id() == Some(id),
            // It may have been pinned after it was copied.
            (Change::Lasting(Lasting::Clear { .. }), Change::Add(item, _)) => {
                !pins.get(&item.id).copied().unwrap_or(item.pinned)
            }
            _ => false,
        };
        let dropped = self.waiting.extract_if(.., pointless).collect();
        if matches!(change, Change::Lasting(Lasting::Remove { .. } | Lasting::Clear { .. })) {
            self.removals.push(Removal { change: change.clone(), time: Instant::now(), dropped });
        }
        self.waiting.push(Waiting { change, refused: None });
        self.waiting.extend(again.into_iter().flatten());
        let mut bytes = 0;
        for index in (0..self.waiting.len()).rev() {
            if let Change::Add(item, _) = &self.waiting[index].change
                && !item.large.is_empty()
            {
                bytes += item.large.iter().map(|(_, size)| size).sum::<u64>();
                if bytes > MAX_WAITING_BYTES {
                    self.waiting.remove(index);
                }
            }
        }
        while self.waiting.len() > MAX_WAITING {
            let oldest = self.waiting.iter().position(|old| !matches!(old.change, Change::Lasting(_)));
            self.waiting.remove(oldest.unwrap_or(0));
        }
    }

    /// The oldest change that can be sent now, and its place. A refused one is set aside for a while,
    /// with the later ones that depend on it.
    pub fn next(&self, now: Instant) -> Option<(usize, &Change)> {
        let ready = |index: usize, waiting: &Waiting| {
            waiting.refused.is_none_or(|at| now.duration_since(at) >= RETRY_REFUSED)
                && !self.waiting[..index].iter().any(|earlier| earlier.change.blocks(&waiting.change))
        };
        let mut waiting = self.waiting.iter().enumerate();
        waiting
            .find(|(index, waiting)| ready(*index, waiting))
            .map(|(index, waiting)| (index, &waiting.change))
    }

    pub fn done(&mut self, index: usize) {
        self.waiting.remove(index);
    }

    pub fn refused(&mut self, index: usize, now: Instant) {
        self.waiting[index].refused = Some(now);
    }

    /// Whether a pin or unpin of this item still waits.
    pub fn pins(&self, id: &str) -> bool {
        self.waiting.iter().any(|old| old.change.is_pin() && old.change.id() == Some(id))
    }

    /// What the daemon's items, newest first, will be once it has the waiting changes too.
    pub fn apply(&self, mut items: Vec<Item>) -> Vec<Item> {
        for (index, Waiting { change, .. }) in self.waiting.iter().enumerate() {
            if self.waiting[index..].iter().any(|later| later.change.undoes(change)) {
                continue;
            }
            let known = items.iter().position(|item| Some(item.id.as_str()) == change.id());
            match change {
                Change::Lasting(Lasting::Clear { .. }) => items.retain(|item| item.pinned),
                Change::Lasting(Lasting::Pin { pinned, .. }) => {
                    if let Some(index) = known {
                        items[index].pinned = *pinned;
                    }
                }
                Change::Lasting(Lasting::Remove { .. }) => {
                    known.map(|index| items.remove(index));
                }
                Change::Add(item, _) => {
                    known.map(|index| items.remove(index));
                    items.insert(0, item.clone());
                }
                Change::App { .. }
                | Change::Lasting(
                    Lasting::Restore { .. } | Lasting::Unclear { .. } | Lasting::Secret { .. },
                ) => {}
                Change::Touch(_) | Change::Paste { .. } => {
                    if let Some(index) = known {
                        items[..=index].rotate_right(1);
                    }
                }
            }
        }
        items
    }

    /// Write the changes that must survive a logout to the file, or delete it if there are none.
    pub fn save(&mut self) {
        let lasting = self.waiting.iter().filter_map(|waiting| match &waiting.change {
            Change::Lasting(change) => Some(change),
            _ => None,
        });
        let lasting: Vec<_> = lasting.collect();
        let text = if lasting.is_empty() {
            String::new()
        } else {
            serde_json::to_string(&lasting).unwrap_or_default()
        };
        if text == self.saved {
            return;
        }
        let Some(file) = &self.file else { return };
        match state::write(file, &text) {
            Ok(()) => self.saved = text,
            Err(error) => eprintln!("vstack: the waiting changes can't be saved: {error}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, pinned: bool) -> Item {
        Item { id: id.into(), text: id.into(), pinned, formats: Vec::new(), large: Vec::new() }
    }

    fn add(id: &str) -> Change {
        Change::Add(item(id, false), Files::new())
    }

    fn touch(id: &str) -> Change {
        Change::Touch(id.into())
    }

    fn name(change: &Change) -> String {
        let kind = match change {
            Change::Add(..) => "add",
            Change::Touch(_) => "touch",
            Change::Paste { .. } => "paste",
            Change::App { .. } => "app",
            Change::Lasting(Lasting::Remove { .. }) => "remove",
            Change::Lasting(Lasting::Pin { .. }) => "pin",
            Change::Lasting(Lasting::Secret { .. }) => "secret",
            Change::Lasting(Lasting::Clear { .. }) => "clear",
            Change::Lasting(Lasting::Restore { .. }) => "restore",
            Change::Lasting(Lasting::Unclear { .. }) => "unclear",
        };
        format!("{kind} {}", change.id().unwrap_or_default()).trim().into()
    }

    fn queue(changes: impl IntoIterator<Item = Change>) -> Queue {
        let mut queue = Queue::open(None);
        changes.into_iter().for_each(|change| queue.push(change));
        queue
    }

    fn waiting(queue: &Queue) -> String {
        queue.waiting.iter().map(|old| name(&old.change)).collect::<Vec<_>>().join()
    }

    trait Join {
        fn join(self) -> String;
    }
    impl Join for Vec<String> {
        fn join(self) -> String {
            <[String]>::join(&self, ",") // not the one above, which would call itself
        }
    }

    /// Send everything that can be sent. Returns what was accepted.
    fn flush(queue: &mut Queue, now: Instant, bad: &str) -> String {
        let mut sent = Vec::new();
        while let Some((index, change)) = queue.next(now) {
            let change = name(change);
            if change == bad {
                queue.refused(index, now);
            } else {
                sent.push(change);
                queue.done(index);
            }
        }
        sent.join()
    }

    #[test]
    fn removed_and_cleared_copies_are_never_sent() {
        let mut queue = queue([
            add("a"),
            Change::Add(item("b", true), Files::new()),
            touch("a"),
            Change::remove("a".into()),
        ]);
        assert_eq!(waiting(&queue), "add b,remove a");
        [add("c"), Change::clear(1), add("d")].into_iter().for_each(|change| queue.push(change));
        assert_eq!(flush(&mut queue, Instant::now(), ""), "add b,remove a,clear,add d");
        assert!(queue.is_empty());
    }

    #[test]
    fn an_undone_removal_is_as_if_nothing_happened() {
        let undo = |id: &str| Change::restore(id.into());
        let mut unsaved = queue([add("u"), touch("u"), Change::remove("u".into()), undo("u")]);
        assert_eq!(
            waiting(&unsaved),
            "remove u,restore u,add u,touch u",
            "an unsaved copy is saved after all"
        );
        unsaved.push(Change::clear(1));
        assert_eq!(waiting(&unsaved), "remove u,restore u,touch u,clear");
        unsaved.push(Change::unclear(1));
        assert_eq!(waiting(&unsaved), "remove u,restore u,touch u,clear,unclear,add u");
        unsaved.push(Change::unclear(1));
        assert!(waiting(&unsaved).ends_with("add u,unclear"), "only once");

        let mut refused = queue([undo("e"), Change::clear(1)]);
        assert_eq!(flush(&mut refused, Instant::now(), "restore e"), "", "the item would survive the clear");
    }

    #[test]
    fn the_limit_drops_old_copies_and_never_removals() {
        let copies = (0..2000).map(|n| add(&n.to_string()));
        let queue = queue([Change::remove("x".into())].into_iter().chain(copies));
        assert_eq!(queue.waiting.len(), MAX_WAITING);
        assert_eq!(name(&queue.waiting[0].change), "remove x");
    }

    #[test]
    fn a_refused_change_only_holds_up_what_depends_on_it() {
        let now = Instant::now();
        let mut queue = queue([add("a"), touch("a"), add("b"), Change::remove("x".into())]);
        assert_eq!(flush(&mut queue, now, "add a"), "add b,remove x");
        assert_eq!(flush(&mut queue, now, ""), "", "not again at once");
        assert_eq!(flush(&mut queue, now + RETRY_REFUSED, ""), "add a,touch a");

        [Change::clear(1), add("d")].into_iter().for_each(|change| queue.push(change));
        assert_eq!(flush(&mut queue, now, "clear"), "", "the clear would delete a newer copy");
        assert_eq!(flush(&mut queue, now + RETRY_REFUSED, ""), "clear,add d");

        [Change::pin("e".into(), true), Change::clear(1)].into_iter().for_each(|change| queue.push(change));
        assert_eq!(flush(&mut queue, now, "pin e"), "", "the clear would delete a pinned copy");
    }

    #[test]
    fn waiting_changes_show_in_the_list() {
        let shown = |changes: Vec<Change>| {
            let items = queue(changes).apply(vec![item("p", false), item("q", false), item("r", true)]);
            let mark = |item: Item| item.id + if item.pinned { "*" } else { "" };
            items.into_iter().map(mark).collect::<Vec<_>>().join()
        };
        assert_eq!(shown(vec![]), "p,q,r*");
        assert_eq!(shown(vec![add("n"), Change::remove("p".into())]), "n,q,r*");
        assert_eq!(shown(vec![Change::pin("q".into(), true), Change::clear(1), add("n")]), "n,q*,r*");
        assert_eq!(shown(vec![touch("r"), touch("gone")]), "r*,p,q");
        assert_eq!(shown(vec![Change::remove("q".into()), Change::restore("q".into())]), "p,q,r*");
        assert_eq!(shown(vec![Change::clear(1), add("n"), Change::unclear(1)]), "n,p,q,r*");
    }

    #[test]
    fn removals_survive_a_logout_without_contents() {
        let folder = std::env::temp_dir().join(format!("vstack-queue-{}", std::process::id()));
        let file = folder.join("pending.json");
        let mut queue = Queue::open(Some(file.clone()));
        queue.save();
        assert!(!file.exists());
        [add("secret"), Change::remove("a".into()), Change::pin("b".into(), true), Change::clear(7)]
            .into_iter()
            .for_each(|change| queue.push(change));
        queue.save();
        // What the GNOME version writes and reads, except for the number, which it skips.
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            r#"[{"type":"remove","id":"a"},{"type":"pin","id":"b","pinned":true},{"type":"clear","number":7}]"#
        );
        let mut queue = Queue::open(Some(file.clone()));
        assert_eq!(flush(&mut queue, Instant::now(), ""), "remove a,pin b,clear");
        queue.save();
        assert!(!file.exists());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_clear_keeps_what_was_pinned_after_it_was_copied() {
        let pin = |pinned| Change::pin("a".into(), pinned);
        assert_eq!(waiting(&queue([add("a"), add("b"), pin(true), Change::clear(1)])), "add a,pin a,clear");
        assert_eq!(waiting(&queue([add("a"), pin(true), pin(false), Change::clear(1)])), "pin a,pin a,clear");
    }

    #[test]
    fn clears_of_an_older_version_can_be_read() {
        let saved = r#"[{"type":"clear"},{"type":"unclear"},{"type":"pin","id":"a","pinned":true}]"#;
        assert_eq!(serde_json::from_str::<Vec<Lasting>>(saved).unwrap().len(), 3);
    }
}
