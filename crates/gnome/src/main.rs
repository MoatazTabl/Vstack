//! Vstack for GNOME, and the window with the other modules for any desktop on Linux that has no version of its own.
//! What it does is in `vstack-app`, and the interface is in `ui/`. The clipboard needs an extension of GNOME Shell, in
//! `extension/`: only that sees every copy, and can put the popup beside the pointer.
//!
//!     vstack-gnome                 open the window, also if it runs already
//!     vstack-gnome --background    only the clipboard and the use of the network, if the user wants that
#![cfg(target_os = "linux")]

mod offers;
mod shell;
mod shortcut;

use std::fs::File;
use std::process::{Command, ExitCode};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use vstack_app::tr;

use vstack_app::modules::Module;
use vstack_app::network::Meter;
use vstack_app::pause::Pause;
use vstack_app::settings::{Settings, Theme};
use vstack_app::share::Link;
use vstack_app::system::Identify;
use vstack_app::{App, Folders, Mailbox, News, Order, Picked, Request, Start, System, lock};
use vstack_linux::{apps, folders, history, session, share, speed, traffic};
use zbus::{Connection, block_on, interface};

use shell::Looks;

/// Only one runs, and this is how others find it.
const NAME: &str = "io.github.MoatazTabl.Vstack.Toolbelt";
const PATH: &str = "/io/github/MoatazTabl/Vstack/Toolbelt";
const EXTENSION: &str = "org.gnome.shell.extensions.vstack";
const INTERFACE: &str = "org.gnome.desktop.interface";
/// Starts us, also after an update.
const SERVICE: &str = "vstack-gnome.service";

struct Gnome {
    folders: Folders,
    news: Mailbox,
    pause: Arc<Mutex<Pause>>,
    searches: Arc<AtomicU64>,
    looks: Arc<Looks>,
    /// Whether our extension is installed.
    has_extension: bool,
    clipboard: Mutex<Clipboard>,
}

/// The clipboard module.
enum Clipboard {
    /// The threads of the last time may still be saving what was left, and leaving the extension.
    Off(Option<(JoinHandle<()>, JoinHandle<()>)>),
    On {
        shell: shell::Clipboard,
        requests: Sender<Request>,
        history: JoinHandle<()>,
    },
}

impl Default for Clipboard {
    fn default() -> Self {
        Self::Off(None)
    }
}

impl Gnome {
    fn start_clipboard(
        &self,
        settings: &Settings,
        before: Option<(JoinHandle<()>, JoinHandle<()>)>,
    ) -> Clipboard {
        let excluded = settings.excluded_ids();
        let (listener, before) = before.unzip();
        let news = self.news.clone();
        let shell = shell::start(self.pause.clone(), self.looks.clone(), &excluded, news, listener);
        let (requests, requested) = mpsc::channel();
        let (searches, news) = (self.searches.clone(), self.news.clone());
        let history = history::start(requested, searches, news, &shell.stop, before, SERVICE);
        Clipboard::On { shell, requests, history }
    }

    fn is_on(&self) -> bool {
        matches!(&*lock(&self.clipboard), Clipboard::On { .. })
    }
}

/// Nobody listens to these any more while the program ends.
impl System for Gnome {
    fn switch(&self, module: Module, on: bool, settings: &Settings) -> Result<(), String> {
        if module != Module::Clipboard {
            return Ok(());
        }
        let mut clipboard = lock(&self.clipboard);
        *clipboard = match std::mem::take(&mut *clipboard) {
            Clipboard::Off(before) if on => self.start_clipboard(settings, before),
            Clipboard::On { shell, history, .. } if !on => {
                shell.stop.now();
                Clipboard::Off(Some((shell.listener, history)))
            }
            same => same,
        };
        drop(clipboard);
        if on {
            // At login GNOME may still be starting.
            thread::spawn(|| {
                thread::sleep(Duration::from_secs(15));
                if !shell::is_there() {
                    session::notify(tr!(
                        "Turn on Vstack in the app Extensions, and then log out and back in. Without that, GNOME lets no program see what you copy."
                    ));
                }
            });
        }
        Ok(())
    }

    fn order(&self, order: Order) {
        if let Clipboard::On { shell, .. } = &*lock(&self.clipboard) {
            let _ = shell.orders.send(order);
        }
    }

    fn request(&self, request: Request) {
        if let Clipboard::On { requests, .. } = &*lock(&self.clipboard) {
            let _ = requests.send(request);
        }
    }

    fn find_pointer(&self) {
        if self.is_on() {
            shell::find_pointer(self.news.clone());
        }
    }

    fn watch_shelf(&self, keys: bool) {
        shell::watch_shelf(keys);
    }

    fn pause_changed(&self) {
        let pause = shell::seconds(&self.pause);
        thread::spawn(move || block_on(async { shell::shell().await?.show_pause(pause).await }));
    }

    fn changed(&self, _: &Settings) {
        if self.is_on() {
            thread::spawn(|| block_on(async { shell::show_words(&shell::shell().await?).await }));
        }
    }

    fn ask_shortcut(&self) {
        shortcut::ask(self.news.clone());
    }

    fn change_shortcut(&self, key: i32, force: bool) {
        shortcut::change(key, force, self.news.clone());
    }

    fn image(&self, id: &str) -> Option<(String, File)> {
        self.is_on().then(|| history::image(id))?
    }

    fn thumbnail(&self, id: &str) -> Option<Vec<u8>> {
        self.is_on().then(|| history::thumbnail(id))?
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

    /// The app is in the list of apps in any case.
    fn has_tray(&self) -> bool {
        true
    }

    fn is_calm(&self) -> bool {
        if self.looks.is_known.load(Ordering::Relaxed) {
            return self.looks.calm.load(Ordering::Relaxed);
        }
        setting(INTERFACE, "enable-animations").as_deref() == Some("false")
    }

    fn is_light(&self) -> bool {
        if self.looks.is_known.load(Ordering::Relaxed) {
            return self.looks.light.load(Ordering::Relaxed);
        }
        setting(INTERFACE, "color-scheme").as_deref() != Some("prefer-dark")
    }

    fn icons(&self, names: &[&str]) -> Vec<String> {
        apps::icons(names)
    }

    fn apps(&self, running: &[String]) -> Vec<App> {
        apps::list(running)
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

    fn has_clipboard(&self) -> bool {
        self.has_extension
    }

    fn needs_extension(&self) -> bool {
        self.has_extension && !shell::is_there()
    }

    fn enable_extension(&self) {
        let _ = Command::new("gnome-extensions").args(["enable", "vstack@moataztabl.github.io"]).status();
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

    /// Without these there is nothing to do until the window is opened again.
    fn closed(&self, settings: &Settings) {
        if !has_work(settings, self.has_extension) {
            std::process::exit(0);
        }
    }
}

/// Whether there is something to do without a window.
fn has_work(settings: &Settings, has_extension: bool) -> bool {
    settings.modules.network
        || settings.modules.clipboard && has_extension
        || settings.modules.system && settings.resource_history
        || settings.modules.share && settings.share_always
}

/// One of GNOME's settings, or nothing if there is no such one.
fn setting(schema: &str, key: &str) -> Option<String> {
    let output = Command::new("gsettings").args(["get", schema, key]).output().ok()?;
    let value = String::from_utf8(output.stdout).ok()?;
    output.status.success().then(|| value.trim().trim_matches('\'').to_string())
}

/// The extension had the colours before. Take over what was picked there, once.
fn take_over(folders: &Folders) {
    let (theme, pack) = (setting(EXTENSION, "theme"), setting(EXTENSION, "pack"));
    let theme = match theme.as_deref() {
        Some("light") => Some(Theme::Light),
        Some("dark") => Some(Theme::Dark),
        _ => None,
    };
    let pack = pack.filter(|pack| pack != "vstack");
    if theme.is_none() && pack.is_none() {
        return;
    }
    let mut settings = Settings::read(folders.settings.as_deref());
    settings.theme = theme.unwrap_or(settings.theme);
    settings.pack = pack.unwrap_or(settings.pack);
    match settings.write(folders.settings.as_deref()) {
        Ok(()) => {
            for key in ["theme", "pack"] {
                let _ = Command::new("gsettings").args(["reset", EXTENSION, key]).status();
            }
        }
        Err(error) => eprintln!("vstack: the settings can't be saved: {error}"),
    }
}

struct Toolbelt {
    news: Mailbox,
}

#[interface(name = "io.github.MoatazTabl.Vstack.Toolbelt1")]
impl Toolbelt {
    /// Open the window. The token lets it come to the front.
    fn open(&self, token: String) {
        self.news.send(News::Tray(Picked::Home, token));
    }
}

/// Whether another one runs, which opens its window.
async fn open_other(token: &str) -> bool {
    let Ok(bus) = Connection::session().await else { return false };
    let interface = "io.github.MoatazTabl.Vstack.Toolbelt1";
    bus.call_method(Some(NAME), PATH, Some(interface), "Open", &(token,)).await.is_ok()
}

/// Listen to others that want the window. Fails if there is one already.
async fn serve(news: Mailbox) -> zbus::Result<Connection> {
    zbus::connection::Builder::session().serve_at(PATH, Toolbelt { news }).name(NAME).build().await
}

fn main() -> ExitCode {
    let is_background = std::env::args().skip(1).any(|argument| argument == "--background");
    let token = std::env::var("XDG_ACTIVATION_TOKEN").unwrap_or_default();
    let folders = folders::folders();
    let has_extension = setting(EXTENSION, "toggle-popup").is_some();
    if is_background {
        if !has_work(&Settings::read(folders.settings.as_deref()), has_extension) {
            return ExitCode::SUCCESS;
        }
    } else if block_on(open_other(&token)) {
        return ExitCode::SUCCESS;
    }
    if has_extension {
        take_over(&folders);
    }
    vstack_app::run(&folders, |Start { news, pause, searches, .. }| {
        match block_on(serve(news.clone())) {
            Ok(bus) => shell::use_bus(bus),
            Err(error) => {
                eprintln!("vstack: another one runs already, or there is no D-Bus: {error}");
                std::process::exit(1);
            }
        }
        if !is_background {
            news.send(News::Tray(Picked::Home, token));
        }
        Ok(Box::new(Gnome {
            folders: folders::folders(),
            news,
            pause,
            searches,
            looks: Arc::default(),
            has_extension,
            clipboard: Mutex::default(),
        }))
    })
}
