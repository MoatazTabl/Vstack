//! Owns the clipboard history and serves it on the session bus. Never logs what was copied.

mod limits;

use std::error::Error;
use std::fs::{self, DirBuilder, File, OpenOptions, Permissions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use limits::Picked;
use vstack_core::{Mark, Store, is_damage, is_key, is_like_password, is_password_app, set_aside};
use vstack_ipc::{APP_ID, BUILD, Item, MAX_BYTES, Match, OBJECT_PATH, UNDO};
use zbus::OwnedFd;
use zbus::object_server::{InterfaceRef, SignalEmitter};
use zbus::{connection, fdo, interface};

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

struct History {
    path: PathBuf,
    state: Mutex<State>,
    /// Hears about each damaged file that was set aside.
    on_damage: Sender<()>,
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
}

impl State {
    fn run<T>(
        &mut self,
        path: &Path,
        action: impl Fn(&mut Store) -> vstack_core::Result<T>,
    ) -> vstack_core::Result<T> {
        let store = match &mut self.store {
            Some(store) => store,
            closed => closed.insert(Store::open(path)?),
        };
        action(store)
    }
}

impl History {
    fn new(
        path: PathBuf,
        on_damage: Sender<()>,
        on_add: Sender<()>,
        on_remove: Sender<(Instant, i64)>,
        on_secret: Sender<()>,
    ) -> Self {
        Self { path, state: Mutex::default(), on_damage, on_add, on_remove, on_secret }
    }

    /// Exists if passwords and keys are treated like everything else.
    fn keep_secrets(&self) -> PathBuf {
        self.path.with_file_name("keep-secrets")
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
    fn run<T>(&self, action: impl Fn(&mut Store) -> vstack_core::Result<T>) -> fdo::Result<T> {
        let mut state = self.state();
        match state.run(&self.path, &action) {
            Err(error) if is_damage(&error) => {
                state.store = None;
                state.cleared = None;
                let kept = set_aside(&self.path).map_err(cant_replace)?;
                create_private(&self.path).map_err(cant_replace)?;
                eprintln!("database: {error}. It is kept as {}", kept.display());
                state.damaged = Some(kept);
                let _ = self.on_damage.send(()); // nobody listens while quitting
                state.run(&self.path, &action)
            }
            result => result,
        }
        .map_err(failed)
    }
}

fn failed(error: vstack_core::Error) -> fdo::Error {
    eprintln!("database: {error}");
    fdo::Error::Failed(format!("database: {error}"))
}

fn cant_replace(error: io::Error) -> fdo::Error {
    eprintln!("can't replace the damaged database: {error}");
    fdo::Error::Failed(format!("can't replace the damaged database: {error}"))
}

fn to_ipc(item: vstack_core::Item) -> Item {
    Item { id: item.id, text: item.text, pinned: item.pinned, formats: item.formats, large: item.large }
}

/// Every change can be repeated without harm: clients resend when they missed the reply.
#[interface(name = "io.github.MoatazTabl.Vstack1")]
impl History {
    /// Returns whether the item is pinned: an identical older one may have been.
    fn add(
        &self,
        id: String,
        text: String,
        pinned: bool,
        formats: Vec<(String, Vec<u8>)>,
    ) -> fdo::Result<bool> {
        if id.is_empty() || formats.is_empty() {
            return Err(fdo::Error::InvalidArgs("an item needs an id and a format".into()));
        }
        let item = vstack_core::Item { id, text, pinned, formats, large: Vec::new() };
        let is_text =
            item.formats.iter().all(|(mime, _)| mime.starts_with("text/") && mime != "text/uri-list");
        let mark = match &item.text {
            _ if !is_text || !self.hide_secrets() => None,
            text if is_key(text) => Some(Mark::Certain),
            text => is_like_password(text).then_some(Mark::Guess),
        };
        let pinned = self.run(|store| {
            let pinned = store.add(&item)?;
            if let Some(mark) = mark {
                store.mark(&item.id, mark)?;
            }
            Ok(pinned)
        })?;
        if mark == Some(Mark::Certain) {
            self.look_for_secrets();
        }
        let _ = self.on_add.send(()); // nobody listens while quitting
        Ok(pinned)
    }

    /// The same for an item with large contents, as files that can be read from the start. Also returns
    /// the id that the same contents had until now, or nothing if they are new.
    fn add_large(
        &self,
        id: String,
        text: String,
        pinned: bool,
        formats: Vec<(String, Vec<u8>)>,
        large: Vec<(String, OwnedFd)>,
    ) -> fdo::Result<(bool, String)> {
        if id.is_empty() || large.is_empty() {
            return Err(fdo::Error::InvalidArgs("an item needs an id and contents".into()));
        }
        let (mimes, files): (Vec<_>, Vec<_>) = large
            .into_iter()
            .map(|(mime, file)| (mime, File::from(std::os::fd::OwnedFd::from(file))))
            .unzip();
        let sizes = files.iter().map(|file| file.metadata().map(|file| file.len()));
        let sizes: Vec<u64> =
            sizes.collect::<io::Result<_>>().map_err(|error| fdo::Error::InvalidArgs(error.to_string()))?;
        if sizes.iter().sum::<u64>() > MAX_BYTES {
            return Err(fdo::Error::InvalidArgs("the item is too large".into()));
        }
        let large = mimes.into_iter().zip(sizes).collect();
        let item = vstack_core::Item { id, text, pinned, formats, large };
        let files: Vec<&File> = files.iter().collect();
        let added = self.run(|store| store.add_large(&item, &files))?;
        let _ = self.on_add.send(()); // nobody listens while quitting
        Ok((added.pinned, added.before.unwrap_or_default()))
    }

    /// The large contents of an item, as files to read. Nothing if it is gone.
    fn open_large(&self, id: &str) -> fdo::Result<Vec<(String, OwnedFd)>> {
        let files = self.run(|store| store.open_large(id))?;
        Ok(files.into_iter().map(|(mime, file)| (mime, std::os::fd::OwnedFd::from(file).into())).collect())
    }

    fn touch(&self, id: &str) -> fdo::Result<()> {
        self.run(|store| store.touch(id))
    }

    /// Its contents are wiped after a few seconds. Until then, `restore` brings it back.
    fn remove(&self, id: &str) -> fdo::Result<()> {
        self.wipe_later(self.run(|store| store.remove(id))?);
        Ok(())
    }

    /// Undo `remove`. Too late is no error.
    fn restore(&self, id: &str) -> fdo::Result<()> {
        self.run(|store| store.restore(id))?;
        self.look_for_secrets();
        Ok(())
    }

    fn set_pinned(&self, id: &str, pinned: bool) -> fdo::Result<()> {
        self.run(|store| store.set_pinned(id, pinned))?;
        if !pinned {
            self.look_for_secrets();
        }
        Ok(())
    }

    /// Remember the name of the app that an item was copied from, unless it is empty. `source` is its id, or
    /// several. What comes from a password manager is a password.
    fn set_app(&self, id: &str, app: &str, source: &str) -> fdo::Result<()> {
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
    fn set_secret(&self, id: &str, secret: bool) -> fdo::Result<()> {
        self.run(|store| store.mark(id, if secret { Mark::Yes } else { Mark::No }))?;
        self.look_for_secrets();
        Ok(())
    }

    /// The id, the app, and when it was last used in seconds since 1970. Unknown ids are left out.
    fn origins(&self, ids: Vec<String>) -> fdo::Result<Vec<(String, String, i64)>> {
        let origins = self.run(|store| store.origins(&ids))?;
        Ok(origins.into_iter().map(|origin| (origin.id, origin.app, origin.used_at)).collect())
    }

    /// Remove everything that isn't pinned.
    fn clear(&self) -> fdo::Result<()> {
        let cleared = self.run(Store::clear)?;
        // Sent again because the reply got lost: the first one still counts.
        if cleared.is_some() {
            self.state().cleared = cleared;
        }
        self.wipe_later(cleared);
        Ok(())
    }

    /// Undo the last `clear`. Too late is no error.
    fn restore_cleared(&self) -> fdo::Result<()> {
        let Some(cleared) = self.state().cleared else { return Ok(()) };
        self.run(|store| store.restore_batch(cleared))?;
        self.look_for_secrets();
        Ok(())
    }

    /// Newest first. May return fewer than `limit`: ask again from there until nothing comes back.
    fn recent(&self, offset: u32, limit: u32) -> fdo::Result<Vec<Item>> {
        let items = self.run(|store| store.recent(offset, limit, PAGE_BYTES))?;
        Ok(items.into_iter().map(to_ipc).collect())
    }

    /// Like `recent`, but only the pinned items.
    fn pinned(&self, offset: u32, limit: u32) -> fdo::Result<Vec<Item>> {
        let items = self.run(|store| store.pinned(offset, limit, PAGE_BYTES))?;
        Ok(items.into_iter().map(to_ipc).collect())
    }

    /// The items after this one, newest first, to look through. The contents are left out: only their
    /// types are there, and the start of long texts. `get` returns the rest.
    fn older(&self, id: &str, limit: u32) -> fdo::Result<Vec<Item>> {
        let items = self.run(|store| store.older(id, limit, PAGE_BYTES))?;
        Ok(items.into_iter().map(to_ipc).collect())
    }

    /// How many items are kept, for how many days (0 is forever), and how many megabytes.
    fn limits(&self) -> Picked {
        let mut state = self.state();
        *state.limits.get_or_insert_with(|| limits::read(&self.path.with_file_name("limits")))
    }

    /// What is over the new limits is removed after a minute.
    fn set_limits(&self, items: u32, days: u32, megabytes: u32) -> fdo::Result<()> {
        let picked = (items, days, megabytes);
        if !limits::is_valid(picked) {
            return Err(fdo::Error::InvalidArgs("these limits are not possible".into()));
        }
        let mut state = self.state();
        limits::write(&self.path.with_file_name("limits"), picked)
            .map_err(|error| fdo::Error::Failed(format!("the limits can't be saved: {error}")))?;
        state.limits = Some(picked);
        state.limited = Some(Instant::now());
        drop(state);
        let _ = self.on_add.send(()); // nobody listens while quitting
        Ok(())
    }

    /// How many items there are, and how many bytes they need on the disk.
    fn usage(&self) -> fdo::Result<(u32, u64)> {
        self.run(|store| Ok((store.count()?, store.used_bytes()? as u64)))
    }

    /// The ids of what shouldn't be shown: passwords and keys, which are deleted a minute after their last use
    /// unless they are pinned, and what only looks like one, which is kept.
    fn secrets(&self) -> fdo::Result<(Vec<String>, Vec<String>)> {
        self.run(|store| store.secrets())
    }

    /// Whether to look for those at all.
    #[zbus(property)]
    fn hide_secrets(&self) -> bool {
        !self.keep_secrets().exists()
    }

    #[zbus(property)]
    fn set_hide_secrets(&self, hide: bool) -> fdo::Result<()> {
        let done = if hide {
            fs::remove_file(self.keep_secrets()).or_else(|error| match error.kind() {
                io::ErrorKind::NotFound => Ok(()),
                _ => Err(error),
            })
        } else {
            File::create(self.keep_secrets()).map(drop)
        };
        done.map_err(|error| fdo::Error::Failed(format!("the setting can't be saved: {error}")))?;
        if hide { Ok(()) } else { self.run(Store::forget_secrets) }
    }

    /// One item, or none.
    fn get(&self, id: &str) -> fdo::Result<Vec<Item>> {
        Ok(self.run(|store| store.get(id))?.into_iter().map(to_ipc).collect())
    }

    fn search(&self, query: &str, limit: u32) -> fdo::Result<Vec<Match>> {
        let found = self.run(|store| store.search(query, limit))?;
        Ok(found
            .into_iter()
            .map(|m| Match { id: m.id, preview: m.preview, marks: m.marks, pinned: m.pinned, mimes: m.mimes })
            .collect())
    }

    /// These items were over a limit, or were passwords and keys, and are gone.
    #[zbus(signal)]
    async fn expired(emitter: &SignalEmitter<'_>, ids: Vec<String>) -> zbus::Result<()>;

    /// Which build this is. Clients of another one ask the user to restart.
    #[zbus(property(emits_changed_signal = "const"))]
    fn build(&self) -> &str {
        BUILD
    }

    /// Where the last damaged history file is kept, or empty if none was found since the start.
    #[zbus(property)]
    fn damaged_file(&self) -> String {
        self.state().damaged.as_ref().map_or_else(String::new, |path| path.display().to_string())
    }
}

/// Remove what is over the limits, now and then.
fn keep_limits(history: &InterfaceRef<History>, added: &Receiver<()>) {
    let start = Instant::now();
    loop {
        while added.recv_timeout(QUIET).is_ok() {}
        let wait = || {
            let changed = zbus::block_on(history.get()).state().limited;
            EXPIRE_DELAY.saturating_sub(changed.unwrap_or(start).max(start).elapsed())
        };
        while wait().is_zero() {
            let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs() as i64);
            let history_now = zbus::block_on(history.get());
            let limits = limits::limits(history_now.limits());
            let ids = history_now.run(|store| store.expire(&limits, now));
            drop(history_now);
            let Some(ids) = ids.ok().filter(|ids| !ids.is_empty()) else { break };
            if let Err(error) = zbus::block_on(History::expired(history.signal_emitter(), ids)) {
                eprintln!("the popup was not told about removed copies: {error}");
            }
            thread::sleep(EXPIRE_PAUSE);
        }
        prepare_search(history);
        let wait = match wait() {
            Duration::ZERO => EXPIRE_EVERY,
            delay => delay,
        };
        if added.recv_timeout(wait) == Err(RecvTimeoutError::Disconnected) {
            return;
        }
    }
}

/// Delete passwords and keys when their time is up.
fn delete_secrets(history: &InterfaceRef<History>, changed: &Receiver<()>) {
    // After a start, pins that waited for the daemon arrive first.
    let start = Instant::now();
    loop {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs() as i64);
        let Ok(next) = zbus::block_on(history.get()).run(|store| store.next_secret(now)) else {
            thread::sleep(EXPIRE_DELAY); // it is logged
            continue;
        };
        let Some(left) = next else {
            match changed.recv() {
                Ok(()) => continue,
                Err(_) => return,
            }
        };
        let left = Duration::from_secs(left as u64).max(EXPIRE_DELAY.saturating_sub(start.elapsed()));
        if !left.is_zero() {
            if changed.recv_timeout(left) == Err(RecvTimeoutError::Disconnected) {
                return;
            }
            continue;
        }
        match zbus::block_on(history.get()).run(|store| store.expire_secrets(now)) {
            Ok(ids) => {
                if let Err(error) = zbus::block_on(History::expired(history.signal_emitter(), ids)) {
                    eprintln!("the popup was not told about removed copies: {error}");
                }
                prepare_search(history);
            }
            Err(_) => thread::sleep(EXPIRE_DELAY),
        }
    }
}

/// So that the first search with a typo isn't slower than the others.
fn prepare_search(history: &InterfaceRef<History>) {
    let _ = zbus::block_on(history.get()).run(Store::read_words); // it is logged, and tried again
}

/// Overwrite what was removed, once that can't be undone any more.
fn wipe_removed(history: &InterfaceRef<History>, removed: &Receiver<(Instant, i64)>) {
    for (time, number) in removed {
        thread::sleep(WIPE_AFTER.saturating_sub(time.elapsed()));
        // An error is logged. Then it is wiped at the next start.
        let _ = zbus::block_on(history.get()).run(|store| store.wipe(Some(number)));
        prepare_search(history);
    }
}

/// Readable by this user only. SQLite gives its journal the same permissions.
fn create_private(file: &Path) -> io::Result<()> {
    OpenOptions::new().append(true).create(true).mode(0o600).open(file)?;
    fs::set_permissions(file, Permissions::from_mode(0o600))
}

/// The database file.
fn database() -> Result<PathBuf, Box<dyn Error>> {
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| Some(std::env::home_dir()?.join(".local/share")))
        .ok_or("no home folder")?;
    let folder = data.join("vstack"); // large contents are in a folder in there
    DirBuilder::new().recursive(true).mode(0o700).create(&folder)?;
    fs::set_permissions(&folder, Permissions::from_mode(0o700))?;
    let file = folder.join("history.db");
    create_private(&file)?;
    Ok(file)
}

fn main() -> Result<(), Box<dyn Error>> {
    let (on_damage, damage) = channel();
    let (on_add, added) = channel();
    let (on_remove, removed) = channel();
    let (on_secret, secret) = channel();
    let history = History::new(database()?, on_damage, on_add, on_remove, on_secret);
    history.run(|_| Ok(()))?;
    zbus::block_on(async {
        let connection =
            connection::Builder::session().name(APP_ID).serve_at(OBJECT_PATH, history).build().await?;
        let history = connection.object_server().interface::<_, History>(OBJECT_PATH).await?;
        let limited = history.clone();
        thread::spawn(move || keep_limits(&limited, &added));
        let secrets = history.clone();
        thread::spawn(move || delete_secrets(&secrets, &secret));
        let wiped = history.clone();
        thread::spawn(move || wipe_removed(&wiped, &removed));
        thread::spawn(move || {
            for () in damage {
                let _ = zbus::block_on(async {
                    history.get().await.damaged_file_changed(history.signal_emitter()).await
                });
            }
        });
        connection.closed().await;
        Ok(())
    })
}
