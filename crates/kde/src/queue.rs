//! Changes on their way to the daemon, in order. While it is down they wait here, and removals also
//! on disk, or removed copies would come back after a logout. Same rules and the same file as in
//! `extension/queue.js` and `extension/daemon.js`.

use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use vstack_ipc::Item;

const MAX_WAITING: usize = 1000;
/// When to try a refused change again.
pub const RETRY_REFUSED: Duration = Duration::from_secs(60);

/// What the daemon has to do to the full history.
#[derive(Clone)]
pub enum Change {
    Add(Item),
    Touch(String),
    Lasting(Lasting),
}

/// Changes that must survive a logout. They hold no clipboard contents.
#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Lasting {
    Remove { id: String },
    Pin { id: String, pinned: bool },
    Clear,
}

impl Change {
    pub fn remove(id: String) -> Self {
        Self::Lasting(Lasting::Remove { id })
    }

    pub fn pin(id: String, pinned: bool) -> Self {
        Self::Lasting(Lasting::Pin { id, pinned })
    }

    pub const CLEAR: Self = Self::Lasting(Lasting::Clear);

    fn id(&self) -> Option<&str> {
        match self {
            Self::Add(item) => Some(&item.id),
            Self::Touch(id) | Self::Lasting(Lasting::Remove { id } | Lasting::Pin { id, .. }) => Some(id),
            Self::Lasting(Lasting::Clear) => None,
        }
    }

    pub fn is_clear(&self) -> bool {
        matches!(self, Self::Lasting(Lasting::Clear))
    }

    fn is_pin(&self) -> bool {
        matches!(self, Self::Lasting(Lasting::Pin { .. }))
    }

    /// Whether `later` would do something else if it overtook this one.
    fn blocks(&self, later: &Self) -> bool {
        self.is_clear() || self.id() == later.id() || (later.is_clear() && self.is_pin())
    }
}

struct Waiting {
    change: Change,
    refused: Option<Instant>,
}

pub struct Queue {
    waiting: Vec<Waiting>,
    file: Option<PathBuf>,
    /// What the file holds.
    saved: String,
}

impl Queue {
    /// Starts with what the last session left in the file.
    pub fn open(file: Option<PathBuf>) -> Self {
        let mut queue = Self { waiting: Vec::new(), file, saved: String::new() };
        match queue.file.as_ref().map(fs::read_to_string) {
            Some(Ok(saved)) => {
                match serde_json::from_str::<Vec<Lasting>>(&saved) {
                    Ok(changes) => changes.into_iter().for_each(|change| queue.push(Change::Lasting(change))),
                    Err(error) => eprintln!("vstack-kde: the waiting changes can't be read: {error}"),
                }
                queue.saved = saved;
            }
            Some(Err(error)) if error.kind() != io::ErrorKind::NotFound => {
                eprintln!("vstack-kde: the waiting changes can't be read: {error}");
            }
            _ => {}
        }
        queue
    }

    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    pub fn push(&mut self, change: Change) {
        match &change {
            Change::Lasting(Lasting::Remove { id }) => {
                self.waiting.retain(|old| old.change.id() != Some(id));
            }
            Change::Lasting(Lasting::Clear) => {
                self.waiting.retain(|old| !matches!(&old.change, Change::Add(item) if !item.pinned));
            }
            _ => {}
        }
        self.waiting.push(Waiting { change, refused: None });
        if self.waiting.len() > MAX_WAITING {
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
        for Waiting { change, .. } in &self.waiting {
            let known = items.iter().position(|item| Some(item.id.as_str()) == change.id());
            match change {
                Change::Lasting(Lasting::Clear) => items.retain(|item| item.pinned),
                Change::Lasting(Lasting::Pin { pinned, .. }) => {
                    if let Some(index) = known {
                        items[index].pinned = *pinned;
                    }
                }
                Change::Lasting(Lasting::Remove { .. }) => {
                    known.map(|index| items.remove(index));
                }
                Change::Add(item) => {
                    known.map(|index| items.remove(index));
                    items.insert(0, item.clone());
                }
                Change::Touch(_) => {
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
        let result = if text.is_empty() { fs::remove_file(file) } else { write(file, &text) };
        match result {
            Ok(()) => self.saved = text,
            Err(error) if text.is_empty() && error.kind() == io::ErrorKind::NotFound => self.saved = text,
            Err(error) => eprintln!("vstack-kde: the waiting changes can't be saved: {error}"),
        }
    }
}

/// Replace the file in one step, so it is never half written.
fn write(file: &PathBuf, text: &str) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        DirBuilder::new().recursive(true).mode(0o700).create(folder)?;
    }
    let new = file.with_extension("json.new");
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true).mode(0o600);
    options.open(&new)?.write_all(text.as_bytes())?;
    fs::rename(new, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, pinned: bool) -> Item {
        Item { id: id.into(), text: id.into(), pinned, formats: Vec::new() }
    }

    fn add(id: &str) -> Change {
        Change::Add(item(id, false))
    }

    fn touch(id: &str) -> Change {
        Change::Touch(id.into())
    }

    fn name(change: &Change) -> String {
        let kind = match change {
            Change::Add(_) => "add",
            Change::Touch(_) => "touch",
            Change::Lasting(Lasting::Remove { .. }) => "remove",
            Change::Lasting(Lasting::Pin { .. }) => "pin",
            Change::Lasting(Lasting::Clear) => "clear",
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
            self.as_slice().join(",")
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
        let mut queue =
            queue([add("a"), Change::Add(item("b", true)), touch("a"), Change::remove("a".into())]);
        assert_eq!(waiting(&queue), "add b,remove a");
        [add("c"), Change::CLEAR, add("d")].into_iter().for_each(|change| queue.push(change));
        assert_eq!(flush(&mut queue, Instant::now(), ""), "add b,remove a,clear,add d");
        assert!(queue.is_empty());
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

        [Change::CLEAR, add("d")].into_iter().for_each(|change| queue.push(change));
        assert_eq!(flush(&mut queue, now, "clear"), "", "the clear would delete a newer copy");
        assert_eq!(flush(&mut queue, now + RETRY_REFUSED, ""), "clear,add d");

        [Change::pin("e".into(), true), Change::CLEAR].into_iter().for_each(|change| queue.push(change));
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
        assert_eq!(shown(vec![Change::pin("q".into(), true), Change::CLEAR, add("n")]), "n,q*,r*");
        assert_eq!(shown(vec![touch("r"), touch("gone")]), "r*,p,q");
    }

    #[test]
    fn removals_survive_a_logout_without_contents() {
        let folder = std::env::temp_dir().join(format!("vstack-queue-{}", std::process::id()));
        let file = folder.join("pending.json");
        let mut queue = Queue::open(Some(file.clone()));
        queue.save();
        assert!(!file.exists());
        [add("secret"), Change::remove("a".into()), Change::pin("b".into(), true), Change::CLEAR]
            .into_iter()
            .for_each(|change| queue.push(change));
        queue.save();
        // What the GNOME version writes and reads.
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            r#"[{"type":"remove","id":"a"},{"type":"pin","id":"b","pinned":true},{"type":"clear"}]"#
        );
        let mut queue = Queue::open(Some(file.clone()));
        assert_eq!(flush(&mut queue, Instant::now(), ""), "remove a,pin b,clear");
        queue.save();
        assert!(!file.exists());
        fs::remove_dir_all(folder).unwrap();
    }
}
