//! Owns the clipboard history and serves it on the session bus. Never logs what was copied.

use std::error::Error;
use std::fs::{self, DirBuilder, OpenOptions, Permissions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;

use vstack_core::{Store, is_damage, set_aside};
use vstack_ipc::{APP_ID, Item, Match, OBJECT_PATH};
use zbus::{connection, fdo, interface};

/// Per reply, so the client never has to unpack much at once.
const PAGE_BYTES: usize = 1 << 20;

struct History {
    path: PathBuf,
    state: Mutex<State>,
    /// Hears about each damaged file that was set aside.
    on_damage: Sender<()>,
}

#[derive(Default)]
struct State {
    /// Opened when needed.
    store: Option<Store>,
    /// Where the last damaged file was moved to.
    damaged: Option<PathBuf>,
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
    fn new(path: PathBuf, on_damage: Sender<()>) -> Self {
        Self { path, state: Mutex::default(), on_damage }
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
    Item { id: item.id, text: item.text, pinned: item.pinned, formats: item.formats }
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
        let item = vstack_core::Item { id, text, pinned, formats };
        self.run(|store| store.add(&item))
    }

    fn touch(&self, id: &str) -> fdo::Result<()> {
        self.run(|store| store.touch(id))
    }

    fn remove(&self, id: &str) -> fdo::Result<()> {
        self.run(|store| store.remove(id))
    }

    fn set_pinned(&self, id: &str, pinned: bool) -> fdo::Result<()> {
        self.run(|store| store.set_pinned(id, pinned))
    }

    fn clear(&self) -> fdo::Result<()> {
        self.run(Store::clear)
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

    /// One item, or none.
    fn get(&self, id: &str) -> fdo::Result<Vec<Item>> {
        Ok(self.run(|store| store.get(id))?.into_iter().map(to_ipc).collect())
    }

    fn search(&self, query: &str, limit: u32) -> fdo::Result<Vec<Match>> {
        let found = self.run(|store| store.search(query, limit))?;
        Ok(found
            .into_iter()
            .map(|m| Match { id: m.id, preview: m.preview, pinned: m.pinned, mimes: m.mimes })
            .collect())
    }

    /// Where the last damaged history file is kept, or empty if none was found since the start.
    #[zbus(property)]
    fn damaged_file(&self) -> String {
        self.state().damaged.as_ref().map_or_else(String::new, |path| path.display().to_string())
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
    let folder = data.join("vstack");
    DirBuilder::new().recursive(true).mode(0o700).create(&folder)?;
    fs::set_permissions(&folder, Permissions::from_mode(0o700))?;
    let file = folder.join("history.db");
    create_private(&file)?;
    Ok(file)
}

fn main() -> Result<(), Box<dyn Error>> {
    let (on_damage, damage) = channel();
    let history = History::new(database()?, on_damage);
    history.run(|_| Ok(()))?;
    zbus::block_on(async {
        let connection =
            connection::Builder::session().name(APP_ID).serve_at(OBJECT_PATH, history).build().await?;
        let history = connection.object_server().interface::<_, History>(OBJECT_PATH).await?;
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
