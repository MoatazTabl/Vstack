//! The daemon with the full history, and other programs on the session bus. In threads of their own, so the
//! popup never waits for them.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use vstack_ipc::{APP_ID, BUILD, Item, Match, OBJECT_PATH};
use zbus::{Connection, Variant, fdo, proxy};
use zbus::{Fd, OwnedFd, OwnedObjectPath};

use crate::clipboard::Copied;
use crate::files::Known;
use crate::large::{self, Files};
use crate::queue::{Change, Lasting, Queue, RETRY_REFUSED};
use crate::{Mailbox, apps, shortcut, state, tray};

/// Kept in memory, for the popup.
pub const MAX_ITEMS: usize = 200;
/// How many older ones to load at once.
const OLDER: u32 = 200;
const SEARCH_LIMIT: u32 = 50;
/// How long to wait for a daemon that is down: at first, and at most.
const RETRY: Duration = Duration::from_secs(1);
const MAX_RETRY: Duration = Duration::from_secs(30);
/// When to tell that it is down. A restart takes less.
const TELL: Duration = Duration::from_secs(4);
/// How long a new daemon may need to start.
const RESTART: Duration = Duration::from_secs(5);

/// Handled in order, so a search never finds what was removed before.
pub enum Request {
    Change(Change),
    /// Skipped if a later search has a higher number by then.
    Search(u64, String),
    Get(String),
    /// The items after this one.
    Older(String),
    /// The limits, and how much is used.
    Limits(Showing),
    SetLimits(Limits),
    HideSecrets(bool),
    /// Replace the daemon, and then us if we are the older one.
    Restart,
}

/// How many items are kept, for how many days (0 is forever), and how many megabytes.
pub type Limits = (u32, u32, u32);

/// What to do once the limits are known.
#[derive(Clone, Debug)]
pub enum Showing {
    /// Open the settings. The token lets them come to the front.
    Open(String),
    /// Correct them if they are open.
    Update,
}

pub enum News {
    /// Something was copied, probably in this app.
    Copied(Copied),
    /// The window that was pasted into is gone, or did not get the focus back.
    NotPasted,
    /// Where items were copied from, and when they were last used. Sent before the items themselves.
    Origins(Vec<Origin>),
    /// The latest items, newest first, and after this many of them the other pinned ones. Sent at the start
    /// and after a clear, when older ones move up.
    Recent(Vec<Item>, usize),
    /// The items after the one with this id. Of their contents only the types.
    Older(String, Vec<Item>),
    /// The limits, how many items and bytes there are, and whether passwords and keys are hidden. Nothing
    /// if the daemon can't tell.
    Limits(Showing, Option<(Limits, (u32, u64), bool)>),
    /// The ids of all items that look like passwords and keys.
    Secrets(Secrets),
    /// Something was picked in the menu of the system tray. The token lets a window come to the front.
    Tray(tray::Picked, String),
    /// Matches for the search with this number, without formats.
    Found(u64, Vec<Found>),
    /// The item with this id, if it could be loaded.
    Loaded(String, Option<(Item, Files)>),
    /// The first id now has the contents that the second one had. That one is gone.
    Replaces(String, String),
    /// What is at the paths of copied files.
    Looked(Known),
    /// The history starts empty, because its file was damaged. That file is kept here.
    Damaged(String),
    /// An added item turned out to be pinned already.
    Pinned(String),
    /// The daemon removed these: they were over a limit, or passwords and keys.
    Expired(Vec<String>),
    /// Whether the daemon is from another version than we are. One of us is still running from before an update.
    Outdated(bool),
    /// The shortcut was pressed.
    Open,
    /// The shortcut, and what became of the wish to change it.
    Shortcut(shortcut::Shortcut),
    /// The ids of the apps that have a window.
    Running(Vec<String>),
    /// The apps that can be picked in the settings.
    Apps(Vec<apps::App>),
    /// Where the mouse is on the whole desktop. See `pointer.rs`.
    Pointer(f64, f64),
    /// The offer with this number was pasted.
    Pasted(u64),
    /// Something else is on the clipboard now, instead of the offer with this number.
    Replaced(u64),
    /// KDE's own clipboard went away. When it is back, it puts its latest copy back.
    KlipperGone,
}

/// A match. The text of the item is only the part to show, and `marks` is what matched in it: the
/// first character and the one after the last.
pub struct Found {
    pub item: Item,
    pub marks: Vec<(u32, u32)>,
    pub mimes: Vec<String>,
}

/// The ids of what is a password or key and deleted soon, and of what only looks like one.
pub type Secrets = (HashSet<String>, HashSet<String>);

/// The id, the name of the app, and seconds since 1970.
pub type Origin = (String, String, i64);

#[proxy(interface = "io.github.MoatazTabl.Vstack1")]
trait History {
    fn add(&self, id: &str, text: &str, pinned: bool, formats: &[(String, Vec<u8>)]) -> zbus::Result<bool>;
    fn add_large(
        &self,
        id: &str,
        text: &str,
        pinned: bool,
        formats: &[(String, Vec<u8>)],
        large: &[(&str, Fd<'_>)],
    ) -> zbus::Result<(bool, String)>;
    fn open_large(&self, id: &str) -> zbus::Result<Vec<(String, OwnedFd)>>;
    fn touch(&self, id: &str) -> zbus::Result<()>;
    fn remove(&self, id: &str) -> zbus::Result<()>;
    fn restore(&self, id: &str) -> zbus::Result<()>;
    fn set_pinned(&self, id: &str, pinned: bool) -> zbus::Result<()>;
    fn set_app(&self, id: &str, app: &str, source: &str) -> zbus::Result<()>;
    fn set_secret(&self, id: &str, secret: bool) -> zbus::Result<()>;
    fn origins(&self, ids: &[&str]) -> zbus::Result<Vec<Origin>>;
    fn clear(&self) -> zbus::Result<()>;
    fn restore_cleared(&self) -> zbus::Result<()>;
    fn recent(&self, offset: u32, limit: u32) -> zbus::Result<Vec<Item>>;
    fn pinned(&self, offset: u32, limit: u32) -> zbus::Result<Vec<Item>>;
    fn get(&self, id: &str) -> zbus::Result<Vec<Item>>;
    fn older(&self, id: &str, limit: u32) -> zbus::Result<Vec<Item>>;
    fn limits(&self) -> zbus::Result<Limits>;
    fn set_limits(&self, items: u32, days: u32, megabytes: u32) -> zbus::Result<()>;
    fn usage(&self) -> zbus::Result<(u32, u64)>;
    fn search(&self, query: &str, limit: u32) -> zbus::Result<Vec<Match>>;
    fn secrets(&self) -> zbus::Result<Secrets>;
    #[zbus(property(emits_changed_signal = "false"))]
    fn hide_secrets(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn set_hide_secrets(&self, hide: bool) -> zbus::Result<()>;
    #[zbus(signal)]
    fn expired(&self, ids: Vec<String>) -> zbus::Result<()>;
    // Asked for after every change instead: the daemon only finds damage while it does something.
    #[zbus(property(emits_changed_signal = "false"))]
    fn build(&self) -> zbus::Result<String>;
    #[zbus(property(emits_changed_signal = "false"))]
    fn damaged_file(&self) -> zbus::Result<String>;
}

/// Starts and stops the programs of the session.
#[proxy(
    interface = "org.freedesktop.systemd1.Manager",
    default_service = "org.freedesktop.systemd1",
    default_path = "/org/freedesktop/systemd1"
)]
trait Systemd {
    /// Read the files of all units again. An update may have changed ours.
    fn reload(&self) -> zbus::Result<()>;
    fn restart_unit(&self, name: &str, mode: &str) -> zbus::Result<OwnedObjectPath>;
}

pub fn start(requests: Receiver<Request>, latest_search: Arc<AtomicU64>, news: Mailbox) {
    let (klipper, expired) = (news.clone(), news.clone());
    thread::spawn(move || {
        if let Err(error) = zbus::block_on(watch_expired(expired)) {
            eprintln!("vstack-kde: removed copies stay in the list until the next login: {error}");
        }
    });
    thread::spawn(move || {
        if let Err(error) = zbus::block_on(watch_klipper(klipper)) {
            eprintln!("vstack-kde: a restart of Plasma won't be noticed: {error}");
        }
    });
    thread::spawn(move || {
        if let Err(error) = zbus::block_on(sync(requests, &latest_search, &news)) {
            eprintln!("vstack-kde: no saved history: {error}");
            notify("The history can't be saved. Log out and back in to try again.");
        }
    });
}

/// Show a notification.
pub fn notify(text: impl Into<String>) {
    let text = text.into();
    thread::spawn(move || {
        let (actions, hints): (&[&str], HashMap<&str, Variant>) = (&[], HashMap::new());
        let body =
            ("Vstack", 0u32, "io.github.MoatazTabl.Vstack", "Vstack", text.as_str(), actions, hints, -1i32);
        let sent = zbus::block_on(async {
            let (name, path) = ("org.freedesktop.Notifications", "/org/freedesktop/Notifications");
            Connection::session().await?.call_method(Some(name), path, Some(name), "Notify", &body).await
        });
        if sent.is_err() {
            eprintln!("vstack-kde: {text}");
        }
    });
}

/// Open a web page in the user's browser. The desktop starts it: what we start ourselves would have no
/// network, like us.
pub fn open_link(address: String, token: String) {
    thread::spawn(move || {
        let options = HashMap::from([("activation_token", Variant::from(token.as_str()))]);
        let opened = zbus::block_on(async {
            let (name, path) = ("org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop");
            let interface = "org.freedesktop.portal.OpenURI";
            let body = ("", address.as_str(), options);
            Connection::session()
                .await?
                .call_method(Some(name), path, Some(interface), "OpenURI", &body)
                .await
        });
        if let Err(error) = opened {
            eprintln!("vstack-kde: a link can't be opened: {error}");
            notify("That link could not be opened.");
        }
    });
}

async fn watch_expired(news: Mailbox) -> zbus::Result<()> {
    let bus = Connection::session().await?;
    let history = HistoryProxy::builder(&bus).destination(APP_ID).path(OBJECT_PATH).build().await?;
    let mut signals = history.receive_expired().await?;
    while let Some(signal) = signals.next().await {
        if let Ok(args) = signal.args() {
            news.send(News::Expired(args.ids));
        }
    }
    Ok(())
}

async fn watch_klipper(news: Mailbox) -> zbus::Result<()> {
    let bus = Connection::session().await?;
    let names = fdo::DBusProxy::new(&bus).await?;
    let mut changes = names.receive_name_owner_changed_with_args(&[(0, "org.kde.klipper")]).await?;
    while let Some(change) = changes.next().await {
        if change.args().is_ok_and(|args| args.old_owner.is_some()) {
            news.send(News::KlipperGone);
        }
    }
    Ok(())
}

/// An item with all its contents.
async fn load(history: &HistoryProxy<'_>, id: &str) -> zbus::Result<Option<(Item, Files)>> {
    let Some(item) = history.get(id).await?.pop() else { return Ok(None) };
    let large = if item.large.is_empty() { Vec::new() } else { history.open_large(id).await? };
    let files = large.into_iter().map(|(mime, file)| (mime, Arc::new(file_of(file))));
    Ok(Some((item, files.collect())))
}

fn file_of(file: OwnedFd) -> File {
    std::os::fd::OwnedFd::from(file).into()
}

/// The image of an item and its type, from the daemon.
pub fn image(id: &str) -> Option<(String, File)> {
    static BUS: OnceLock<Connection> = OnceLock::new();
    let opened = zbus::block_on(async {
        let bus = match BUS.get() {
            Some(bus) => bus,
            None => {
                let bus = Connection::session().await?;
                BUS.get_or_init(|| bus)
            }
        };
        HistoryProxy::builder(bus).destination(APP_ID).path(OBJECT_PATH).build().await?.open_large(id).await
    });
    let files =
        opened.inspect_err(|error| eprintln!("vstack-kde: an image can't be loaded: {error}")).ok()?;
    files.into_iter().find(|(mime, _)| large::is_image(mime)).map(|(mime, file)| (mime, file_of(file)))
}

async fn sync(requests: Receiver<Request>, latest_search: &AtomicU64, news: &Mailbox) -> zbus::Result<()> {
    let bus = Connection::session().await?;
    let history = HistoryProxy::builder(&bus).destination(APP_ID).path(OBJECT_PATH).build().await?;
    let queue = Queue::open(state::file("pending.json"));
    let mut daemon = Daemon {
        bus: &bus,
        history,
        news,
        queue,
        stale: true,
        damaged: String::new(),
        delay: RETRY,
        down: None,
        told: false,
        outdated: false,
    };
    daemon.flush().await;
    loop {
        let request = if daemon.queue.is_empty() && !daemon.stale {
            requests.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            requests.recv_timeout(daemon.delay)
        };
        match request {
            Ok(Request::Search(number, query)) => {
                // Skipped if more was typed since.
                if number == latest_search.load(Ordering::Relaxed) {
                    daemon.search(number, &query).await;
                }
            }
            Ok(Request::Get(id)) => {
                let item = load(&daemon.history, &id).await.ok().flatten();
                news.send(News::Loaded(id, item));
            }
            Ok(Request::Older(id)) => daemon.older(id).await,
            Ok(Request::Limits(showing)) => daemon.limits(showing).await,
            Ok(Request::SetLimits((items, days, megabytes))) => {
                if let Err(error) = daemon.history.set_limits(items, days, megabytes).await {
                    eprintln!("vstack-kde: {error}");
                    notify("The setting could not be saved.");
                }
                daemon.limits(Showing::Update).await;
            }
            Ok(Request::HideSecrets(hide)) => {
                if let Err(error) = daemon.history.set_hide_secrets(hide).await {
                    eprintln!("vstack-kde: {error}");
                    notify("The setting could not be saved.");
                }
                daemon.secrets().await;
                daemon.limits(Showing::Update).await;
            }
            Ok(Request::Restart) => daemon.restart().await,
            Ok(Request::Change(change)) => {
                daemon.queue.push(change);
                daemon.queue.save(); // before it is sent, because that may take until after a logout
                daemon.flush().await;
            }
            Err(RecvTimeoutError::Timeout) => daemon.flush().await,
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}

struct Daemon<'a> {
    bus: &'a Connection,
    history: HistoryProxy<'a>,
    news: &'a Mailbox,
    queue: Queue,
    /// Whether the popup still needs the latest items.
    stale: bool,
    /// The last damaged file we heard of.
    damaged: String,
    /// When to try again if something is left.
    delay: Duration,
    /// Since when the daemon can't be reached.
    down: Option<Instant>,
    /// Whether a notice was shown since everything was saved.
    told: bool,
    /// Whether it is from another version than we are.
    outdated: bool,
}

impl Daemon<'_> {
    /// Send what can be sent, and load the latest items if the popup needs them.
    async fn flush(&mut self) {
        let result = self.try_flush().await;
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
                if down >= TELL {
                    self.tell("The history can't be reached. Vstack will keep trying.", &error);
                }
            }
        }
    }

    /// Fails if the daemon can't be reached.
    async fn try_flush(&mut self) -> zbus::Result<()> {
        self.check_build().await?;
        let mut sent = false;
        while let Some((index, change)) = self.queue.next(Instant::now()) {
            sent = true;
            match apply(&self.history, change).await {
                Ok((pinned, before)) => {
                    self.stale |= change.is_clear(); // older pinned items move up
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
                Err(error) if is_refusal(&error) => {
                    self.queue.refused(index, Instant::now());
                    self.tell("Some changes could not be saved. Vstack will keep trying.", &error);
                }
                Err(error) => return Err(error),
            }
        }
        if sent || self.stale {
            self.secrets().await;
        }
        if self.stale {
            let (items, count) = self.recent().await?;
            self.origins(&items).await;
            let apart: HashSet<String> = items[count..].iter().map(|item| item.id.clone()).collect();
            let items = self.queue.apply(items);
            let count = items.iter().position(|item| apart.contains(&item.id)).unwrap_or(items.len());
            self.news.send(News::Recent(items, count));
            self.stale = false;
            sent = true;
        }
        if sent { self.check_damage().await } else { Ok(()) }
    }

    /// After an update one of us may still be the old one. Not everything works then.
    async fn check_build(&mut self) -> zbus::Result<()> {
        let build = match self.history.build().await {
            Ok(build) => build,
            // The first versions can't tell.
            Err(error) if is_unknown(&error) => String::new(),
            Err(error) => return Err(error),
        };
        let outdated = build != BUILD;
        if outdated != self.outdated {
            self.outdated = outdated;
            self.news.send(News::Outdated(outdated));
            if outdated {
                eprintln!("vstack-kde: this is {BUILD}, but the daemon is '{build}'");
                notify(
                    "Vstack was updated, but a part of the old version is still running. Open Vstack and press Restart.",
                );
            }
        }
        Ok(())
    }

    /// Replace the daemon with the installed one. If that isn't what we expect either, we are the old one.
    async fn restart(&mut self) {
        self.flush().await; // whatever the old one still takes
        let result = async {
            let names = fdo::DBusProxy::new(self.bus).await?;
            let before = names.get_name_owner(APP_ID.try_into()?).await.ok();
            let systemd = SystemdProxy::new(self.bus).await?;
            systemd.reload().await?;
            systemd.restart_unit("vstack-daemon.service", "replace").await?;
            let start = Instant::now();
            while start.elapsed() < RESTART {
                thread::sleep(Duration::from_millis(50));
                let now = names.get_name_owner(APP_ID.try_into()?).await.ok();
                if now.is_some() && now != before {
                    break;
                }
            }
            self.stale = true;
            self.flush().await;
            if self.outdated {
                systemd.restart_unit("vstack-kde.service", "replace").await?;
            }
            Ok::<_, zbus::Error>(())
        };
        if let Err(error) = result.await {
            eprintln!("vstack-kde: the restart failed: {error}");
            notify("Vstack could not restart itself. Log out and back in instead.");
            self.news.send(News::Outdated(self.outdated));
        }
    }

    /// The latest items, and after this many of them all other pinned ones.
    async fn recent(&self) -> zbus::Result<(Vec<Item>, usize)> {
        let mut items = Vec::new();
        while items.len() < MAX_ITEMS {
            let page = self.history.recent(items.len() as u32, (MAX_ITEMS - items.len()) as u32).await?;
            if page.is_empty() {
                break;
            }
            items.extend(page);
        }
        let known: HashSet<String> = items.iter().map(|item| item.id.clone()).collect();
        let (count, mut offset) = (items.len(), 0);
        loop {
            let page = self.history.pinned(offset, MAX_ITEMS as u32).await?;
            if page.is_empty() {
                return Ok((items, count));
            }
            offset += page.len() as u32;
            // They are older than the rest.
            items.extend(page.into_iter().filter(|item| !known.contains(&item.id)));
        }
    }

    async fn older(&mut self, id: String) {
        self.flush().await; // or it would find what was removed before
        let items = match self.history.older(&id, OLDER).await {
            Ok(items) => items,
            Err(error) => {
                eprintln!("vstack-kde: older copies can't be loaded: {error}");
                Vec::new()
            }
        };
        self.origins(&items).await;
        self.news.send(News::Older(id, self.queue.apply(items)));
        let _ = self.check_damage().await;
    }

    async fn limits(&self, showing: Showing) {
        let limits = async {
            let hides = self.history.hide_secrets().await?;
            Ok::<_, zbus::Error>((self.history.limits().await?, self.history.usage().await?, hides))
        };
        let limits =
            limits.await.inspect_err(|error| eprintln!("vstack-kde: the limits are not known: {error}"));
        self.news.send(News::Limits(showing, limits.ok()));
    }

    async fn search(&mut self, number: u64, query: &str) {
        self.flush().await; // or it would find what was removed before
        let found = match self.history.search(query, SEARCH_LIMIT).await {
            Ok(found) => found,
            Err(error) => return eprintln!("vstack-kde: only recent copies were searched: {error}"),
        };
        let mut rest = HashMap::new();
        let found = found.into_iter().map(|Match { id, preview, marks, pinned, mimes }| {
            rest.insert(id.clone(), (marks, mimes));
            Item { id, text: preview, pinned, formats: Vec::new(), large: Vec::new() }
        });
        let found: Vec<Item> = found.collect();
        self.origins(&found).await;
        // Not the copies that only wait here.
        let found = self.queue.apply(found).into_iter().filter_map(|item| {
            let (marks, mimes) = rest.remove(&item.id)?;
            Some(Found { item, marks, mimes })
        });
        self.news.send(News::Found(number, found.collect()));
        let _ = self.check_damage().await;
    }

    async fn secrets(&self) {
        match self.history.secrets().await {
            Ok(secrets) => self.news.send(News::Secrets(secrets)),
            Err(error) => eprintln!("vstack-kde: passwords and keys may be visible: {error}"),
        }
    }

    /// The list also works without them.
    async fn origins(&self, items: &[Item]) {
        let ids: Vec<&str> = items.iter().map(|item| item.id.as_str()).collect();
        match self.history.origins(&ids).await {
            Ok(origins) => self.news.send(News::Origins(origins)),
            Err(error) => eprintln!("vstack-kde: apps and times are missing: {error}"),
        }
    }

    async fn check_damage(&mut self) -> zbus::Result<()> {
        let path = self.history.damaged_file().await?;
        if path != self.damaged {
            self.damaged = path.clone();
            if !path.is_empty() {
                self.news.send(News::Damaged(path));
            }
        }
        Ok(())
    }

    /// Once until everything is saved, not once per change.
    fn tell(&mut self, text: &str, error: &zbus::Error) {
        if !self.told {
            self.told = true;
            eprintln!("vstack-kde: {error}");
            if !self.outdated {
                notify(text); // otherwise the user already knows why
            }
        }
    }
}

/// Whether the daemon itself said no. Other errors mean that it isn't there.
fn is_refusal(error: &zbus::Error) -> bool {
    let zbus::Error::FDO(error) = error else { return false };
    matches!(**error, fdo::Error::Failed(_) | fdo::Error::InvalidArgs(_))
}

/// Whether the daemon doesn't know what it was asked for.
fn is_unknown(error: &zbus::Error) -> bool {
    use fdo::Error::{InvalidArgs, UnknownInterface, UnknownMethod, UnknownProperty};
    let zbus::Error::FDO(error) = error else { return false };
    matches!(**error, UnknownProperty(_) | UnknownMethod(_) | UnknownInterface(_) | InvalidArgs(_))
}

/// Returns whether an added item is pinned: an identical older one may have been. If that had large
/// contents, its id comes second.
async fn apply(history: &HistoryProxy<'_>, change: &Change) -> zbus::Result<(bool, String)> {
    match change {
        Change::Add(item, files) if files.is_empty() => {
            let pinned = history.add(&item.id, &item.text, item.pinned, &item.formats).await?;
            return Ok((pinned, String::new()));
        }
        Change::Add(item, files) => {
            let files: Vec<_> = files.iter().map(|(mime, file)| (mime.as_str(), Fd::from(&**file))).collect();
            return history.add_large(&item.id, &item.text, item.pinned, &item.formats, &files).await;
        }
        Change::Touch(id) => history.touch(id).await?,
        Change::App { id, app, source } => history.set_app(id, app, source).await?,
        Change::Lasting(Lasting::Secret { id, secret }) => history.set_secret(id, *secret).await?,
        Change::Lasting(Lasting::Remove { id }) => history.remove(id).await?,
        Change::Lasting(Lasting::Pin { id, pinned }) => history.set_pinned(id, *pinned).await?,
        Change::Lasting(Lasting::Clear) => history.clear().await?,
        Change::Lasting(Lasting::Restore { id }) => history.restore(id).await?,
        Change::Lasting(Lasting::Unclear) => history.restore_cleared().await?,
    }
    Ok((false, String::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_daemon_itself_refuses() {
        let error = |error| zbus::Error::FDO(Box::new(error));
        assert!(is_refusal(&error(fdo::Error::Failed("database: disk is full".into()))));
        assert!(!is_refusal(&error(fdo::Error::ServiceUnknown("not activatable".into()))));
        assert!(!is_refusal(&error(fdo::Error::NoReply("crashed".into()))));
        assert!(is_unknown(&error(fdo::Error::UnknownProperty("Build".into()))));
        assert!(!is_unknown(&error(fdo::Error::NoReply("crashed".into()))));
    }
}
