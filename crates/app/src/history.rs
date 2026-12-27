//! Keeps the popup and the history in step, in a thread of its own, so the popup never waits. The history may be
//! in another program, which can be away for a while.

use crate::{tr, words};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use vstack_ipc::{Item, Match, NEWER};
use vstack_logic::Rank;
use vstack_logic::kind::Tab;
use vstack_logic::list::{Found, MAX_ITEMS, Origin, Secrets};
use vstack_logic::queue::{Change, Queue, RETRY_REFUSED};

use crate::large::{self, Files};
use crate::{Hides, Limits, Mailbox, News, Request, Showing, system};

/// How many older ones to load at once.
const OLDER: u32 = 200;
const SEARCH_LIMIT: u32 = 50;
/// How long to wait for a history that can't be reached: at first, and at most.
const RETRY: Duration = Duration::from_secs(1);
const MAX_RETRY: Duration = Duration::from_secs(30);
/// When to tell about that. A restart takes less.
const TELL: Duration = Duration::from_secs(4);

/// Why the history didn't do something.
#[derive(Debug)]
pub enum Trouble {
    /// It said no.
    Refused(String),
    /// It can't be reached.
    Away(String),
    /// A later version made the history.
    Newer,
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Refused(text) | Self::Away(text) => text,
            Self::Newer => NEWER,
        })
    }
}

pub type Result<T> = std::result::Result<T, Trouble>;

/// The history of this system. See `vstack-service` for what each of these does.
pub trait History {
    /// Returns whether an added item is pinned: an identical older one may have been. If that had large
    /// contents, its id comes second.
    fn apply(&self, change: &Change) -> Result<(bool, String)>;
    fn recent(&self, offset: u32, limit: u32) -> Result<Vec<Item>>;
    fn pinned(&self, offset: u32, limit: u32) -> Result<Vec<Item>>;
    fn older(&self, id: &str, limit: u32) -> Result<Vec<Item>>;
    /// Only what this tab shows, and the name of the kind of each.
    fn find(&self, query: &str, tab: Tab, limit: u32) -> Result<Vec<(Match, String, u8)>>;
    /// An item with all its contents.
    fn load(&self, id: &str) -> Result<Option<(Item, Files)>>;
    fn origins(&self, ids: &[&str]) -> Result<Vec<Origin>>;
    fn secrets(&self) -> Result<Secrets>;
    /// The limits, how much is used, and what is hidden.
    fn limits(&self) -> Result<(Limits, (u32, u64), Hides)>;
    fn set_limits(&self, limits: Limits) -> Result<()>;
    fn hide_secrets(&self, hide: bool) -> Result<()>;
    fn hide_codes(&self, hide: bool) -> Result<()>;
    /// Keep the small picture of an image.
    fn keep_thumbnail(&self, id: &str, picture: &[u8]) -> Result<()>;
    /// Where the last damaged file is kept, if there was one.
    fn damaged_file(&self) -> Result<String>;

    /// The module is turned off. Nothing deletes passwords or wipes what was removed after this, so do that now.
    fn close(&self) -> Result<()>;

    /// Its build if it is from another version than we are. One of us is still running from before an update.
    fn other_build(&self) -> Result<Option<String>> {
        Ok(None)
    }
    /// Replace it with the installed one.
    fn restart(&self) -> std::result::Result<(), String> {
        Ok(())
    }
    /// The same for us.
    fn restart_us(&self) -> std::result::Result<(), String> {
        Ok(())
    }
}

/// Runs until nobody sends requests any more, because the module is off.
pub fn run(
    history: impl History,
    queue: Queue,
    requests: &Receiver<Request>,
    latest_search: &AtomicU64,
    news: &Mailbox,
) {
    let mut sync = Sync {
        history,
        news,
        queue,
        stale: true,
        damaged: String::new(),
        delay: RETRY,
        down: None,
        told: false,
        outdated: false,
        told_newer: false,
    };
    sync.flush();
    loop {
        let request = if sync.queue.is_empty() && !sync.stale {
            requests.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            requests.recv_timeout(sync.delay)
        };
        match request {
            Ok(Request::Search(number, query, tab)) => {
                // Skipped if more was typed since.
                if number == latest_search.load(Ordering::Relaxed) {
                    sync.search(number, &query, tab);
                }
            }
            Ok(Request::Get(id)) => {
                let item = sync.history.load(&id).ok().flatten();
                news.send(News::Loaded(id, item));
            }
            Ok(Request::Locate(id, token)) => {
                if let Ok(Some((item, files))) = sync.history.load(&id) {
                    crate::export::locate(&item, &files, token);
                } else {
                    system().notify(tr!("That copy could not be loaded."));
                }
            }
            Ok(Request::Older(id)) => sync.older(id),
            Ok(Request::Limits(showing)) => sync.limits(showing),
            Ok(Request::SetLimits(limits)) => {
                tell_unsaved(sync.history.set_limits(limits));
                sync.limits(Showing::Update);
            }
            Ok(Request::HideSecrets(hide)) => {
                tell_unsaved(sync.history.hide_secrets(hide));
                sync.secrets();
                sync.limits(Showing::Update);
            }
            Ok(Request::HideCodes(hide)) => {
                tell_unsaved(sync.history.hide_codes(hide));
                sync.secrets();
                sync.limits(Showing::Update);
            }
            // Without one the list only takes longer. An older daemon keeps none.
            Ok(Request::KeepThumbnail(id, picture)) => drop(sync.history.keep_thumbnail(&id, &picture)),
            Ok(Request::Restart) => sync.restart(),
            Ok(Request::Change(change)) => {
                sync.queue.push(change);
                sync.queue.save(); // before it is sent, because that may take until after a logout
                sync.flush();
            }
            Err(RecvTimeoutError::Timeout) => sync.flush(),
            Err(RecvTimeoutError::Disconnected) => {
                sync.flush(); // what is left waits in its file until the module is on again
                if let Err(error) = sync.history.close() {
                    eprintln!("vstack: passwords and removed copies may still be in the history: {error}");
                }
                return;
            }
        }
    }
}

fn tell_unsaved(result: Result<()>) {
    if let Err(error) = result {
        eprintln!("vstack: {error}");
        system().notify(tr!("The setting could not be saved."));
    }
}

struct Sync<'a, H> {
    history: H,
    news: &'a Mailbox,
    queue: Queue,
    /// Whether the popup still needs the latest items.
    stale: bool,
    /// The last damaged file we heard of.
    damaged: String,
    /// When to try again if something is left.
    delay: Duration,
    /// Since when the history can't be reached.
    down: Option<Instant>,
    /// Whether a notice was shown since everything was saved.
    told: bool,
    /// Whether it is from another version than we are.
    outdated: bool,
    /// Whether the user knows that a later version made the history.
    told_newer: bool,
}

impl<H: History> Sync<'_, H> {
    /// Send what can be sent, and load the latest items if the popup needs them.
    fn flush(&mut self) {
        let result = self.try_flush();
        self.queue.save();
        match result {
            Ok(()) => {
                self.down = None;
                self.delay = if self.queue.is_empty() { RETRY } else { RETRY_REFUSED };
                self.told &= !self.queue.is_empty();
            }
            Err(error) => {
                let down = self.down.get_or_insert_with(Instant::now).elapsed();
                self.delay = down.clamp(RETRY, MAX_RETRY);
                if matches!(error, Trouble::Newer) {
                    self.tell_newer();
                } else if down >= TELL {
                    self.tell(tr!("The history can't be reached. Vstack will keep trying."), &error);
                }
            }
        }
    }

    /// Fails if the history can't be reached.
    fn try_flush(&mut self) -> Result<()> {
        self.check_build()?;
        let mut sent = false;
        while let Some((index, change)) = self.queue.next(Instant::now()) {
            sent = true;
            match self.history.apply(change) {
                Ok((pinned, before)) => {
                    self.stale |= change.reloads();
                    let change = change.clone();
                    self.queue.done(index);
                    if let Change::Add(item, _) = change {
                        large::forget(&item.id);
                        if !before.is_empty() {
                            self.news.send(News::Replaces(item.id.clone(), before));
                        }
                        if pinned && !item.pinned && !self.queue.pins(&item.id) {
                            self.news.send(News::Pinned(item.id));
                        }
                    }
                }
                Err(error @ Trouble::Refused(_)) => {
                    self.queue.refused(index, Instant::now());
                    self.tell(tr!("Some changes could not be saved. Vstack will keep trying."), &error);
                }
                Err(error) => return Err(error),
            }
        }
        if sent || self.stale {
            self.secrets();
        }
        if self.stale {
            let (items, count) = self.recent()?;
            self.origins(&items);
            let apart: HashSet<String> = items[count..].iter().map(|item| item.id.clone()).collect();
            let items = self.queue.apply(items);
            let count = items.iter().position(|item| apart.contains(&item.id)).unwrap_or(items.len());
            self.news.send(News::Recent(items, count));
            self.stale = false;
            sent = true;
        }
        if sent { self.check_damage() } else { Ok(()) }
    }

    /// After an update one of us may still be the old one. Not everything works then.
    fn check_build(&mut self) -> Result<()> {
        let other = self.history.other_build()?;
        if other.is_some() != self.outdated {
            self.outdated = other.is_some();
            self.news.send(News::Outdated(self.outdated));
            if let Some(build) = other {
                eprintln!("vstack: this is {}, but the daemon is '{build}'", vstack_ipc::BUILD);
                system().notify(
                    tr!("Vstack was updated, but a part of the old version is still running. Open Vstack and press Restart."),
                );
            }
        }
        Ok(())
    }

    /// Replace the history with the installed one. If that isn't what we expect either, we are the old one.
    fn restart(&mut self) {
        self.flush(); // whatever the old one still takes
        let mut result = self.history.restart();
        if result.is_ok() {
            self.stale = true;
            self.flush();
            if self.outdated {
                result = self.history.restart_us();
            }
        }
        if let Err(error) = result {
            eprintln!("vstack: the restart failed: {error}");
            system().notify(tr!("Vstack could not restart itself. Log out and back in instead."));
            self.news.send(News::Outdated(self.outdated));
        }
    }

    /// The latest items, and after this many of them all other pinned ones.
    fn recent(&self) -> Result<(Vec<Item>, usize)> {
        let mut items = Vec::new();
        while items.len() < MAX_ITEMS {
            let page = self.history.recent(items.len() as u32, (MAX_ITEMS - items.len()) as u32)?;
            if page.is_empty() {
                break;
            }
            items.extend(page);
        }
        let known: HashSet<String> = items.iter().map(|item| item.id.clone()).collect();
        let (count, mut offset) = (items.len(), 0);
        loop {
            let page = self.history.pinned(offset, MAX_ITEMS as u32)?;
            if page.is_empty() {
                return Ok((items, count));
            }
            offset += page.len() as u32;
            // They are older than the rest.
            items.extend(page.into_iter().filter(|item| !known.contains(&item.id)));
        }
    }

    fn older(&mut self, id: String) {
        self.flush(); // or it would find what was removed before
        let items = self.history.older(&id, OLDER).unwrap_or_else(|error| {
            eprintln!("vstack: older copies can't be loaded: {error}");
            Vec::new()
        });
        self.origins(&items);
        self.news.send(News::Older(id, self.queue.apply(items)));
        let _ = self.check_damage();
    }

    fn limits(&self, showing: Showing) {
        let limits = self.history.limits();
        let limits = limits.inspect_err(|error| eprintln!("vstack: the limits are not known: {error}"));
        self.news.send(News::Limits(showing, limits.ok()));
    }

    fn search(&mut self, number: u64, query: &str, tab: Tab) {
        self.flush(); // or it would find what was removed before
        let found = match self.history.find(query, tab, SEARCH_LIMIT) {
            Ok(found) => found,
            Err(error) => return eprintln!("vstack: only recent copies were searched: {error}"),
        };
        let mut rest = HashMap::new();
        let found = found.into_iter().map(|(Match { id, preview, marks, pinned, mimes }, kind, rank)| {
            rest.insert(id.clone(), (marks, mimes, kind, Rank::from_number(rank)));
            Item { id, text: preview, pinned, formats: Vec::new(), large: Vec::new() }
        });
        let found: Vec<Item> = found.collect();
        self.origins(&found);
        // Not the copies that only wait here.
        let found = self.queue.apply(found).into_iter().filter_map(|item| {
            let (marks, mimes, kind, rank) = rest.remove(&item.id)?;
            Some(Found { item, marks, mimes, kind, rank })
        });
        self.news.send(News::Found(number, found.collect()));
        let _ = self.check_damage();
    }

    fn secrets(&self) {
        match self.history.secrets() {
            Ok(secrets) => self.news.send(News::Secrets(secrets)),
            Err(Trouble::Newer) => {} // nothing of it is shown
            Err(error) => eprintln!("vstack: passwords and keys may be visible: {error}"),
        }
    }

    /// The list also works without them.
    fn origins(&self, items: &[Item]) {
        let ids: Vec<&str> = items.iter().map(|item| item.id.as_str()).collect();
        match self.history.origins(&ids) {
            Ok(origins) => self.news.send(News::Origins(origins)),
            Err(error) => eprintln!("vstack: apps and times are missing: {error}"),
        }
    }

    fn check_damage(&mut self) -> Result<()> {
        let path = self.history.damaged_file()?;
        if path != self.damaged {
            self.damaged = path.clone();
            if !path.is_empty() {
                self.news.send(News::Damaged(path));
            }
        }
        Ok(())
    }

    /// Only once: nothing changes until another version starts.
    fn tell_newer(&mut self) {
        // Otherwise the user knows already that a restart is needed, which may be enough.
        if !self.told_newer && !self.outdated {
            self.told_newer = true;
            eprintln!("vstack: {NEWER}");
            system().notify(words::tr(NEWER));
        }
    }

    /// Once until everything is saved, not once per change.
    fn tell(&mut self, text: &str, error: &Trouble) {
        if !self.told {
            self.told = true;
            eprintln!("vstack: {error}");
            if !self.outdated {
                system().notify(text); // otherwise the user already knows why
            }
        }
    }
}
