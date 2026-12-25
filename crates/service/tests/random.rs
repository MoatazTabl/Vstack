//! Any order of copying, pinning, removing, undoing, clearing and restarting must never lose a pinned copy,
//! or bring back a wiped one. This runs the popup's own list and queue against the real history service.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use std::{env, fs, process};

use vstack_ipc::Item;
use vstack_logic::large::Files;
use vstack_logic::list::{List, MAX_ITEMS};
use vstack_logic::queue::{Change, Lasting, Queue};
use vstack_service::Service;

const TEXT: &str = "text/plain;charset=utf-8";
/// Fewer elsewhere, where each change takes longer to reach the disk.
const RUNS: u64 = if cfg!(target_os = "linux") { 60 } else { 10 };
const STEPS: usize = 250;

/// SplitMix64: small, and the same numbers on every system.
struct Random(u64);

impl Random {
    fn below(&mut self, end: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % end as u64) as usize
    }
}

struct World {
    folder: PathBuf,
    /// None while it is down.
    service: Option<Arc<Service>>,
    list: List,
    queue: Queue,
    stale: bool,
    copies: usize,
    /// Every text that was ever copied, and is not known to be wiped.
    texts: BTreeSet<String>,
    /// What the user pinned, and neither unpinned nor removed.
    pinned: BTreeSet<String>,
    /// What can't be undone any more. It may only come back by copying it again.
    wiped: BTreeSet<String>,
    /// The ids of what the service got. Other copies are only in memory, on purpose, until they arrive.
    delivered: BTreeSet<String>,
    /// What to print if something is wrong.
    log: Vec<String>,
}

fn start(folder: &Path) -> Arc<Service> {
    Service::start(folder, |_| {}).unwrap()
}

impl World {
    fn new(folder: PathBuf) -> Self {
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        let service = Some(start(&folder));
        let queue = Queue::open(Some(folder.join("waiting.json")));
        let mut world = Self {
            folder,
            service,
            list: List::default(),
            queue,
            stale: true,
            copies: 0,
            texts: BTreeSet::new(),
            pinned: BTreeSet::new(),
            wiped: BTreeSet::new(),
            delivered: BTreeSet::new(),
            log: Vec::new(),
        };
        world.flush(usize::MAX);
        world
    }

    fn push(&mut self, change: Change) {
        self.queue.push(change);
        self.queue.save();
    }

    /// What the popup shows: each text, and whether it is pinned.
    fn shown(&self) -> BTreeMap<String, bool> {
        let mut shown = BTreeMap::new();
        for item in (0..self.list.len()).filter_map(|index| self.list.get(index)) {
            *shown.entry(item.text.clone()).or_default() |= item.pinned;
        }
        shown
    }

    fn saved(&self) -> BTreeMap<String, bool> {
        let mut saved = BTreeMap::new();
        for item in self.service.as_ref().unwrap().recent(0, 10_000).unwrap() {
            *saved.entry(item.text).or_default() |= item.pinned;
        }
        saved
    }

    /// Like `try_flush` of the KDE version. Stops after a number of changes, as if the service crashed
    /// after it did the last one, but before it could reply.
    fn flush(&mut self, crash_after: usize) {
        let Some(service) = self.service.clone() else { return };
        let mut sent = 0;
        while let Some((index, change)) = self.queue.next(Instant::now()) {
            let change = change.clone();
            let mut pinned = false;
            match &change {
                Change::Add(item, _) => {
                    let Item { id, text, pinned: pin, formats, .. } = item.clone();
                    pinned = service.add(id, text, pin, formats).unwrap();
                    self.delivered.insert(item.id.clone());
                }
                Change::Touch(id) => service.touch(id).unwrap(),
                Change::Paste { id, at } => service.pasted(id, *at).unwrap(),
                Change::App { id, app, source } => service.set_app(id, app, source).unwrap(),
                Change::Lasting(Lasting::Secret { id, secret }) => service.set_secret(id, *secret).unwrap(),
                Change::Lasting(Lasting::Remove { id }) => service.remove(id).unwrap(),
                Change::Lasting(Lasting::Restore { id }) => service.restore(id).unwrap(),
                Change::Lasting(Lasting::Pin { id, pinned }) => service.set_pinned(id, *pinned).unwrap(),
                Change::Lasting(Lasting::Clear { number }) => service.clear_as(*number).unwrap(),
                Change::Lasting(Lasting::Unclear { number }) => service.restore_clear(*number).unwrap(),
            }
            sent += 1;
            if sent > crash_after {
                self.service = None;
                return;
            }
            self.stale |= change.reloads();
            self.queue.done(index);
            if let Change::Add(item, _) = change
                && pinned
                && !item.pinned
                && !self.queue.pins(&item.id)
            {
                self.list.set_pinned(&item.id, true);
            }
        }
        if std::mem::take(&mut self.stale) {
            let items = service.recent(0, MAX_ITEMS as u32).unwrap();
            let items = self.queue.apply(items);
            let count = items.len();
            self.list.load(items, count);
        }
        self.queue.save();
    }

    /// The popup starts again. It forgets what can be undone, and copies that never reached the service.
    fn restart_popup(&mut self) {
        let items = (0..self.list.len()).filter_map(|index| self.list.get(index));
        for item in items.filter(|item| !self.delivered.contains(&item.id)) {
            self.pinned.remove(&item.text);
        }
        self.list = List::default();
        self.queue = Queue::open(Some(self.folder.join("waiting.json")));
        self.stale = true;
    }

    /// So late that nothing can be undone any more.
    fn much_later(&mut self) {
        self.service.get_or_insert_with(|| start(&self.folder));
        self.flush(usize::MAX);
        self.restart_popup();
        self.flush(usize::MAX);
        self.service.as_ref().unwrap().wipe_now().unwrap();
        let shown = self.shown();
        for text in std::mem::take(&mut self.texts) {
            if shown.contains_key(&text) {
                self.texts.insert(text);
            } else {
                self.wiped.insert(text);
            }
        }
        self.check();
    }

    fn step(&mut self, random: &mut Random) {
        let count = self.list.len();
        let pick = random.below(count.max(1));
        let picked = self.list.get(pick).map(|item| (item.id.clone(), item.text.clone(), item.pinned));
        match (random.below(100), picked) {
            (0..30, _) => {
                self.copies += 1;
                // Often something that was copied before, even if it is removed or wiped by now.
                let text = match random.below(3) {
                    0 => format!("copy number {}.", random.below(self.copies)),
                    _ => format!("copy number {}.", self.copies),
                };
                self.log.push(format!("copy {text}"));
                let item = Item {
                    id: format!("id-{}", self.copies),
                    formats: vec![(TEXT.into(), text.clone().into_bytes())],
                    text: text.clone(),
                    pinned: false,
                    large: Vec::new(),
                };
                let change = self.list.add(item, Files::new());
                self.push(change);
                self.wiped.remove(&text);
                self.texts.insert(text);
            }
            (30..45, Some((_, text, pinned))) => {
                self.log.push(format!("{} {text}", if pinned { "unpin" } else { "pin" }));
                let change = self.list.toggle_pin(pick).unwrap();
                self.push(change);
                self.learn_pins(&[text]);
            }
            (45..58, Some((_, text, _))) => {
                self.log.push(format!("remove {text}"));
                let change = self.list.remove(pick).unwrap();
                self.push(change);
                self.learn_pins(&[text]);
            }
            (58..64, Some((id, text, _))) => {
                self.log.push(format!("paste {text}"));
                let item = self.list.recent(&id).unwrap().clone();
                let change = self.list.pasted(item);
                self.push(change);
            }
            (64..68, _) => {
                self.log.push("clear".into());
                let change = self.list.clear();
                self.push(change);
            }
            (68..80, _) => {
                let before = self.shown();
                let changes = self.list.undo();
                if !changes.is_empty() {
                    self.log.push("undo".into());
                    changes.into_iter().for_each(|change| self.push(change));
                    let back: Vec<_> =
                        self.shown().into_keys().filter(|text| !before.contains_key(text)).collect();
                    self.learn_pins(&back);
                }
            }
            (80..88, _) => {
                self.log.push("the service stops, or starts again".into());
                self.service = match self.service {
                    Some(_) => None,
                    None => Some(start(&self.folder)),
                };
            }
            (88..92, _) => {
                self.log.push("the popup starts again".into());
                self.restart_popup();
            }
            (92..95, _) => {
                self.log.push("much later".into());
                self.much_later();
            }
            _ => {
                let crash_after = random.below(6);
                self.log.push(format!("a crash after {crash_after} changes"));
                self.flush(crash_after);
            }
        }
        if random.below(3) > 0 {
            self.flush(usize::MAX);
        }
        if random.below(8) == 0 {
            self.log.push("everything arrives".into());
            self.service.get_or_insert_with(|| start(&self.folder));
            self.flush(usize::MAX);
            self.check();
        }
    }

    /// What the user did to these on purpose.
    fn learn_pins(&mut self, texts: &[String]) {
        let shown = self.shown();
        for text in texts {
            if shown.get(text) == Some(&true) {
                self.pinned.insert(text.clone());
            } else {
                self.pinned.remove(text);
            }
        }
    }

    /// Once the service has every change.
    fn check(&self) {
        let (shown, saved) = (self.shown(), self.saved());
        for text in &self.pinned {
            assert_eq!(shown.get(text), Some(&true), "the popup lost the pinned {text}");
            assert_eq!(saved.get(text), Some(&true), "the history lost the pinned {text}");
        }
        for text in &self.wiped {
            assert!(!shown.contains_key(text), "the popup shows the wiped {text}");
            assert!(!saved.contains_key(text), "the history has the wiped {text}");
        }
        assert_eq!(shown, saved, "the popup and the history differ");
    }

    /// Nothing that is wiped may be left in any file.
    fn check_files(&self) {
        for file in fs::read_dir(&self.folder).unwrap().map(|file| file.unwrap().path()) {
            let Ok(bytes) = fs::read(&file) else { continue }; // a folder
            let bytes = String::from_utf8_lossy(&bytes);
            for text in &self.wiped {
                assert!(!bytes.contains(text.as_str()), "{text} is still in {}", file.display());
            }
        }
    }
}

fn run(seed: u64) {
    /// Tells how it came to this.
    struct Tell<'a>(u64, &'a mut World);
    impl Drop for Tell<'_> {
        fn drop(&mut self) {
            if std::thread::panicking() {
                let log = &self.1.log;
                let last = log.len().saturating_sub(40);
                eprintln!("seed {}, after {} steps:\n{}", self.0, log.len(), log[last..].join("\n"));
            }
        }
    }
    let mut random = Random(seed);
    let mut world = World::new(env::temp_dir().join(format!("vstack-random-{}-{seed}", process::id())));
    {
        let tell = Tell(seed, &mut world);
        for _ in 0..STEPS {
            tell.1.step(&mut random);
        }
        tell.1.much_later();
        tell.1.check_files();
    }
    let folder = world.folder.clone();
    drop(world);
    let _ = fs::remove_dir_all(folder); // Windows may still have it open
}

#[test]
fn no_order_of_changes_loses_a_pin_or_brings_back_what_was_wiped() {
    let seeds = match env::var("SEED") {
        Ok(seed) => vec![seed.parse().unwrap()],
        Err(_) => (0..RUNS).collect(),
    };
    seeds.into_iter().for_each(run);
}
