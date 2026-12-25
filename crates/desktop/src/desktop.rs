//! Connects `vstack-app` with Qt and with the history. Almost everything is on the thread of the interface.

use std::cell::Cell;
use std::ffi::{c_char, c_int};
use std::fs::{self, File};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use serde::Deserialize;
use vstack_app::copy::Origin;
use vstack_app::focus::{self, Step, Target};
use vstack_app::pause::{Left, Pause};
use vstack_app::queue::Queue;
use vstack_app::{
    App, Folders, Mailbox, News, Order, Picked, Request, Start, System, Wish, history, lock, trace,
};

use crate::clipboard;
use crate::history::{Here, Saved};
use crate::programs::{self, Program, Programs};
use crate::qt::{self, Window};
use crate::shortcut::Keys;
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
    let Start { news, pause, excluded, updates, searches } = start;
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
    let (keys, is_taken) = Keys::start(folders.state("shortcut"));
    let programs = Programs::read(folders.state("programs.json"));
    let desktop =
        Desktop { news: news.clone(), pause, excluded: excluded.into(), programs, keys, count: 0.into() };
    if DESKTOP.set(desktop).is_err() {
        return Err("it was started twice".into());
    }
    qt::start(&qt::Calls { copied, shortcut, picked, pasted, replaced });
    show_pause();
    if is_taken {
        qt::notify(
            "Win+V now opens Vstack instead of the clipboard history of Windows. You can change that in Vstack's settings.",
        );
    }
    let wishes = update::start(folder.clone(), updates, news.clone());
    let saved = Saved::new(folder, news.clone());
    let (requests, requested) = mpsc::channel();
    let (queue, here) = (Queue::open(folders.state("pending.json")), Here(saved.clone()));
    thread::spawn(move || history::run(here, queue, &requested, &searches, &news));
    Ok(Box::new(Vstack { folders, requests, saved, wishes }))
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
    let picked =
        [Picked::Pause, Picked::Keep, Picked::Resume, Picked::Clear, Picked::Settings, Picked::Update];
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
        Step::Press => qt::notify(
            "Vstack may not paste yet, so press Cmd+V. To change that, allow it in System Settings, under Privacy & Security, Accessibility.",
        ),
        Step::GiveUp => desktop().news.send(News::NotPasted),
    }
}

struct Vstack {
    folders: Folders,
    requests: Sender<Request>,
    saved: Arc<Saved>,
    /// Nothing if there are no updates in this build.
    wishes: Option<Sender<Wish>>,
}

impl System for Vstack {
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
            Order::Exclude(apps) => *lock(&desktop().excluded) = apps,
            Order::Running => {
                let running = programs::open().into_iter().map(|program| program.id);
                desktop().news.send(News::Running(running.collect()));
            }
        }
    }

    fn request(&self, request: Request) {
        let _ = self.requests.send(request); // nobody listens while the program ends
    }

    fn find_pointer(&self) {
        let (x, y) = qt::mouse();
        desktop().news.send(News::Pointer(x, y));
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
        self.saved.image(id)
    }

    fn thumbnail(&self, id: &str) -> Option<Vec<u8>> {
        self.saved.thumbnail(id)
    }

    fn folders(&self) -> &Folders {
        &self.folders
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
