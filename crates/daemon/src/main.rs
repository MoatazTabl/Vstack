//! Serves the clipboard history on the session bus. What it does with it is in `vstack-service`.

use std::error::Error;
use std::fs::File;
use std::os::fd::OwnedFd;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::thread;

use vstack_ipc::{APP_ID, BUILD, Item, Match, NEWER, OBJECT_PATH};
use vstack_service::{Event, Picked, Service, Tab};
use zbus::OwnedFd as Fd;
use zbus::object_server::{InterfaceRef, SignalEmitter};
use zbus::{connection, fdo, interface};

struct History(Arc<Service>);

fn to_fdo(error: vstack_service::Error) -> fdo::Error {
    match error {
        vstack_service::Error::Invalid(reason) => fdo::Error::InvalidArgs(reason),
        vstack_service::Error::Failed(reason) => fdo::Error::Failed(reason),
        // Clients know it by this name.
        vstack_service::Error::Newer => fdo::Error::NotSupported(NEWER.into()),
    }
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
        self.0.add(id, text, pinned, formats).map_err(to_fdo)
    }

    /// The same for an item with large contents, as files that can be read from the start. Also returns
    /// the id that the same contents had until now, or nothing if they are new.
    fn add_large(
        &self,
        id: String,
        text: String,
        pinned: bool,
        formats: Vec<(String, Vec<u8>)>,
        large: Vec<(String, Fd)>,
    ) -> fdo::Result<(bool, String)> {
        let files = large.into_iter().map(|(mime, file)| (mime, File::from(OwnedFd::from(file)))).collect();
        self.0.add_large(id, text, pinned, formats, files).map_err(to_fdo)
    }

    /// The large contents of an item, as files to read. Nothing if it is gone.
    fn open_large(&self, id: &str) -> fdo::Result<Vec<(String, Fd)>> {
        let files = self.0.open_large(id).map_err(to_fdo)?;
        Ok(files.into_iter().map(|(mime, file)| (mime, OwnedFd::from(file).into())).collect())
    }

    /// The small picture of an image. Empty if there is none.
    fn thumbnail(&self, id: &str) -> fdo::Result<Vec<u8>> {
        Ok(self.0.thumbnail(id).map_err(to_fdo)?.unwrap_or_default())
    }

    /// Keep one, so that the list doesn't have to read the image again.
    fn keep_thumbnail(&self, id: &str, picture: Vec<u8>) -> fdo::Result<()> {
        self.0.keep_thumbnail(id, &picture).map_err(to_fdo)
    }

    fn touch(&self, id: &str) -> fdo::Result<()> {
        self.0.touch(id).map_err(to_fdo)
    }

    /// The same because it was pasted, at this time in seconds since 1970.
    fn pasted(&self, id: &str, at: i64) -> fdo::Result<()> {
        self.0.pasted(id, at).map_err(to_fdo)
    }

    /// Its contents are wiped after a few seconds. Until then, `restore` brings it back.
    fn remove(&self, id: &str) -> fdo::Result<()> {
        self.0.remove(id).map_err(to_fdo)
    }

    /// Undo `remove`. Too late is no error.
    fn restore(&self, id: &str) -> fdo::Result<()> {
        self.0.restore(id).map_err(to_fdo)
    }

    fn set_pinned(&self, id: &str, pinned: bool) -> fdo::Result<()> {
        self.0.set_pinned(id, pinned).map_err(to_fdo)
    }

    /// Remember the name of the app that an item was copied from, unless it is empty. `source` is its id, or
    /// several. What comes from a password manager is a password.
    fn set_app(&self, id: &str, app: &str, source: &str) -> fdo::Result<()> {
        self.0.set_app(id, app, source).map_err(to_fdo)
    }

    /// The user says whether this is a password or key.
    fn set_secret(&self, id: &str, secret: bool) -> fdo::Result<()> {
        self.0.set_secret(id, secret).map_err(to_fdo)
    }

    /// The id, the app, and when it was last used in seconds since 1970. Unknown ids are left out.
    fn origins(&self, ids: Vec<String>) -> fdo::Result<Vec<(String, String, i64)>> {
        self.0.origins(ids).map_err(to_fdo)
    }

    /// Remove everything that isn't pinned.
    fn clear(&self) -> fdo::Result<()> {
        self.0.clear().map_err(to_fdo)
    }

    /// The same with a number, above 0. It tells `restore_clear` which one to undo.
    fn clear_as(&self, number: i64) -> fdo::Result<()> {
        self.0.clear_as(number).map_err(to_fdo)
    }

    /// Undo the `clear_as` with this number. Too late is no error.
    fn restore_clear(&self, number: i64) -> fdo::Result<()> {
        self.0.restore_clear(number).map_err(to_fdo)
    }

    /// Undo the last `clear`. Too late is no error.
    fn restore_cleared(&self) -> fdo::Result<()> {
        self.0.restore_cleared().map_err(to_fdo)
    }

    /// Newest first. May return fewer than `limit`: ask again from there until nothing comes back.
    fn recent(&self, offset: u32, limit: u32) -> fdo::Result<Vec<Item>> {
        self.0.recent(offset, limit).map_err(to_fdo)
    }

    /// Like `recent`, but only the pinned items.
    fn pinned(&self, offset: u32, limit: u32) -> fdo::Result<Vec<Item>> {
        self.0.pinned(offset, limit).map_err(to_fdo)
    }

    /// The items after this one, newest first, to look through. The contents are left out: only their
    /// types are there, and the start of long texts. `get` returns the rest.
    fn older(&self, id: &str, limit: u32) -> fdo::Result<Vec<Item>> {
        self.0.older(id, limit).map_err(to_fdo)
    }

    /// How many items are kept, for how many days (0 is forever), and how many megabytes.
    fn limits(&self) -> Picked {
        self.0.limits()
    }

    /// What is over the new limits is removed after a minute.
    fn set_limits(&self, items: u32, days: u32, megabytes: u32) -> fdo::Result<()> {
        self.0.set_limits(items, days, megabytes).map_err(to_fdo)
    }

    /// How many items there are, and how many bytes they need on the disk.
    fn usage(&self) -> fdo::Result<(u32, u64)> {
        self.0.usage().map_err(to_fdo)
    }

    /// The ids of what shouldn't be shown: passwords and keys, which are deleted a minute after their last use
    /// unless they are pinned, and what only looks like one, which is kept.
    fn secrets(&self) -> fdo::Result<(Vec<String>, Vec<String>)> {
        self.0.secrets().map_err(to_fdo)
    }

    /// Whether to look for those at all.
    #[zbus(property)]
    fn hide_secrets(&self) -> bool {
        self.0.hide_secrets()
    }

    #[zbus(property)]
    fn set_hide_secrets(&self, hide: bool) -> fdo::Result<()> {
        self.0.set_hide_secrets(hide).map_err(to_fdo)
    }

    /// Whether codes to log in once are hidden too, and deleted after five minutes.
    #[zbus(property)]
    fn hide_codes(&self) -> bool {
        self.0.hide_codes()
    }

    #[zbus(property)]
    fn set_hide_codes(&self, hide: bool) -> fdo::Result<()> {
        self.0.set_hide_codes(hide).map_err(to_fdo)
    }

    /// One item, or none.
    fn get(&self, id: &str) -> fdo::Result<Vec<Item>> {
        self.0.get(id).map_err(to_fdo)
    }

    fn search(&self, query: &str, limit: u32) -> fdo::Result<Vec<Match>> {
        self.0.search(query, limit).map_err(to_fdo)
    }

    /// The same, but only for what this tab shows: `all`, `text`, `code`, `links`, `images`, `files` or `pinned`.
    /// Also returns what each match is: `text`, `code`, `link`, `color`, `image` or `files`, and how well it
    /// matches: 0 for the whole query, 1 for all of its words, 2 for the other keyboard layout, 3 for an app or
    /// a day, 4 for similar words and 5 for first letters.
    fn find(&self, query: &str, tab: &str, limit: u32) -> fdo::Result<Vec<(Match, String, u8)>> {
        let tab = Tab::named(tab).ok_or_else(|| fdo::Error::InvalidArgs("there is no such tab".into()))?;
        self.0.find(query, tab, limit).map_err(to_fdo)
    }

    /// Do at once what would have been done later, before this is stopped while the user goes on: wipe what was
    /// removed, and delete passwords and codes that aren't pinned.
    fn close(&self) -> fdo::Result<()> {
        self.0.close().map_err(to_fdo)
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
        self.0.damaged_file()
    }
}

/// Tell the clients what happened, one after the other.
fn announce(history: &InterfaceRef<History>, events: &Receiver<Event>) {
    for event in events {
        let told = zbus::block_on(async {
            match event {
                Event::Damaged => history.get().await.damaged_file_changed(history.signal_emitter()).await,
                Event::Expired(ids) => History::expired(history.signal_emitter(), ids).await,
            }
        });
        if let Err(error) = told {
            eprintln!("the popup was not told what changed: {error}");
        }
    }
}

/// Where the database is. Large contents are in a folder in there.
fn folder() -> Result<PathBuf, Box<dyn Error>> {
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| Some(std::env::home_dir()?.join(".local/share")))
        .ok_or("no home folder")?;
    Ok(data.join("vstack"))
}

fn main() -> Result<(), Box<dyn Error>> {
    let (tell, events) = channel();
    let service = Service::start(&folder()?, move |event| {
        let _ = tell.send(event); // nobody listens while quitting
    })
    .map_err(to_fdo)?;
    zbus::block_on(async {
        let connection = connection::Builder::session()
            .name(APP_ID)
            .serve_at(OBJECT_PATH, History(service))
            .build()
            .await?;
        let history = connection.object_server().interface::<_, History>(OBJECT_PATH).await?;
        thread::spawn(move || announce(&history, &events));
        connection.closed().await;
        Ok(())
    })
}
