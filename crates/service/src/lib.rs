//! The history as a service: storage with its limits, passwords that expire, and removals that can be undone
//! for a while. Every version of Vstack uses this, on Linux behind D-Bus. Never logs what was copied.

mod limits;

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{io, mem};

pub use limits::Picked;
pub use vstack_core::Tab;
use vstack_core::{
    Mark, Store, holds_key, is_code, is_damage, is_like_password, is_newer, is_password_app, set_aside,
};
use vstack_ipc::{Item, LARGE, MAX_BYTES, Match, UNDO};

/// Per reply, so the client never has to unpack much at once.
const PAGE_BYTES: usize = 1 << 20;

/// Old copies aren't removed at once after the start: the clock may still be wrong, and pins that
/// waited for the daemon arrive first. Nor after a limit was changed: it can still be changed back.
const EXPIRE_DELAY: Duration = Duration::from_secs(60);
/// They are also removed after each new copy, once no other follows it.
const QUIET: Duration = Duration::from_millis(200);
const EXPIRE_EVERY: Duration = Duration::from_secs(60 * 60);
/// Between two steps, so requests don't have to wait until everything is removed.
const EXPIRE_PAUSE: Duration = Duration::from_millis(20);
/// What was removed is wiped after this. Longer than clients offer to undo it, so that one which
/// comes at the last moment still works.
const WIPE_AFTER: Duration = UNDO.saturating_add(Duration::from_secs(1));

/// A time when every password and code is too old. Not the last one there is, because times are added to it.
const LATER: i64 = i64::MAX / 2;

/// Why something wasn't done. It is logged already.
#[derive(Debug)]
pub enum Error {
    /// This can never work.
    Invalid(String),
    /// It may work later, for example once the disk has space again.
    Failed(String),
    /// A later version made the history. This one doesn't touch it.
    Newer,
}

pub type Result<T> = std::result::Result<T, Error>;

/// What the popup has to hear.
#[derive(Debug, PartialEq)]
pub enum Event {
    /// The history file was damaged, so a new one was started.
    Damaged,
    /// These items were over a limit, or were passwords and keys, and are gone.
    Expired(Vec<String>),
}

pub struct Service {
    path: PathBuf,
    state: Mutex<State>,
    tell: Box<dyn Fn(Event) + Send + Sync>,
    /// Hears about each new copy, and about new limits.
    on_add: Sender<()>,
    /// Hears about what was removed, by its number, and when.
    on_remove: Sender<(Instant, i64)>,
    /// Hears when a password or key may have to be deleted earlier than was known.
    on_secret: Sender<()>,
}

#[derive(Default)]
struct State {
    /// Read when needed.
    limits: Option<Picked>,
    /// When they were changed.
    limited: Option<Instant>,
    /// Opened when needed.
    store: Option<Store>,
    /// Where the last damaged file was moved to.
    damaged: Option<PathBuf>,
    /// What the last "Clear all" removed, by its number.
    cleared: Option<i64>,
    /// Whether it was logged that a later version made the history.
    is_newer: bool,
}

impl State {
    fn run<T>(
        &mut self,
        path: &Path,
        action: impl Fn(&mut Store) -> vstack_core::Result<T>,
    ) -> vstack_core::Result<T> {
        let store = match &mut self.store {
            Some(store) => store,
            closed => closed.insert(Store::resume(path)?),
        };
        action(store)
    }
}

/// Every change can be repeated without harm: clients resend when they missed the reply.
impl Service {
    /// Opens the history in this folder, or begins one. `tell` is called from other threads.
    pub fn start(folder: &Path, tell: impl Fn(Event) + Send + Sync + 'static) -> Result<Arc<Self>> {
        let failed = |error: io::Error| Error::Failed(format!("the history can't be opened: {error}"));
        let path = folder.join("history.db");
        create_folder(folder).and_then(|()| create_private(&path)).map_err(failed)?;
        let (on_add, added) = channel();
        let (on_remove, removed) = channel();
        let (on_secret, secret) = channel();
        let (state, tell) = (Mutex::default(), Box::new(tell));
        let service = Arc::new(Self { path, state, tell, on_add, on_remove, on_secret });
        // The last one may have stopped before that was wiped. It can still be undone for as long as usual.
        let (removals, cleared) = match service.run(|store| store.removals()) {
            Err(Error::Newer) => (Vec::new(), None), // everything else will say so too
            removals => removals?,
        };
        removals.into_iter().for_each(|number| service.wipe_later(Some(number)));
        service.state().cleared = cleared;
        let weak = || Arc::downgrade(&service);
        let (limited, secrets, wiped) = (weak(), weak(), weak());
        thread::spawn(move || keep_limits(&limited, &added));
        thread::spawn(move || delete_secrets(&secrets, &secret));
        thread::spawn(move || wipe_removed(&wiped, &removed));
        Ok(service)
    }

    /// Wipe everything that was removed, as if there was no time left to undo that.
    pub fn wipe_now(&self) -> Result<()> {
        self.run(|store| store.wipe(None))
    }

    /// Before this is stopped while the user goes on: do at once what would have been done later. That is to wipe
    /// what was removed, and to delete passwords and codes that aren't pinned.
    pub fn close(&self) -> Result<()> {
        self.wipe_now()?;
        self.run(|store| store.expire_secrets(LATER)).map(drop)
    }

    /// So that the first search isn't slower than the others.
    fn prepare_search(&self) {
        let _ = self.run(Store::read_words); // it is logged, and tried again
    }

    /// Exists if passwords and keys are treated like everything else.
    fn keep_secrets(&self) -> PathBuf {
        self.path.with_file_name("keep-secrets")
    }

    /// Exists if codes to log in once are hidden and deleted.
    fn hidden_codes(&self) -> PathBuf {
        self.path.with_file_name("hide-codes")
    }

    fn look_for_secrets(&self) {
        let _ = self.on_secret.send(()); // nobody listens while quitting
    }

    fn wipe_later(&self, removed: Option<i64>) {
        if let Some(number) = removed {
            let _ = self.on_remove.send((Instant::now(), number)); // nobody listens while quitting
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Do something with the store. If its file turns out to be damaged, keep that file under
    /// another name and do it with a new one.
    fn run<T>(&self, action: impl Fn(&mut Store) -> vstack_core::Result<T>) -> Result<T> {
        let mut state = self.state();
        match state.run(&self.path, &action) {
            Err(error) if is_damage(&error) => {
                state.store = None;
                state.cleared = None;
                let kept = set_aside(&self.path).map_err(cant_replace)?;
                create_private(&self.path).map_err(cant_replace)?;
                eprintln!("database: {error}. It is kept as {}", kept.display());
                state.damaged = Some(kept);
                let result = state.run(&self.path, &action);
                drop(state); // whoever hears it may ask for more
                (self.tell)(Event::Damaged);
                result
            }
            Err(error) if is_newer(&error) => {
                if !mem::replace(&mut state.is_newer, true) {
                    eprintln!("database: {error}");
                }
                return Err(Error::Newer);
            }
            result => result,
        }
        .map_err(failed)
    }

    /// Returns whether the item is pinned: an identical older one may have been.
    pub fn add(
        &self,
        id: String,
        text: String,
        pinned: bool,
        formats: Vec<(String, Vec<u8>)>,
    ) -> Result<bool> {
        if id.is_empty() || formats.is_empty() {
            return Err(Error::Invalid("an item needs an id and a format".into()));
        }
        let item = vstack_core::Item { id, text, pinned, formats, large: Vec::new() };
        let is_text =
            item.formats.iter().all(|(mime, _)| mime.starts_with("text/") && mime != "text/uri-list");
        let hides = is_text && self.hide_secrets();
        let mark = match &item.text {
            text if hides && holds_key(text) => Some(Mark::Certain),
            text if hides && is_like_password(text) => Some(Mark::Guess),
            text => (is_text && is_code(text) && self.hide_codes()).then_some(Mark::Code),
        };
        let pinned = self.run(|store| {
            let pinned = store.add(&item)?;
            if let Some(mark) = mark {
                store.mark(&item.id, mark)?;
            }
            Ok(pinned)
        })?;
        if matches!(mark, Some(Mark::Certain | Mark::Code)) {
            self.look_for_secrets();
        }
        let _ = self.on_add.send(()); // nobody listens while quitting
        Ok(pinned)
    }

    /// The same for an item with large contents, as files that can be read from the start. Also returns
    /// the id that the same contents had until now, or nothing if they are new.
    pub fn add_large(
        &self,
        id: String,
        text: String,
        pinned: bool,
        formats: Vec<(String, Vec<u8>)>,
        large: Vec<(String, File)>,
    ) -> Result<(bool, String)> {
        if id.is_empty() || large.is_empty() {
            return Err(Error::Invalid("an item needs an id and contents".into()));
        }
        let (mimes, files): (Vec<_>, Vec<_>) = large.into_iter().unzip();
        let sizes = files.iter().map(|file| file.metadata().map(|file| file.len()));
        let sizes: Vec<u64> =
            sizes.collect::<io::Result<_>>().map_err(|error| Error::Invalid(error.to_string()))?;
        if sizes.iter().sum::<u64>() > MAX_BYTES {
            return Err(Error::Invalid("the item is too large".into()));
        }
        let large = mimes.into_iter().zip(sizes).collect();
        let item = vstack_core::Item { id, text, pinned, formats, large };
        let files: Vec<&File> = files.iter().collect();
        let added = self.run(|store| store.add_large(&item, &files))?;
        let _ = self.on_add.send(()); // nobody listens while quitting
        Ok((added.pinned, added.before.unwrap_or_default()))
    }

    /// The large contents of an item, as files to read. Nothing if it is gone.
    pub fn open_large(&self, id: &str) -> Result<Vec<(String, File)>> {
        self.run(|store| store.open_large(id))
    }

    /// The small picture of an image, if there is one.
    pub fn thumbnail(&self, id: &str) -> Result<Option<Vec<u8>>> {
        self.run(|store| store.thumbnail(id))
    }

    /// Keep one. Does nothing if the item is hidden or gone.
    pub fn keep_thumbnail(&self, id: &str, picture: &[u8]) -> Result<()> {
        if picture.is_empty() || picture.len() > LARGE {
            return Err(Error::Invalid("this is no small picture".into()));
        }
        self.run(|store| store.keep_thumbnail(id, picture))
    }

    pub fn touch(&self, id: &str) -> Result<()> {
        self.run(|store| store.touch(id))
    }

    /// The same because it was pasted, at this time in seconds since 1970.
    pub fn pasted(&self, id: &str, at: i64) -> Result<()> {
        self.run(|store| store.pasted(id, at))
    }

    /// Its contents are wiped after a few seconds. Until then, `restore` brings it back.
    pub fn remove(&self, id: &str) -> Result<()> {
        self.wipe_later(self.run(|store| store.remove(id))?);
        Ok(())
    }

    /// Undo `remove`. Too late is no error.
    pub fn restore(&self, id: &str) -> Result<()> {
        self.run(|store| store.restore(id))?;
        self.look_for_secrets();
        Ok(())
    }

    pub fn set_pinned(&self, id: &str, pinned: bool) -> Result<()> {
        self.run(|store| store.set_pinned(id, pinned))?;
        if !pinned {
            self.look_for_secrets();
        }
        Ok(())
    }

    /// Remember the name of the app that an item was copied from, unless it is empty. `source` is its id, or
    /// several. What comes from a password manager is a password.
    pub fn set_app(&self, id: &str, app: &str, source: &str) -> Result<()> {
        let secret = is_password_app(source) && self.hide_secrets();
        self.run(|store| {
            if !app.is_empty() {
                store.set_app(id, app)?;
            }
            if secret { store.mark(id, Mark::Certain) } else { Ok(()) }
        })?;
        if secret {
            self.look_for_secrets();
        }
        Ok(())
    }

    /// The user says whether this is a password or key.
    pub fn set_secret(&self, id: &str, secret: bool) -> Result<()> {
        self.run(|store| store.mark(id, if secret { Mark::Yes } else { Mark::No }))?;
        self.look_for_secrets();
        Ok(())
    }

    /// The id, the app, and when it was last used in seconds since 1970. Unknown ids are left out.
    pub fn origins(&self, ids: Vec<String>) -> Result<Vec<(String, String, i64)>> {
        let origins = self.run(|store| store.origins(&ids))?;
        Ok(origins.into_iter().map(|origin| (origin.id, origin.app, origin.used_at)).collect())
    }

    /// Remove everything that isn't pinned.
    pub fn clear(&self) -> Result<()> {
        let cleared = self.run(Store::clear)?;
        // Sent again because the reply got lost: the first one still counts.
        if cleared.is_some() {
            self.state().cleared = cleared;
        }
        self.wipe_later(cleared);
        Ok(())
    }

    /// The same with a number, above 0. It tells `restore_clear` which one to undo.
    pub fn clear_as(&self, number: i64) -> Result<()> {
        if number <= 0 {
            return Err(Error::Invalid("the number has to be above 0".into()));
        }
        self.wipe_later(self.run(|store| store.clear_as(number))?);
        Ok(())
    }

    /// Undo the `clear_as` with this number. Too late is no error.
    pub fn restore_clear(&self, number: i64) -> Result<()> {
        if number <= 0 {
            return Err(Error::Invalid("the number has to be above 0".into()));
        }
        self.run(|store| store.restore_batch(-number))?;
        self.look_for_secrets();
        Ok(())
    }

    /// Undo the last `clear`. Too late is no error.
    pub fn restore_cleared(&self) -> Result<()> {
        let Some(cleared) = self.state().cleared else { return Ok(()) };
        self.run(|store| store.restore_batch(cleared))?;
        self.look_for_secrets();
        Ok(())
    }

    /// Newest first. May return fewer than `limit`: ask again from there until nothing comes back.
    pub fn recent(&self, offset: u32, limit: u32) -> Result<Vec<Item>> {
        let items = self.run(|store| store.recent(offset, limit, PAGE_BYTES))?;
        Ok(items.into_iter().map(to_ipc).collect())
    }

    /// Like `recent`, but only the pinned items.
    pub fn pinned(&self, offset: u32, limit: u32) -> Result<Vec<Item>> {
        let items = self.run(|store| store.pinned(offset, limit, PAGE_BYTES))?;
        Ok(items.into_iter().map(to_ipc).collect())
    }

    /// The items after this one, newest first, to look through. The contents are left out: only their
    /// types are there, and the start of long texts. `get` returns the rest.
    pub fn older(&self, id: &str, limit: u32) -> Result<Vec<Item>> {
        let items = self.run(|store| store.older(id, limit, PAGE_BYTES))?;
        Ok(items.into_iter().map(to_ipc).collect())
    }

    /// How many items are kept, for how many days (0 is forever), and how many megabytes.
    pub fn limits(&self) -> Picked {
        let mut state = self.state();
        *state.limits.get_or_insert_with(|| limits::read(&self.path.with_file_name("limits")))
    }

    /// What is over the new limits is removed after a minute.
    pub fn set_limits(&self, items: u32, days: u32, megabytes: u32) -> Result<()> {
        let picked = (items, days, megabytes);
        if !limits::is_valid(picked) {
            return Err(Error::Invalid("these limits are not possible".into()));
        }
        let mut state = self.state();
        limits::write(&self.path.with_file_name("limits"), picked)
            .map_err(|error| Error::Failed(format!("the limits can't be saved: {error}")))?;
        state.limits = Some(picked);
        state.limited = Some(Instant::now());
        drop(state);
        let _ = self.on_add.send(()); // nobody listens while quitting
        Ok(())
    }

    /// How many items there are, and how many bytes they need on the disk.
    pub fn usage(&self) -> Result<(u32, u64)> {
        self.run(|store| Ok((store.count()?, store.used_bytes()? as u64)))
    }

    /// The ids of what shouldn't be shown: passwords and keys, which are deleted a minute after their last use
    /// unless they are pinned, and what only looks like one, which is kept.
    pub fn secrets(&self) -> Result<(Vec<String>, Vec<String>)> {
        self.run(|store| store.secrets())
    }

    /// Whether to look for those at all.
    pub fn hide_secrets(&self) -> bool {
        !self.keep_secrets().exists()
    }

    pub fn set_hide_secrets(&self, hide: bool) -> Result<()> {
        remember(&self.keep_secrets(), !hide)?;
        if hide { Ok(()) } else { self.run(Store::forget_secrets) }
    }

    /// Whether to hide codes to log in once, and delete them after five minutes.
    pub fn hide_codes(&self) -> bool {
        self.hidden_codes().exists()
    }

    pub fn set_hide_codes(&self, hide: bool) -> Result<()> {
        remember(&self.hidden_codes(), hide)?;
        if hide { Ok(()) } else { self.run(Store::forget_codes) }
    }

    /// One item, or none.
    pub fn get(&self, id: &str) -> Result<Vec<Item>> {
        Ok(self.run(|store| store.get(id))?.into_iter().map(to_ipc).collect())
    }

    pub fn search(&self, query: &str, limit: u32) -> Result<Vec<Match>> {
        Ok(self.find(query, Tab::All, limit)?.into_iter().map(|(found, ..)| found).collect())
    }

    /// The same, but only for what this tab shows, and with the name of the kind of each and the number of its
    /// rank.
    pub fn find(&self, query: &str, tab: Tab, limit: u32) -> Result<Vec<(Match, String, u8)>> {
        let found = self.run(|store| store.search_in(query, tab, limit))?;
        let to_ipc = |m: vstack_core::Match| {
            let found =
                Match { id: m.id, preview: m.preview, marks: m.marks, pinned: m.pinned, mimes: m.mimes };
            (found, m.kind, m.rank.number())
        };
        Ok(found.into_iter().map(to_ipc).collect())
    }

    /// Where the last damaged history file is kept, or empty if none was found since the start.
    pub fn damaged_file(&self) -> String {
        self.state().damaged.as_ref().map_or_else(String::new, |path| path.display().to_string())
    }
}

/// A setting is a file that is there or not.
fn remember(file: &Path, exists: bool) -> Result<()> {
    let done = if exists {
        File::create(file).map(drop)
    } else {
        fs::remove_file(file).or_else(|error| match error.kind() {
            io::ErrorKind::NotFound => Ok(()),
            _ => Err(error),
        })
    };
    done.map_err(|error| Error::Failed(format!("the setting can't be saved: {error}")))
}

fn failed(error: vstack_core::Error) -> Error {
    eprintln!("database: {error}");
    Error::Failed(format!("database: {error}"))
}

fn cant_replace(error: io::Error) -> Error {
    eprintln!("can't replace the damaged database: {error}");
    Error::Failed(format!("can't replace the damaged database: {error}"))
}

fn to_ipc(item: vstack_core::Item) -> Item {
    Item { id: item.id, text: item.text, pinned: item.pinned, formats: item.formats, large: item.large }
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs() as i64)
}

/// Remove what is over the limits, now and then.
fn keep_limits(service: &Weak<Service>, added: &Receiver<()>) {
    let start = Instant::now();
    loop {
        while added.recv_timeout(QUIET).is_ok() {}
        let wait = |service: &Service| {
            let changed = service.state().limited;
            EXPIRE_DELAY.saturating_sub(changed.unwrap_or(start).max(start).elapsed())
        };
        let left = loop {
            let Some(service) = service.upgrade() else { return };
            let left = wait(&service);
            if !left.is_zero() {
                service.prepare_search();
                break left;
            }
            let limits = limits::limits(service.limits());
            let ids = service.run(|store| store.expire(&limits, now()));
            let Some(ids) = ids.ok().filter(|ids| !ids.is_empty()) else {
                service.prepare_search();
                break EXPIRE_EVERY;
            };
            (service.tell)(Event::Expired(ids));
            drop(service);
            thread::sleep(EXPIRE_PAUSE);
        };
        if added.recv_timeout(left) == Err(RecvTimeoutError::Disconnected) {
            return;
        }
    }
}

/// Delete passwords and keys when their time is up.
fn delete_secrets(service: &Weak<Service>, changed: &Receiver<()>) {
    // After a start, pins that waited for the service arrive first.
    let start = Instant::now();
    loop {
        let Some(running) = service.upgrade() else { return };
        let now = now();
        // An error is logged, and it is tried again.
        let wait = match running.run(|store| store.next_secret(now)) {
            Err(_) => EXPIRE_DELAY,
            Ok(None) => {
                drop(running);
                if changed.recv().is_err() {
                    return;
                }
                continue;
            }
            Ok(Some(left)) => {
                Duration::from_secs(left as u64).max(EXPIRE_DELAY.saturating_sub(start.elapsed()))
            }
        };
        if wait.is_zero() {
            match running.run(|store| store.expire_secrets(now)) {
                Ok(ids) => {
                    (running.tell)(Event::Expired(ids));
                    running.prepare_search();
                }
                Err(_) => {
                    drop(running);
                    thread::sleep(EXPIRE_DELAY);
                }
            }
            continue;
        }
        drop(running);
        if changed.recv_timeout(wait) == Err(RecvTimeoutError::Disconnected) {
            return;
        }
    }
}

/// Overwrite what was removed, once that can't be undone any more.
fn wipe_removed(service: &Weak<Service>, removed: &Receiver<(Instant, i64)>) {
    for (time, number) in removed {
        thread::sleep(WIPE_AFTER.saturating_sub(time.elapsed()));
        let Some(service) = service.upgrade() else { return };
        // An error is logged. Then it is wiped after the next start.
        let _ = service.run(|store| store.wipe(Some(number)));
        service.prepare_search();
    }
}

/// Readable by this user only. On Windows, that is how the folder for data is already.
fn create_folder(folder: &Path) -> io::Result<()> {
    let mut builder = DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.recursive(true).create(folder)?;
    protect(folder, 0o700)
}

/// SQLite gives its journal the same permissions.
fn create_private(file: &Path) -> io::Result<()> {
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.append(true).create(true).open(file)?;
    protect(file, 0o600)
}

#[cfg(unix)]
fn protect(path: &Path, mode: u32) -> io::Result<()> {
    fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(mode))
}

#[cfg(not(unix))]
fn protect(_: &Path, _: u32) -> io::Result<()> {
    Ok(())
}
