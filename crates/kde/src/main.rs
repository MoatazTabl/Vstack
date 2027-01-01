//! Vstack for KDE Plasma on Wayland. What it does is in `vstack-app`, and the interface is in `ui/`.

mod clipboard;
mod desktop;
mod graphics;
mod klipper;
mod paste;
mod pointer;
mod shortcut;
mod state;
mod tray;

use std::fs::File;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Instant;

use smithay_client_toolkit::reexports::calloop::channel;
use vstack_app::modules::Module;
use vstack_app::network::Meter;
use vstack_app::pause::Pause;
use vstack_app::settings::Settings;
use vstack_app::share::Link;
use vstack_app::system::Identify;
use vstack_app::{App, Folders, Mailbox, Order, Request, Start, System, lock};

use vstack_linux::stop::Stop;
use vstack_linux::{apps, history, session, share, speed, traffic};

/// Starts us, also after an update.
const SERVICE: &str = "vstack-kde.service";

struct Kde {
    begun: Instant,
    folders: Folders,
    news: Mailbox,
    pause: Arc<Mutex<Pause>>,
    searches: Arc<AtomicU64>,
    clipboard: Mutex<Clipboard>,
    /// The same, for the menu of the tray.
    has_clipboard: Arc<AtomicBool>,
    tray: Sender<()>,
    /// The thread that listens for the shelf's shortcut, and whether it still does.
    shelf_keys: Mutex<Option<(Stop, JoinHandle<()>, bool)>>,
}

/// The clipboard module.
enum Clipboard {
    /// The threads of the last time may still be saving what was left.
    Off(Option<Threads>),
    /// Most of it ends when nobody can send to it any more, the rest with `stop`.
    On {
        orders: channel::Sender<Order>,
        requests: Sender<Request>,
        pointer: Sender<()>,
        stop: Stop,
        threads: Threads,
    },
}

struct Threads {
    history: JoinHandle<()>,
    shortcut: JoinHandle<()>,
}

impl Default for Clipboard {
    fn default() -> Self {
        Self::Off(None)
    }
}

impl Kde {
    fn start_clipboard(&self, settings: &Settings, before: Option<Threads>) -> Result<Clipboard, String> {
        let orders =
            desktop::start(self.pause.clone(), &settings.excluded_ids(), self.news.clone(), self.begun)
                .map_err(|error| format!("KDE's clipboard can't be used: {error}"))?;
        let (history, shortcut) = before.map(|before| (before.history, before.shortcut)).unzip();
        let (requests, requested) = mpsc::channel();
        let stop = Stop::default();
        klipper::watch(self.news.clone(), stop.clone());
        let threads = Threads {
            history: history::start(
                requested,
                self.searches.clone(),
                self.news.clone(),
                &stop,
                history,
                SERVICE,
            ),
            shortcut: shortcut::watch(self.news.clone(), stop.clone(), shortcut),
        };
        Ok(Clipboard::On { orders, requests, pointer: pointer::start(self.news.clone()), stop, threads })
    }
}

/// Nobody listens to these any more while the program ends.
impl System for Kde {
    fn switch(&self, module: Module, on: bool, settings: &Settings) -> Result<(), String> {
        if module != Module::Clipboard {
            return Ok(());
        }
        let mut clipboard = lock(&self.clipboard);
        *clipboard = match std::mem::take(&mut *clipboard) {
            Clipboard::Off(before) if on => self.start_clipboard(settings, before)?,
            Clipboard::On { stop, threads, .. } if !on => {
                stop.now();
                Clipboard::Off(Some(threads))
            }
            same => same,
        };
        self.has_clipboard.store(on, Ordering::Relaxed);
        let _ = self.tray.send(());
        Ok(())
    }

    fn order(&self, order: Order) {
        if let Clipboard::On { orders, .. } = &*lock(&self.clipboard) {
            let _ = orders.send(order);
        }
    }

    fn request(&self, request: Request) {
        if let Clipboard::On { requests, .. } = &*lock(&self.clipboard) {
            let _ = requests.send(request);
        }
    }

    fn find_pointer(&self) {
        if let Clipboard::On { pointer, .. } = &*lock(&self.clipboard) {
            let _ = pointer.send(());
        }
    }

    fn watch_shelf(&self, keys: bool) {
        let mut watching = lock(&self.shelf_keys);
        if keys == watching.as_ref().is_some_and(|(_, _, is_on)| *is_on) {
            return;
        }
        let before = watching.take().map(|(stop, thread, _)| {
            stop.now();
            thread
        });
        let stop = Stop::default();
        if keys {
            let thread = shortcut::watch_shelf(self.news.clone(), stop.clone(), before);
            *watching = Some((stop, thread, true));
        } else if let Some(thread) = before {
            *watching = Some((stop, thread, false));
        }
    }

    fn pause_changed(&self) {
        let _ = self.tray.send(());
    }

    /// The menu of the tray has texts too.
    fn changed(&self, _: &Settings) {
        let _ = self.tray.send(());
    }

    fn notify(&self, text: &str) {
        session::notify(text);
    }

    fn open_link(&self, address: String, token: String) {
        session::open_link(address, token);
    }

    fn show_files(&self, paths: Vec<String>, token: String) {
        session::show_files(paths, token);
    }

    fn ask_shortcut(&self) {
        shortcut::ask(self.news.clone());
    }

    fn change_shortcut(&self, key: i32, force: bool) {
        shortcut::change(key, force, self.news.clone());
    }

    fn has_tray(&self) -> bool {
        tray::is_shown().unwrap_or(true)
    }

    fn is_calm(&self) -> bool {
        state::is_calm()
    }

    fn is_light(&self) -> bool {
        state::is_light()
    }

    fn icons(&self, names: &[&str]) -> Vec<String> {
        apps::icons(names)
    }

    fn apps(&self, running: &[String]) -> Vec<App> {
        apps::list(running)
    }

    fn image(&self, id: &str) -> Option<(String, File)> {
        self.has_clipboard.load(Ordering::Relaxed).then(|| history::image(id))?
    }

    fn thumbnail(&self, id: &str) -> Option<Vec<u8>> {
        self.has_clipboard.load(Ordering::Relaxed).then(|| history::thumbnail(id))?
    }

    fn folders(&self) -> &Folders {
        &self.folders
    }

    fn meter(&self) -> Option<Box<dyn Meter>> {
        Some(Box::new(traffic::Traffic::start()))
    }

    fn identify(&self) -> Identify {
        vstack_linux::identify()
    }

    fn test_speed(&self, hear: &mut dyn FnMut(&str) -> bool) -> Result<(), String> {
        speed::test(hear)
    }

    fn pick_files(&self, folder: bool, picked: Box<dyn FnOnce(Vec<String>) + Send>) {
        session::pick_files(folder, picked);
    }

    fn share(&self) -> Result<Link, String> {
        share::start()
    }
}

fn start(start: Start, folders: Folders) -> Result<Box<dyn System>, String> {
    let Start { news, pause, searches, .. } = start;
    let has_clipboard = Arc::new(AtomicBool::new(false));
    let tray = tray::start(pause.clone(), has_clipboard.clone(), news.clone());
    Ok(Box::new(Kde {
        begun: Instant::now(),
        folders,
        news,
        pause,
        searches,
        clipboard: Mutex::default(),
        has_clipboard,
        tray,
        shelf_keys: Mutex::default(),
    }))
}

fn main() -> ExitCode {
    graphics::choose();
    vstack_app::run(&state::folders(), |begin| start(begin, state::folders()))
}
