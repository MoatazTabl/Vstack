//! The icon in the system tray, and its menu. Plasma draws both: we only tell it over D-Bus what is
//! there. See the StatusNotifierItem specification, and `com.canonical.dbusmenu`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use std::{process, thread};

use futures_util::StreamExt;
use zbus::object_server::SignalEmitter;
use zbus::{Connection, ObjectPath, OwnedVariant, Variant, connection, fdo, interface};

use vstack_app::pause::{Left, Pause};
use vstack_app::{Mailbox, News, Picked, lock, tr, words};

use crate::state;

const ITEM: &str = "/StatusNotifierItem";
const MENU: &str = "/MenuBar";
const WATCHER: &str = "org.kde.StatusNotifierWatcher";

/// The width, the height and the pixels.
type Picture = (i32, i32, Vec<u8>);
type Values = HashMap<String, OwnedVariant>;
/// Its number, what it looks like, and what is in it.
type Entry = (i32, Values, Vec<OwnedVariant>);

const OPEN: i32 = 1;
const PAUSE: i32 = 2;
const KEEP: i32 = 3;
const RESUME: i32 = 4;
const CLEAR: i32 = 5;
const REALLY_CLEAR: i32 = 6;
const SETTINGS: i32 = 7;
/// The window with all modules.
const HOME: i32 = 10;
const SHELF: i32 = 11;
/// The lines between the others.
const LINES: [i32; 2] = [8, 9];

/// What the icon and its menu are about.
#[derive(Clone)]
struct Clipboard {
    pause: Arc<Mutex<Pause>>,
    /// Whether that module is on.
    is_on: Arc<AtomicBool>,
}

#[derive(Clone, Copy)]
enum Saving {
    /// The clipboard is turned off.
    Off,
    On,
    Paused(Left),
}

impl Clipboard {
    fn saving(&self) -> Saving {
        if !self.is_on.load(Ordering::Relaxed) {
            return Saving::Off;
        }
        lock(&self.pause).left().map_or(Saving::On, Saving::Paused)
    }
}

struct Item {
    news: Mailbox,
    clipboard: Clipboard,
    /// Lets our window come to the front.
    token: Arc<Mutex<String>>,
}

struct Menu {
    news: Mailbox,
    clipboard: Clipboard,
    token: Arc<Mutex<String>>,
}

/// Whether a panel has a system tray, or null if that isn't known. Plasma always takes icons, also if it
/// shows them nowhere.
pub fn is_shown() -> Option<bool> {
    let file = state::config()?.join("plasma-org.kde.plasma.desktop-appletsrc");
    Some(has_tray(&std::fs::read_to_string(file).ok()?))
}

fn has_tray(panels: &str) -> bool {
    panels.lines().any(|line| line.trim() == "plugin=org.kde.plasma.systemtray")
}

/// Returns where to tell that saving copies was paused or resumed, or that the clipboard was turned on or off.
pub fn start(pause: Arc<Mutex<Pause>>, is_on: Arc<AtomicBool>, news: Mailbox) -> mpsc::Sender<()> {
    let clipboard = Clipboard { pause, is_on };
    let (sender, changes) = mpsc::channel();
    thread::spawn(move || {
        if let Err(error) = zbus::block_on(run(clipboard, news, changes)) {
            eprintln!("vstack-kde: there is no icon in the system tray: {error}");
        }
    });
    sender
}

async fn run(clipboard: Clipboard, news: Mailbox, changes: mpsc::Receiver<()>) -> zbus::Result<()> {
    let token = Arc::new(Mutex::new(String::new()));
    let item = Item { news: news.clone(), clipboard: clipboard.clone(), token: token.clone() };
    let menu = Menu { news, clipboard: clipboard.clone(), token };
    let name = format!("org.kde.StatusNotifierItem-{}-1", process::id());
    let bus = connection::Builder::session().name(name).serve_at(ITEM, item).serve_at(MENU, menu);
    let bus = bus.build().await?;
    let changed = bus.clone();
    thread::spawn(move || {
        if let Err(error) = tell_changes(&changed, &clipboard.pause, &changes) {
            eprintln!("vstack-kde: the icon in the system tray doesn't change any more: {error}");
        }
    });
    // This thread also answers Plasma, so it must never block.
    register(&bus).await
}

/// Until the program ends.
fn tell_changes(bus: &Connection, pause: &Mutex<Pause>, changes: &mpsc::Receiver<()>) -> zbus::Result<()> {
    let mut revision = 1;
    loop {
        // A pause can also end by itself.
        let left = lock(pause).left();
        let changed = match left {
            Some(Left::Time(left)) => changes.recv_timeout(left + Duration::from_millis(100)),
            _ => changes.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        if changed == Err(RecvTimeoutError::Disconnected) {
            return Ok(());
        }
        revision += 1;
        zbus::block_on(async {
            let emitter = SignalEmitter::new(bus, ITEM)?;
            Item::new_icon(&emitter).await?;
            Item::new_tool_tip(&emitter).await?;
            Menu::layout_updated(&SignalEmitter::new(bus, MENU)?, revision, 0).await
        })?;
    }
}

/// Tell Plasma about the icon, again whenever it starts.
async fn register(bus: &Connection) -> zbus::Result<()> {
    let names = fdo::DBusProxy::new(bus).await?;
    let mut changes = names.receive_name_owner_changed_with_args(&[(0, WATCHER)]).await?;
    let path = "/StatusNotifierWatcher";
    // It isn't there yet if we started first.
    let ask = async || {
        bus.call_method(Some(WATCHER), path, Some(WATCHER), "RegisterStatusNotifierItem", &ITEM).await
    };
    let _ = ask().await;
    while let Some(change) = changes.next().await {
        if change.args().is_ok_and(|args| args.new_owner.is_some()) {
            ask().await?;
        }
    }
    Ok(())
}

#[interface(name = "org.kde.StatusNotifierItem")]
impl Item {
    #[zbus(property)]
    fn category(&self) -> &str {
        "ApplicationStatus"
    }

    #[zbus(property)]
    fn id(&self) -> &str {
        "vstack"
    }

    #[zbus(property)]
    fn title(&self) -> &str {
        "Vstack"
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "Active"
    }

    #[zbus(property)]
    fn icon_name(&self) -> &str {
        if matches!(self.clipboard.saving(), Saving::Paused(_)) {
            "io.github.MoatazTabl.Vstack-paused-symbolic"
        } else {
            "io.github.MoatazTabl.Vstack-symbolic"
        }
    }

    /// An icon, pictures, a title and a text.
    #[zbus(property)]
    fn tool_tip(&self) -> (String, Vec<Picture>, String, String) {
        let text = match self.clipboard.saving() {
            Saving::Off => tr!("The clipboard is turned off"),
            Saving::On => tr!("Clipboard history"),
            Saving::Paused(_) => tr!("Paused, not saving copies"),
        };
        (String::new(), Vec::new(), "Vstack".into(), text.into())
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn menu(&self) -> ObjectPath<'_> {
        ObjectPath::from_static_str_unchecked(MENU)
    }

    /// A click.
    fn activate(&self, _x: i32, _y: i32) {
        self.news.send(News::Tray(Picked::Home, std::mem::take(&mut *lock(&self.token))));
    }

    /// Comes before a click.
    fn provide_xdg_activation_token(&self, token: String) {
        *lock(&self.token) = token;
    }

    #[zbus(signal)]
    async fn new_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_tool_tip(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

/// The entries of a menu: 0 is the whole one.
fn entries(parent: i32, saving: Saving) -> Vec<i32> {
    match parent {
        0 => {
            let pause: &[i32] = match saving {
                Saving::Off => return vec![HOME, SHELF, SETTINGS],
                Saving::On => &[PAUSE, KEEP],
                Saving::Paused(Left::Time(_)) => &[RESUME, KEEP],
                Saving::Paused(Left::UntilResumed) => &[RESUME],
            };
            [&[HOME, SHELF, OPEN, LINES[0]], pause, &[LINES[1], CLEAR, SETTINGS]].concat()
        }
        // Asks once more, because a slip would delete a lot.
        CLEAR => vec![REALLY_CLEAR],
        _ => Vec::new(),
    }
}

fn look(id: i32, saving: Saving) -> Values {
    let values: Vec<(&str, Variant)> = match id {
        _ if LINES.contains(&id) => vec![("type", "separator".into())],
        CLEAR => vec![("label", tr!("Clear all").into()), ("children-display", "submenu".into())],
        0 => vec![("children-display", "submenu".into())],
        _ => {
            let label = match id {
                HOME => tr!("Open Toolbelt"),
                SHELF => tr!("Open shelf"),
                OPEN => tr!("Clipboard history"),
                PAUSE => tr!("Pause for 10 minutes"),
                KEEP if matches!(saving, Saving::Paused(_)) => tr!("Keep paused"),
                KEEP => tr!("Pause until I resume"),
                RESUME => tr!("Resume"),
                REALLY_CLEAR => tr!("Delete everything that isn't pinned"),
                SETTINGS => tr!("Settings…"),
                _ => "",
            };
            vec![("label", label.into())]
        }
    };
    values.into_iter().filter_map(|(name, value)| Some((name.into(), value.try_to_owned().ok()?))).collect()
}

/// An entry with what is in it, this many levels deep. All levels if it is below 0.
fn layout(id: i32, depth: i32, saving: Saving) -> Entry {
    let children = if depth == 0 { Vec::new() } else { entries(id, saving) };
    let children = children.into_iter().filter_map(|id| {
        let child = Variant::from(layout(id, depth - 1, saving));
        child.try_to_owned().ok()
    });
    (id, look(id, saving), children.collect())
}

impl Menu {
    fn clicked(&self, id: i32) {
        let picked = match id {
            OPEN => return self.news.send(News::Open),
            PAUSE => Picked::Pause,
            KEEP => Picked::Keep,
            RESUME => Picked::Resume,
            REALLY_CLEAR => Picked::Clear,
            SETTINGS => Picked::Settings,
            HOME => Picked::Home,
            SHELF => Picked::Shelf,
            _ => return,
        };
        let token = std::mem::take(&mut *lock(&self.token));
        self.news.send(News::Tray(picked, token));
    }
}

#[interface(name = "com.canonical.dbusmenu")]
impl Menu {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn text_direction(&self) -> &str {
        if words::is_arabic() { "rtl" } else { "ltr" }
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "normal"
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }

    /// The first number grows with every change. We leave that to the signal.
    fn get_layout(&self, parent: i32, depth: i32, _names: Vec<String>) -> (u32, Entry) {
        (0, layout(parent, depth, self.clipboard.saving()))
    }

    fn get_group_properties(&self, ids: Vec<i32>, _names: Vec<String>) -> Vec<(i32, Values)> {
        let saving = self.clipboard.saving();
        ids.into_iter().map(|id| (id, look(id, saving))).collect()
    }

    fn get_property(&self, id: i32, name: &str) -> fdo::Result<OwnedVariant> {
        let value = look(id, self.clipboard.saving()).remove(name);
        value.ok_or_else(|| fdo::Error::InvalidArgs("there is no such property".into()))
    }

    fn event(&self, id: i32, kind: &str, _data: Variant<'_>, _time: u32) {
        if kind == "clicked" {
            self.clicked(id);
        }
    }

    fn event_group(&self, events: Vec<(i32, String, OwnedVariant, u32)>) -> Vec<i32> {
        events.iter().filter(|(_, kind, ..)| kind == "clicked").for_each(|(id, ..)| self.clicked(*id));
        Vec::new()
    }

    /// Whether it has to be asked for again. A pause may have ended just now.
    fn about_to_show(&self, _id: i32) -> bool {
        true
    }

    fn about_to_show_group(&self, ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (ids, Vec::new())
    }

    #[zbus(signal)]
    async fn layout_updated(emitter: &SignalEmitter<'_>, revision: u32, parent: i32) -> zbus::Result<()>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panel_without_a_tray_is_noticed() {
        assert!(has_tray(
            "[Containments][2]\nplugin=org.kde.panel\n[2][Applets][7]\nplugin=org.kde.plasma.systemtray\n"
        ));
        assert!(!has_tray("plugin=org.kde.plasma.digitalclock\nplugin=org.kde.plasma.private.systemtray\n"));
    }

    #[test]
    fn the_menu_fits_the_pause() {
        let labels = |parent, saving| {
            let ids = entries(parent, saving);
            let labels = ids.into_iter().filter_map(|id| look(id, saving).remove("label"));
            labels.map(|label| String::try_from(label).unwrap()).collect::<Vec<_>>().join(", ")
        };
        assert_eq!(
            labels(0, Saving::On),
            "Open Toolbelt, Open shelf, Clipboard history, Pause for 10 minutes, Pause until I resume, Clear all, Settings…"
        );
        assert_eq!(
            labels(0, Saving::Paused(Left::Time(Duration::from_secs(5)))),
            "Open Toolbelt, Open shelf, Clipboard history, Resume, Keep paused, Clear all, Settings…"
        );
        assert_eq!(
            labels(0, Saving::Paused(Left::UntilResumed)),
            "Open Toolbelt, Open shelf, Clipboard history, Resume, Clear all, Settings…"
        );
        assert_eq!(labels(0, Saving::Off), "Open Toolbelt, Open shelf, Settings…");
        assert_eq!(labels(CLEAR, Saving::On), "Delete everything that isn't pinned");
        assert_eq!(layout(0, -1, Saving::On).2.len(), 9);
        assert!(layout(0, 0, Saving::On).2.is_empty());
    }
}
