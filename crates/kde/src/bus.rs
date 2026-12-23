//! The daemon with the full history, and KDE's global shortcuts. Both live on the session bus, in
//! threads of their own, so the popup never waits for them.

use std::sync::mpsc::Receiver;
use std::thread;

use futures_util::StreamExt;
use smithay_client_toolkit::reexports::calloop::channel::Sender;
use vstack_ipc::{APP_ID, Item, OBJECT_PATH};
use zbus::{Connection, proxy};

/// Kept in memory, for the popup.
pub const MAX_ITEMS: usize = 200;
/// Meta+Shift+V, the way Qt writes it. With an Arabic layout the same keys give Meta+{.
const SHORTCUTS: [i32; 2] = [0x1000_0000 | 0x0200_0000 | 'V' as i32, 0x1000_0000 | '{' as i32];
const ACTION: [&str; 4] = ["vstack", "open", "Vstack", "Open clipboard history"];
const IS_DEFAULT: u32 = 8;
const SET_PRESENT: u32 = 2;

pub enum Change {
    Add(Item),
    Touch(String),
}

pub enum News {
    /// The latest items, newest first. Sent once, and empty if the daemon can't be reached.
    Recent(Vec<Item>),
    /// An added item turned out to be pinned already.
    Pinned(String),
    /// The shortcut was pressed.
    Open,
}

#[proxy(interface = "io.github.MoatazTabl.Vstack1")]
trait History {
    fn add(&self, id: &str, text: &str, pinned: bool, formats: &[(String, Vec<u8>)]) -> zbus::Result<bool>;
    fn touch(&self, id: &str) -> zbus::Result<()>;
    fn recent(&self, offset: u32, limit: u32) -> zbus::Result<Vec<Item>>;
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

pub fn start(changes: Receiver<Change>, news: Sender<News>) {
    let shortcut = news.clone();
    thread::spawn(move || {
        if let Err(error) = zbus::block_on(watch_shortcut(shortcut)) {
            eprintln!("vstack-kde: no shortcut: {error}");
        }
    });
    thread::spawn(move || {
        if let Err(error) = zbus::block_on(sync(changes, &news)) {
            eprintln!("vstack-kde: no saved history: {error}");
            let _ = news.send(News::Recent(Vec::new()));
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

async fn sync(changes: Receiver<Change>, news: &Sender<News>) -> zbus::Result<()> {
    let bus = Connection::session().await?;
    let history = HistoryProxy::builder(&bus).destination(APP_ID).path(OBJECT_PATH).build().await?;
    let mut items = Vec::new();
    while items.len() < MAX_ITEMS {
        let page = history.recent(items.len() as u32, (MAX_ITEMS - items.len()) as u32).await?;
        if page.is_empty() {
            break;
        }
        items.extend(page);
    }
    let _ = news.send(News::Recent(items));
    for change in changes {
        // shortcut: a change the daemon misses is lost, port the queue of the GNOME version
        let result = match change {
            Change::Add(item) => match history.add(&item.id, &item.text, item.pinned, &item.formats).await {
                Ok(pinned) => {
                    if pinned && !item.pinned {
                        let _ = news.send(News::Pinned(item.id));
                    }
                    Ok(())
                }
                Err(error) => Err(error),
            },
            Change::Touch(id) => history.touch(&id).await,
        };
        if let Err(error) = result {
            eprintln!("vstack-kde: a change was not saved: {error}");
        }
    }
    Ok(())
}
