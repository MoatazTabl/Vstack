//! Vstack without what differs between systems: what the popup and the settings do, and the window that Qt shows.
//! Each system brings a `System`.

mod app;
mod clipboard;
pub mod copy;
mod device_log;
mod device_report;
mod export;
pub mod focus;
pub mod history;
mod icons;
pub mod large;
pub mod modules;
pub mod network;
mod resources;
pub mod settings;
pub mod share;
mod shelf;
pub mod shortcut;
pub mod system;
mod ui;

use std::fs::File;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, OnceLock, PoisonError, mpsc};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use vstack_ipc::Item;
pub use vstack_logic::{files, kind, links, list, pause, queue, speed, state, tr, traffic, words};

use copy::Copied;
use files::Known;
use kind::Tab;
use large::Files;
use list::{Found, Origin, Secrets};
use modules::Module;
use network::Meter;
use pause::{Left, Pause};
use queue::Change;
use settings::{Settings, Updates};

/// What Vstack needs from the system that it runs on. Nothing here may take long, except for `apps`, `icons`,
/// `image` and `thumbnail`: answers come later, as `News`.
pub trait System: Send + Sync {
    /// Start everything that the clipboard needs, or end all of it: its threads, its connections and what it has
    /// loaded. The network needs nothing before `meter`.
    /// Orders, requests and questions for a module that is off do nothing.
    fn switch(&self, module: Module, on: bool, settings: &Settings) -> Result<(), String>;
    fn order(&self, order: Order);
    /// For the history. Done in this order.
    fn request(&self, request: Request);
    /// `News::Pointer` tells where the mouse is, if that can be known, and whether a window fills the screen there.
    fn find_pointer(&self);
    /// Saving copies was paused or resumed.
    fn pause_changed(&self);
    fn notify(&self, text: &str);
    /// Open a web page in the browser. The token lets that come to the front, where one is needed.
    fn open_link(&self, address: String, token: String);
    /// Select these local paths in the file manager.
    fn show_files(&self, paths: Vec<String>, token: String);
    /// `News::Shortcut` tells which one it is.
    fn ask_shortcut(&self);
    /// The same, after trying to change it. If the keys do something else already, only with `force`.
    fn change_shortcut(&self, key: i32, force: bool);
    /// Listen for the shortcut of the shelf, which opens it, as `News::Tray(Picked::Shelf)`.
    fn watch_shelf(&self, keys: bool);
    /// Whether the icon in the tray can be seen.
    fn has_tray(&self) -> bool;
    /// Whether the user turned animations off.
    fn is_calm(&self) -> bool;
    /// Whether other windows are light.
    fn is_light(&self) -> bool;
    /// The icon of each of these apps, as a name or a path. Empty if there is none.
    fn icons(&self, apps: &[&str]) -> Vec<String>;
    /// The apps that can be excluded, with those that have a window first. These are their ids.
    fn apps(&self, running: &[String]) -> Vec<App>;
    /// The image of an item and its type, from the history.
    fn image(&self, id: &str) -> Option<(String, File)>;
    /// Its small picture, if the history has one.
    fn thumbnail(&self, id: &str) -> Option<Vec<u8>>;
    fn folders(&self) -> &Folders;
    /// To measure the network with, on any thread. Nothing if that can't be done here.
    fn meter(&self) -> Option<Box<dyn Meter>>;
    /// Tells which app a program belongs to. The same as the network does.
    fn identify(&self) -> system::Identify {
        Box::new(vstack_monitor::app_of)
    }
    /// Whether this program can have the clipboard. On GNOME that needs our extension.
    fn has_clipboard(&self) -> bool {
        true
    }
    /// The clipboard is installed but its desktop extension isn't running.
    fn needs_extension(&self) -> bool {
        false
    }
    fn enable_extension(&self) {}
    /// Something was picked in the settings.
    fn changed(&self, _: &Settings) {}
    /// The last window was closed. Only told on GNOME, where nothing else may be left to do.
    fn closed(&self, _: &Settings) {}
    /// Run `vstack-net`, and pass on every line that it prints until `hear` returns false. On a thread of its own.
    fn test_speed(&self, hear: &mut dyn FnMut(&str) -> bool) -> Result<(), String> {
        network::run_tester(hear)
    }
    /// Let the user choose files, or one folder. Only where Qt can't ask by itself.
    fn pick_files(&self, _folder: bool, _picked: Box<dyn FnOnce(Vec<String>) + Send>) {}
    /// Run `vstack-net share`. On a thread of its own.
    fn share(&self) -> Result<share::Link, String> {
        share::run().map_err(|error| error.to_string())
    }
    /// Whether Vstack updates itself. On Linux the package manager does that.
    fn has_updates(&self) -> bool {
        false
    }
    /// `News::Update` tells what became of it.
    fn update(&self, _: Wish) {}
}

/// What the user wants to happen with updates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wish {
    /// This was picked in the settings.
    Choose(Updates),
    /// Look for a new version now.
    Look,
    /// Download it, and then install it.
    Get,
    /// Install the one that was downloaded, and start again.
    Install,
}

/// What is known about new versions.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum Update {
    /// Nobody looked yet.
    #[default]
    Unknown,
    Looking,
    /// There is no newer one.
    Newest,
    Available {
        version: String,
    },
    Loading {
        version: String,
    },
    Ready {
        version: String,
    },
    Failed {
        /// The one that could not be installed, or empty if it didn't come that far.
        version: String,
        reason: String,
    },
}

#[derive(Debug, Default)]
pub struct Folders {
    /// For small files that must survive a logout.
    pub state: Option<PathBuf>,
    pub settings: Option<PathBuf>,
    /// For the pictures of the user.
    pub pictures: Option<PathBuf>,
    pub downloads: Option<PathBuf>,
    /// Emptied after each session.
    pub session: Option<PathBuf>,
}

impl Folders {
    pub fn state(&self, name: &str) -> Option<PathBuf> {
        self.state.as_ref().map(|folder| folder.join(name))
    }
}

/// What to do with the clipboard and with other windows.
pub enum Order {
    /// Put this on the clipboard, or only its text. The last one is whether it is secret.
    Offer(Item, Files, bool, bool),
    /// Put this on the clipboard, and tell when the offer with this number was pasted.
    OfferNext(Item, Files, u64),
    /// Release any shortcut held for the paste order.
    StopOrder,
    /// Remember which window has the focus, before the popup takes it.
    Remember,
    /// Give it back.
    Restore,
    /// Press the paste keys once the window with the remembered focus has it again.
    Paste,
    /// KDE's own clipboard went away.
    ExpectPutBack,
    /// Don't save copies from the apps with these ids.
    Exclude(Vec<String>),
    /// Tell which apps have a window.
    Running,
}

/// Handled in order, so a search never finds what was removed before.
pub enum Request {
    Change(Change),
    /// Skipped if a later search has a higher number by then.
    Search(u64, String, Tab),
    Get(String),
    /// Locate the complete copy, even when a search only returned an excerpt.
    Locate(String, String),
    /// The items after this one.
    Older(String),
    /// The limits, and how much is used.
    Limits(Showing),
    SetLimits(Limits),
    HideSecrets(bool),
    HideCodes(bool),
    /// The small picture of an item.
    KeepThumbnail(String, Vec<u8>),
    /// Replace the daemon, and then us if we are the older one.
    Restart,
}

/// How many items are kept, for how many days (0 is forever), and how many megabytes.
pub type Limits = (u32, u32, u32);

/// What is hidden in the list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hides {
    /// Passwords and keys.
    pub secrets: bool,
    /// Codes to log in once.
    pub codes: bool,
}

/// What to do once the limits are known.
#[derive(Clone, Debug)]
pub enum Showing {
    /// Open the settings. The token lets them come to the front.
    Open(String),
    /// Correct them if they are open.
    Update,
    /// Open the window with all modules, in the same way.
    Home(String),
}

pub enum News {
    /// Which of the recent items match the search with this number.
    Matching(u64, vstack_logic::list::Matching),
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
    /// The limits, how many items and bytes there are, and what is hidden. Nothing if the daemon
    /// can't tell.
    Limits(Showing, Option<(Limits, (u32, u64), Hides)>),
    /// The ids of all items that look like passwords and keys.
    Secrets(Secrets),
    /// Something was picked in the menu of the system tray. The token lets a window come to the front.
    Tray(Picked, String),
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
    Apps(Vec<App>),
    /// What is known about new versions.
    Update(Update),
    /// How fast the network is, for its page that was shown with this number.
    Traffic(u64, serde_json::Value),
    /// How much of it was used in some days.
    Usage(serde_json::Value),
    /// The processor, memory, disks and programs, for the page that was shown with this number.
    Monitor(u64, serde_json::Value),
    Devices(u64, serde_json::Value),
    /// A drive was ejected, or why not: what was asked for, and its name.
    Ejected(String, String, Result<(), String>),
    /// How the speed test of a drive goes.
    DriveTest(serde_json::Value),
    Autostart(u64, serde_json::Value),
    /// What became of ending a program or so. Empty if it worked.
    Acted(String),
    /// A result of the speed test that belongs to this.
    SpeedTest(Arc<AtomicBool>, speed::Step),
    /// What `vstack-net share` with this number told, or that it ended.
    Share(u64, Option<vstack_logic::share::Told>),
    /// The user chose these files for a device.
    ShareFiles(String, Vec<String>),
    /// The user chose this folder for what comes, or for only one transfer.
    ShareFolder(u64, String),
    /// Where the mouse is on the whole desktop.
    Pointer(f64, f64, bool),
    /// The offer with this number was pasted.
    Pasted(u64),
    /// Something else is on the clipboard now, instead of the offer with this number.
    Replaced(u64),
    /// A paste was asked for, but nothing read the offer with this number.
    Unread(u64),
    /// KDE's own clipboard went away. When it is back, it puts its latest copy back.
    KlipperGone,
}

/// What was picked in the menu of the system tray.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Picked {
    Pause,
    Keep,
    Resume,
    Clear,
    Settings,
    /// The window with all modules.
    Home,
    /// Install the new version.
    Update,
    Shelf,
}

/// An app that the user can exclude, or did.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct App {
    /// On KDE the name of its desktop file, or what its windows say if it has none.
    pub id: String,
    pub name: String,
    #[serde(skip_deserializing)]
    pub icon: String,
    /// Whether it has a window now.
    #[serde(skip_deserializing)]
    pub open: bool,
}

/// Brings news from other threads to the one of the interface.
#[derive(Clone)]
pub struct Mailbox(mpsc::Sender<News>);

impl Mailbox {
    pub fn send(&self, news: News) {
        // Fails only while the program ends.
        if self.0.send(news).is_ok() {
            ui::wake();
        }
    }
}

/// When the shortcut was pressed last, in microseconds since 1970.
static PRESSED: AtomicU64 = AtomicU64::new(0);

/// The shortcut was pressed. Call it on whatever thread hears that first, so that all of the way to the popup is
/// measured.
pub fn pressed(news: &Mailbox) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    PRESSED.store(now.as_micros() as u64, Ordering::Relaxed);
    news.send(News::Open);
}

/// Tell when something happened, for tests that ask for it with `VSTACK_DEBUG`. The interface does the same.
pub fn trace(what: &str) {
    static IS_ON: LazyLock<bool> = LazyLock::new(|| std::env::var_os("VSTACK_DEBUG").is_some());
    if *IS_ON {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        eprintln!("vstack: {what} at {}", now.as_millis());
    }
}

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

static SYSTEM: OnceLock<Box<dyn System>> = OnceLock::new();

/// Other threads may ask for it while it still starts, and wait until then.
fn system() -> &'static dyn System {
    &**SYSTEM.wait()
}

/// What a system gets to begin with.
pub struct Start {
    pub news: Mailbox,
    pub pause: Arc<Mutex<Pause>>,
    pub updates: Updates,
    /// The number of the latest search.
    pub searches: Arc<AtomicU64>,
}

/// Runs until the user quits. `start` is called once Qt can be used. The modules are started after that.
pub fn run(folders: &Folders, start: impl FnOnce(Start) -> Result<Box<dyn System>, String>) -> ExitCode {
    trace("program started");
    if !ui::init() {
        eprintln!("vstack: the interface can't be loaded");
        return ExitCode::FAILURE;
    }
    trace("interface loaded");
    let (sender, inbox) = mpsc::channel();
    let news = Mailbox(sender);
    let pause = Arc::new(Mutex::new(Pause::open(folders.state("paused"))));
    let settings = Settings::read(folders.settings.as_deref());
    settings.language.speak();
    let searches = Arc::new(AtomicU64::new(0));
    let begin = Start {
        news: news.clone(),
        pause: pause.clone(),
        updates: settings.updates,
        searches: searches.clone(),
    };
    match start(begin) {
        Ok(system) => drop(SYSTEM.set(system)),
        Err(error) => {
            eprintln!("vstack: {error}");
            return ExitCode::FAILURE;
        }
    }
    let has_clipboard = settings.modules.clipboard && system().has_clipboard();
    if has_clipboard && let Err(error) = system().switch(Module::Clipboard, true, &settings) {
        eprintln!("vstack: {error}");
        return ExitCode::FAILURE;
    }
    if has_clipboard && lock(&pause).left() == Some(Left::UntilResumed) {
        system()
            .notify(tr!("Vstack is still paused. Copies are not saved until you resume it in the popup."));
    }
    let result = ui::run(app::App::new(inbox, news, searches, pause, settings));
    #[cfg(any(windows, target_os = "macos"))]
    export::take_back(None);
    ExitCode::from(result as u8)
}
