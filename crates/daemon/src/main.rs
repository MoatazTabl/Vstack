//! Owns the clipboard history and serves it on the session bus. Never logs what was copied.

use std::error::Error;
use std::fs::{self, DirBuilder, OpenOptions, Permissions};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use vstack_core::Store;
use vstack_ipc::{APP_ID, Item, Match, OBJECT_PATH};
use zbus::{connection, fdo, interface};

/// Per reply, so the client never has to unpack much at once.
const PAGE_BYTES: usize = 1 << 20;

struct History(Mutex<Store>);

impl History {
    fn store(&self) -> MutexGuard<'_, Store> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn failed(error: vstack_core::Error) -> fdo::Error {
    eprintln!("database: {error}");
    fdo::Error::Failed(format!("database: {error}"))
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
        self.store().add(&vstack_core::Item { id, text, pinned, formats }).map_err(failed)
    }

    fn touch(&self, id: &str) -> fdo::Result<()> {
        self.store().touch(id).map_err(failed)
    }

    fn remove(&self, id: &str) -> fdo::Result<()> {
        self.store().remove(id).map_err(failed)
    }

    fn set_pinned(&self, id: &str, pinned: bool) -> fdo::Result<()> {
        self.store().set_pinned(id, pinned).map_err(failed)
    }

    fn clear(&self) -> fdo::Result<()> {
        self.store().clear().map_err(failed)
    }

    /// Newest first. May return fewer than `limit`: ask again from there until nothing comes back.
    fn recent(&self, offset: u32, limit: u32) -> fdo::Result<Vec<Item>> {
        let items = self.store().recent(offset, limit, PAGE_BYTES).map_err(failed)?;
        Ok(items.into_iter().map(to_ipc).collect())
    }

    /// One item, or none.
    fn get(&self, id: &str) -> fdo::Result<Vec<Item>> {
        Ok(self.store().get(id).map_err(failed)?.into_iter().map(to_ipc).collect())
    }

    fn search(&self, query: &str, limit: u32) -> fdo::Result<Vec<Match>> {
        let found = self.store().search(query, limit).map_err(failed)?;
        Ok(found
            .into_iter()
            .map(|m| Match { id: m.id, preview: m.preview, pinned: m.pinned, mimes: m.mimes })
            .collect())
    }
}

/// The database file, readable by this user only. SQLite gives its journal the same permissions.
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
    OpenOptions::new().append(true).create(true).mode(0o600).open(&file)?;
    fs::set_permissions(&file, Permissions::from_mode(0o600))?;
    Ok(file)
}

fn main() -> Result<(), Box<dyn Error>> {
    let store = Store::open(&database()?)?;
    zbus::block_on(async {
        let connection = connection::Builder::session()
            .name(APP_ID)
            .serve_at(OBJECT_PATH, History(Mutex::new(store)))
            .build()
            .await?;
        connection.closed().await;
        Ok(())
    })
}
