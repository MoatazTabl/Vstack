//! The daemon with the full history, and KDE's global shortcuts. Both live on the session bus, in
//! threads of their own, so the popup never waits for them.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::thread;
use std::time::Duration;

use futures_util::StreamExt;
use smithay_client_toolkit::reexports::calloop::channel::Sender;
use vstack_ipc::{APP_ID, Item, Match, OBJECT_PATH};

use zbus::{Connection, Variant, fdo, proxy};

/// Kept in memory, for the popup.
pub const MAX_ITEMS: usize = 200;
const SEARCH_LIMIT: u32 = 50;
const RETRY: Duration = Duration::from_secs(1);
/// Meta+Shift+V, the way Qt writes it. With an Arabic layout the same keys give Meta+{.
const SHORTCUTS: [i32; 2] = [0x1000_0000 | 0x0200_0000 | 'V' as i32, 0x1000_0000 | '{' as i32];
const ACTION: [&str; 4] = ["vstack", "open", "Vstack", "Open clipboard history"];
const IS_DEFAULT: u32 = 8;
const SET_PRESENT: u32 = 2;

/// What the daemon has to do to the full history.
pub enum Change {
    Add(Item),
    Touch(String),
    Remove(String),
    Pin(String, bool),
    Clear,
}

/// Handled in order, so a search never finds what was removed before.
pub enum Request {
    Change(Change),
    /// Skipped if a later search has a higher number by then.
    Search(u64, String),
    Get(String),
}

pub enum News {
    /// The latest items, newest first. Sent at the start and after a clear, when older ones move up.
    Recent(Vec<Item>),
    /// Matches for the search with this number, without formats.
    Found(u64, Vec<Item>),
    /// The requested item, if it could be loaded.
    Loaded(Option<Item>),
    /// An added item turned out to be pinned already.
    Pinned(String),
    /// The shortcut was pressed.
    Open,
}

#[proxy(interface = "io.github.MoatazTabl.Vstack1")]
trait History {
    fn add(&self, id: &str, text: &str, pinned: bool, formats: &[(String, Vec<u8>)]) -> zbus::Result<bool>;
    fn touch(&self, id: &str) -> zbus::Result<()>;
    fn remove(&self, id: &str) -> zbus::Result<()>;
    fn set_pinned(&self, id: &str, pinned: bool) -> zbus::Result<()>;
    fn clear(&self) -> zbus::Result<()>;
    fn recent(&self, offset: u32, limit: u32) -> zbus::Result<Vec<Item>>;
    fn get(&self, id: &str) -> zbus::Result<Vec<Item>>;
    fn search(&self, query: &str, limit: u32) -> zbus::Result<Vec<Match>>;
}

type Keys = Vec<(Vec<i32>,)>;

#[proxy(
    interface = "org.kde.KGlobalAccel",
    default_service = "org.kde.kglobalaccel",
    default_path = "/kglobalaccel"
)]
trait Shortcuts {
    #[zbus(name = "doRegister")]
    fn register(&self, action: &[&str]) -> zbus::Result<()>;
    #[zbus(name = "setShortcutKeys")]
    fn set_keys(&self, action: &[&str], keys: &Keys, flags: u32) -> zbus::Result<Keys>;
}

#[proxy(
    interface = "org.kde.kglobalaccel.Component",
    default_service = "org.kde.kglobalaccel",
    default_path = "/component/vstack"
)]
trait Component {
    #[zbus(signal, name = "globalShortcutPressed")]
    fn pressed(&self, component: &str, action: &str, time: i64) -> zbus::Result<()>;
}

pub fn start(requests: Receiver<Request>, latest_search: Arc<AtomicU64>, news: Sender<News>) {
    let shortcut = news.clone();
    thread::spawn(move || {
        if let Err(error) = zbus::block_on(watch_shortcut(shortcut)) {
            eprintln!("vstack-kde: no shortcut: {error}");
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
pub fn notify(text: &'static str) {
    thread::spawn(move || {
        let (actions, hints): (&[&str], HashMap<&str, Variant>) = (&[], HashMap::new());
        let body = ("Vstack", 0u32, "edit-paste", "Vstack", text, actions, hints, -1i32);
        let sent = zbus::block_on(async {
            let (name, path) = ("org.freedesktop.Notifications", "/org/freedesktop/Notifications");
            Connection::session().await?.call_method(Some(name), path, Some(name), "Notify", &body).await
        });
        if sent.is_err() {
            eprintln!("vstack-kde: {text}");
        }
    });
}

async fn watch_shortcut(news: Sender<News>) -> zbus::Result<()> {
    let bus = Connection::session().await?;
    let shortcuts = ShortcutsProxy::new(&bus).await?;
    let keys = SHORTCUTS.map(|key| (vec![key, 0, 0, 0],)).to_vec();
    shortcuts.register(&ACTION).await?;
    let mut presses = ComponentProxy::new(&bus).await?.receive_pressed().await?;
    shortcuts.set_keys(&ACTION, &keys, IS_DEFAULT).await?;
    // KDE answers with the keys that count: the user may have picked others in System Settings.
    let active = shortcuts.set_keys(&ACTION, &keys, SET_PRESENT).await?;
    if active.iter().all(|(keys,)| keys.iter().all(|&key| key == 0)) {
        eprintln!("vstack-kde: Meta+Shift+V is taken. Pick another shortcut in System Settings.");
    }
    while let Some(press) = presses.next().await {
        if press.args().is_ok_and(|args| args.action == ACTION[1]) && news.send(News::Open).is_err() {
            break;
        }
    }
    Ok(())
}

async fn sync(
    requests: Receiver<Request>,
    latest_search: &AtomicU64,
    news: &Sender<News>,
) -> zbus::Result<()> {
    let bus = Connection::session().await?;
    let history = HistoryProxy::builder(&bus).destination(APP_ID).path(OBJECT_PATH).build().await?;
    let mut told = false;
    send_recent(&history, news).await;
    for request in requests {
        match request {
            Request::Search(number, query) if number == latest_search.load(Ordering::Relaxed) => {
                match history.search(&query, SEARCH_LIMIT).await {
                    Ok(found) => {
                        let found = found.into_iter().map(|Match { id, preview, pinned, .. }| Item {
                            id,
                            text: preview,
                            pinned,
                            formats: Vec::new(),
                        });
                        let _ = news.send(News::Found(number, found.collect()));
                    }
                    Err(error) => eprintln!("vstack-kde: only recent copies were searched: {error}"),
                }
            }
            Request::Search(..) => {}
            Request::Get(id) => {
                let item = history.get(&id).await.ok().and_then(|items| items.into_iter().next());
                let _ = news.send(News::Loaded(item));
            }
            Request::Change(change) => {
                // shortcut: what still waits here is lost at logout, port the queue of the GNOME version
                loop {
                    let Err(error) = apply(&history, &change, news).await else {
                        told = false;
                        break;
                    };
                    let refused = is_refusal(&error);
                    if !told {
                        told = true;
                        eprintln!("vstack-kde: a change was not saved: {error}");
                        notify(match (refused, &change) {
                            (true, Change::Remove(_) | Change::Clear) => {
                                "Deleting failed, so those copies may come back. Try again later."
                            }
                            (true, _) => "A change could not be saved.",
                            (false, _) => "The history can't be reached. Vstack will keep trying.",
                        });
                    }
                    if refused {
                        break; // the others may still work
                    }
                    thread::sleep(RETRY);
                }
                if matches!(change, Change::Clear) {
                    send_recent(&history, news).await;
                }
            }
        }
    }
    Ok(())
}

/// Whether the daemon itself said no. Other errors mean that it isn't there.
fn is_refusal(error: &zbus::Error) -> bool {
    let zbus::Error::FDO(error) = error else { return false };
    matches!(**error, fdo::Error::Failed(_) | fdo::Error::InvalidArgs(_))
}

async fn send_recent(history: &HistoryProxy<'_>, news: &Sender<News>) {
    let mut items = Vec::new();
    while items.len() < MAX_ITEMS {
        match history.recent(items.len() as u32, (MAX_ITEMS - items.len()) as u32).await {
            Ok(page) if page.is_empty() => break,
            Ok(page) => items.extend(page),
            Err(error) => {
                eprintln!("vstack-kde: the saved copies could not be loaded: {error}");
                break;
            }
        }
    }
    let _ = news.send(News::Recent(items));
}

async fn apply(history: &HistoryProxy<'_>, change: &Change, news: &Sender<News>) -> zbus::Result<()> {
    match change {
        Change::Add(item) => {
            let pinned = history.add(&item.id, &item.text, item.pinned, &item.formats).await?;
            if pinned && !item.pinned {
                let _ = news.send(News::Pinned(item.id.clone()));
            }
            Ok(())
        }
        Change::Touch(id) => history.touch(id).await,
        Change::Remove(id) => history.remove(id).await,
        Change::Pin(id, pinned) => history.set_pinned(id, *pinned).await,
        Change::Clear => history.clear().await,
    }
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
    }
}
