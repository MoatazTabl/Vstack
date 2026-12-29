//! Connects `vstack-app` with Qt and with the history. Almost everything is on the thread of the interface.

use std::cell::Cell;
use std::ffi::{c_char, c_int};
use std::fs::{self, File};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use vstack_app::tr;

use serde::Deserialize;
use vstack_app::copy::Origin;
use vstack_app::focus::{self, Step, Target};
use vstack_app::modules::Module;
use vstack_app::network::Meter;
use vstack_app::pause::{Left, Pause};
use vstack_app::queue::Queue;
use vstack_app::settings::Settings;
use vstack_app::{
    App, Folders, Mailbox, News, Order, Picked, Request, Start, System, Wish, history, lock, trace,
};

use crate::clipboard;
use crate::history::{Here, Saved};
use crate::programs::{self, Program, Programs};
use crate::qt::{self, Window};
use crate::shortcut::Keys;
use crate::traffic::Traffic;
use crate::update;

/// The popup is gone by then, for the system too.
const CLOSE_DELAY: i32 = 10;
/// How often to look whether the app has the focus again.
const LOOK: i32 = 10;

struct Desktop {
    news: Mailbox,
    pause: Arc<Mutex<Pause>>,
    excluded: Mutex<Vec<String>>,
    programs: Programs,
    keys: Keys,
    /// Counts the copies, because they aren't always read in the order they were made.
    count: AtomicU64,
}
/// For what Qt calls. Set before anything can.
static DESKTOP: OnceLock<Desktop> = OnceLock::new();

thread_local! {
    /// Since when a paste waits for its window, and since when that has the focus.
    static WAITING: Cell<Option<(Instant, Option<Instant>)>> = const { Cell::new(None) };
}

/// Where everything goes, next to the history.
fn folder() -> Option<PathBuf> {
    if cfg!(windows) {
        Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Vstack"))
    } else {
        Some(std::env::home_dir()?.join("Library/Application Support/Vstack"))
    }
}

fn folders(folder: &std::path::Path) -> Folders {
    Folders {
        state: Some(folder.into()),
        settings: Some(folder.join("settings.json")),
        // shortcut: a user who moved this folder on Windows gets a new one here, ask the system for it instead
        pictures: std::env::home_dir().map(|home| home.join("Pictures")),
        downloads: std::env::home_dir().map(|home| home.join("Downloads")),
        session: Some(folder.join("session")),
    }
}

pub fn run() -> ExitCode {
    let Some(folder) = folder() else {
        eprintln!("vstack: there is no folder for the history");
        return ExitCode::FAILURE;
    };
    vstack_app::run(&folders(&folder), |begin| start(begin, folder.clone()))
}

fn start(start: Start, folder: PathBuf) -> Result<Box<dyn System>, String> {
    let Start { news, pause, updates, searches } = start;
    fs::create_dir_all(&folder).map_err(|error| format!("{} can't be used: {error}", folder.display()))?;
    if !qt::is_first(&folder.join("running")) {
        return Err("Vstack is running already".into());
    }
    if update::install_at_start(&folder, updates) {
        return Err("a new version is installed first".into());
    }
    let folders = folders(&folder);
    if let Some(session) = &folders.session {
        let _ = fs::remove_dir_all(session); // what the last one left
    }
    let keys = Keys::new(folders.state("shortcut"));
    let programs = Programs::read(folders.state("programs.json"));
    let desktop =
        Desktop { news: news.clone(), pause, excluded: Mutex::default(), programs, keys, count: 0.into() };
    if DESKTOP.set(desktop).is_err() {
        return Err("it was started twice".into());
    }
    qt::start(&qt::Calls { copied, shortcut, picked, pasted, replaced });
    show_pause();
    let wishes = update::start(folder.clone(), updates, news.clone());
    Ok(Box::new(Vstack { folder, folders, news, searches, clipboard: Mutex::default(), wishes }))
}

fn desktop() -> &'static Desktop {
    DESKTOP.get().expect("it is set before Qt calls anything")
}

/// What Qt tells about a copy.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Copy {
    #[serde(flatten)]
    program: Program,
    secret: bool,
    /// The browser extension that it comes from.
    extension: String,
}

extern "C" fn copied(json: *const c_char) {
    let desktop = desktop();
    let Ok(Copy { program, secret, extension }) = serde_json::from_str(&qt::received(json)) else { return };
    if secret || lock(&desktop.pause).left().is_some() || lock(&desktop.excluded).contains(&program.id) {
        return;
    }
    desktop.programs.remember(&program);
    let Program { mut id, name, .. } = program;
    if !extension.is_empty() {
        id = format!("{id} {extension}");
    }
    let number = desktop.count.fetch_add(1, Ordering::Relaxed) + 1;
    trace(&format!("copy {number} noticed"));
    clipboard::save(number, Origin { name, id }, desktop.news.clone());
}

extern "C" fn shortcut() {
    vstack_app::pressed(&desktop().news);
}

extern "C" fn picked(what: c_int) {
    let picked = [
        Picked::Pause,
        Picked::Keep,
        Picked::Resume,
        Picked::Clear,
        Picked::Settings,
        Picked::Update,
        Picked::Home,
        Picked::Shelf,
    ];
    if let Some(picked) = usize::try_from(what).ok().and_then(|what| picked.get(what)) {
        desktop().news.send(News::Tray(*picked, String::new()));
    }
}

extern "C" fn pasted(number: u64) {
    desktop().news.send(News::Pasted(number));
}

extern "C" fn replaced(number: u64) {
    desktop().news.send(News::Replaced(number));
}

/// In the menu of the tray, and again when the pause ends by itself.
extern "C" fn show_pause() {
    let left = lock(&desktop().pause).left();
    qt::show_pause(left.is_some(), left == Some(Left::UntilResumed));
    if let Some(Left::Time(left)) = left {
        let left = left + Duration::from_millis(100);
        qt::later(i32::try_from(left.as_millis()).unwrap_or(i32::MAX), show_pause);
    }
}

extern "C" fn restore() {
    qt::restore();
}

/// Press the paste keys once the window from before has the focus again.
extern "C" fn look() {
    let Some((since, focused)) = WAITING.get() else { return };
    let now = Instant::now();
    let (target, focused) = match qt::window() {
        Window::Unknown => (Target::Unknown, None),
        Window::Closed => (Target::Closed, None),
        Window::Unfocused => (Target::Unfocused, None),
        Window::Focused => {
            let focused = focused.unwrap_or(now);
            (Target::Focused(focused), Some(focused))
        }
    };
    let step = focus::step(target, since, now);
    WAITING.set((step == Step::Wait).then_some((since, focused)));
    match step {
        Step::Wait => qt::later(LOOK, look),
        Step::Press if qt::may_paste() => qt::paste(),
        Step::Press => qt::notify(tr!(
            "Vstack may not paste yet, so press Cmd+V. To change that, allow it in System Settings, under Privacy & Security, Accessibility."
        )),
        Step::GiveUp => desktop().news.send(News::NotPasted),
    }
}

/// The clipboard module.
enum Clipboard {
    /// The thread of the last time may still be saving what was left.
    Off(Option<JoinHandle<()>>),
    On {
        requests: Sender<Request>,
        saved: Arc<Saved>,
        thread: JoinHandle<()>,
    },
}

impl Default for Clipboard {
    fn default() -> Self {
        Self::Off(None)
    }
}

struct Vstack {
    folder: PathBuf,
    folders: Folders,
    news: Mailbox,
    searches: Arc<AtomicU64>,
    clipboard: Mutex<Clipboard>,
    /// Nothing if there are no updates in this build.
    wishes: Option<Sender<Wish>>,
}

impl Vstack {
    /// Nothing while the module is off.
    fn saved(&self) -> Option<Arc<Saved>> {
        match &*lock(&self.clipboard) {
            Clipboard::On { saved, .. } => Some(saved.clone()),
            Clipboard::Off(_) => None,
        }
    }

    fn start_clipboard(&self, before: Option<JoinHandle<()>>, settings: &Settings) -> Clipboard {
        *lock(&desktop().excluded) = settings.excluded_ids();
        let saved = Saved::new(self.folder.clone(), self.news.clone());
        let (requests, requested) = mpsc::channel();
        let (file, here) = (self.folders.state("pending.json"), Here(saved.clone()));
        let (searches, news) = (self.searches.clone(), self.news.clone());
        let thread = thread::spawn(move || {
            // Two at once would write the same files.
            if let Some(before) = before {
                let _ = before.join();
            }
            history::run(here, Queue::open(file), &requested, &searches, &news);
        });
        if desktop().keys.start() {
            qt::notify(tr!(
                "Win+V now opens Vstack instead of the clipboard history of Windows. You can change that in Vstack's settings."
            ));
        }
        qt::watch(true);
        show_pause();
        Clipboard::On { requests, saved, thread }
    }
}

impl System for Vstack {
    fn switch(&self, module: Module, on: bool, settings: &Settings) -> Result<(), String> {
        if module != Module::Clipboard {
            return Ok(());
        }
        let mut clipboard = lock(&self.clipboard);
        *clipboard = match std::mem::take(&mut *clipboard) {
            Clipboard::Off(before) if on => self.start_clipboard(before, settings),
            // Without its requests the thread ends, and the history is closed.
            Clipboard::On { thread, .. } if !on => {
                WAITING.set(None);
                qt::watch(false);
                desktop().keys.stop();
                Clipboard::Off(Some(thread))
            }
            same => same,
        };
        Ok(())
    }

    fn order(&self, order: Order) {
        match order {
            Order::Offer(item, files, plain, secret) => clipboard::offer(&item, &files, plain, secret, 0),
            Order::OfferNext(item, files, number) => clipboard::offer(&item, &files, false, true, number),
            Order::Remember => qt::remember(),
            Order::Restore => qt::later(CLOSE_DELAY, restore),
            Order::Paste => {
                WAITING.set(Some((Instant::now(), None)));
                qt::later(LOOK, look);
            }
            Order::ExpectPutBack => {} // only KDE does that
            Order::StopOrder => {}
            Order::Exclude(apps) => *lock(&desktop().excluded) = apps,
            Order::Running => {
                let running = programs::open().into_iter().map(|program| program.id);
                desktop().news.send(News::Running(running.collect()));
            }
        }
    }

    fn request(&self, request: Request) {
        if let Clipboard::On { requests, .. } = &*lock(&self.clipboard) {
            let _ = requests.send(request); // nobody listens while the program ends
        }
    }

    fn find_pointer(&self) {
        let (x, y) = qt::mouse();
        desktop().news.send(News::Pointer(x, y, qt::is_covered()));
    }

    fn watch_shelf(&self, keys: bool) {
        qt::shelf_shortcut(keys);
    }

    fn pause_changed(&self) {
        show_pause();
    }

    fn notify(&self, text: &str) {
        qt::notify(text);
    }

    fn open_link(&self, address: String, _: String) {
        qt::open(&address);
    }

    fn show_files(&self, paths: Vec<String>, _: String) {
        qt::show_files(&paths);
    }

    fn ask_shortcut(&self) {
        desktop().news.send(News::Shortcut(desktop().keys.tell()));
    }

    fn change_shortcut(&self, key: i32, force: bool) {
        desktop().news.send(News::Shortcut(desktop().keys.change(key, force)));
    }

    fn has_tray(&self) -> bool {
        qt::has_tray()
    }

    fn is_calm(&self) -> bool {
        qt::is_calm()
    }

    fn is_light(&self) -> bool {
        qt::is_light()
    }

    fn icons(&self, apps: &[&str]) -> Vec<String> {
        desktop().programs.icons(apps)
    }

    fn apps(&self, running: &[String]) -> Vec<App> {
        programs::list(running)
    }

    fn image(&self, id: &str) -> Option<(String, File)> {
        self.saved()?.image(id)
    }

    fn thumbnail(&self, id: &str) -> Option<Vec<u8>> {
        self.saved()?.thumbnail(id)
    }

    fn folders(&self) -> &Folders {
        &self.folders
    }

    fn meter(&self) -> Option<Box<dyn Meter>> {
        Some(Box::new(Traffic::start()))
    }

    /// The same name as on the network page.
    #[cfg(windows)]
    fn identify(&self) -> vstack_app::system::Identify {
        Box::new(|id, file, name| {
            let app = vstack_app::system::app_of(id, file, name);
            let name = file.to_str().filter(|file| !file.is_empty()).map(vstack_traffic::name_of);
            vstack_app::system::App { name: name.unwrap_or_else(|| app.name.clone()), ..app }
        })
    }

    fn has_updates(&self) -> bool {
        self.wishes.is_some()
    }

    fn update(&self, wish: Wish) {
        if let Some(wishes) = &self.wishes {
            let _ = wishes.send(wish); // nobody listens while the program ends
        }
    }
}
