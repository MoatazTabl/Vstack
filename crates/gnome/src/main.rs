//! The window with all modules for GNOME, or any desktop on Linux that has no version of its own. The clipboard is an
//! extension of GNOME Shell, in `extension/`: only that can show something beside the pointer.
//!
//!     vstack-gnome                 open the window, also if it runs already
//!     vstack-gnome --background    only count the use of the network, if the user wants that
#![cfg(target_os = "linux")]

use std::fs::File;
use std::process::{Command, ExitCode};
use std::thread;

use vstack_app::modules::Module;
use vstack_app::network::Meter;
use vstack_app::settings::{Settings, Theme};
use vstack_app::system::Identify;
use vstack_app::{App, Folders, Mailbox, News, Order, Picked, Request, Start, System};
use vstack_linux::{apps, folders, session, speed, traffic};
use zbus::{Connection, block_on, interface};

/// Only one runs, and this is how others find it.
const NAME: &str = "io.github.MoatazTabl.Vstack.Toolbelt";
const PATH: &str = "/io/github/MoatazTabl/Vstack/Toolbelt";
const EXTENSION: &str = "org.gnome.shell.extensions.vstack";
const INTERFACE: &str = "org.gnome.desktop.interface";

struct Gnome {
    folders: Folders,
}

/// What belongs to the clipboard is never asked for here, see `has_clipboard`.
impl System for Gnome {
    fn switch(&self, _: Module, _: bool, _: &Settings) -> Result<(), String> {
        Ok(())
    }
    fn order(&self, _: Order) {}
    fn request(&self, _: Request) {}
    fn find_pointer(&self) {}
    fn pause_changed(&self) {}
    fn ask_shortcut(&self) {}
    fn change_shortcut(&self, _: i32, _: bool) {}
    fn image(&self, _: &str) -> Option<(String, File)> {
        None
    }
    fn thumbnail(&self, _: &str) -> Option<Vec<u8>> {
        None
    }

    fn notify(&self, text: &str) {
        session::notify(text);
    }

    fn open_link(&self, address: String, token: String) {
        session::open_link(address, token);
    }

    /// It is in the list of apps instead.
    fn has_tray(&self) -> bool {
        true
    }

    fn is_calm(&self) -> bool {
        setting(INTERFACE, "enable-animations").as_deref() == Some("false")
    }

    fn is_light(&self) -> bool {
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
        false
    }

    fn test_speed(&self, hear: &mut dyn FnMut(&str) -> bool) -> Result<(), String> {
        speed::test(hear)
    }

    /// The popup has the same colours.
    fn changed(&self, settings: &Settings) {
        let theme = match settings.theme {
            Theme::System => "system",
            Theme::Light => "light",
            Theme::Dark => "dark",
        };
        for (key, value) in [("theme", theme), ("pack", &settings.pack)] {
            // The extension may not be installed.
            if setting(EXTENSION, key).is_some_and(|now| now != value) {
                let _ = Command::new("gsettings").args(["set", EXTENSION, key, value]).status();
            }
        }
    }

    /// Without the network there is nothing to do until the window is opened again.
    fn closed(&self, settings: &Settings) {
        if !settings.modules.network {
            std::process::exit(0);
        }
    }
}

/// One of GNOME's settings, or nothing if there is no such one.
fn setting(schema: &str, key: &str) -> Option<String> {
    let output = Command::new("gsettings").args(["get", schema, key]).output().ok()?;
    let value = String::from_utf8(output.stdout).ok()?;
    output.status.success().then(|| value.trim().trim_matches('\'').to_string())
}

/// The preferences of the extension have the colours too, and those may have changed.
fn follow_extension(folders: &Folders) {
    let mut settings = Settings::read(folders.settings.as_deref());
    let theme = match setting(EXTENSION, "theme").as_deref() {
        Some("light") => Theme::Light,
        Some("dark") => Theme::Dark,
        Some(_) => Theme::System,
        None => return,
    };
    let pack = setting(EXTENSION, "pack").unwrap_or_else(|| settings.pack.clone());
    if (settings.theme, &settings.pack) != (theme, &pack) {
        (settings.theme, settings.pack) = (theme, pack);
        if let Err(error) = settings.write(folders.settings.as_deref()) {
            eprintln!("vstack: the settings can't be saved: {error}");
        }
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

/// Wait for others that want the window. Ends this program if there is one already.
async fn serve(news: Mailbox) -> zbus::Result<()> {
    let bus = zbus::connection::Builder::session().serve_at(PATH, Toolbelt { news }).name(NAME);
    let _bus = bus.build().await?;
    std::future::pending().await
}

fn main() -> ExitCode {
    let is_background = std::env::args().skip(1).any(|argument| argument == "--background");
    let token = std::env::var("XDG_ACTIVATION_TOKEN").unwrap_or_default();
    let folders = folders::folders();
    if is_background {
        if !Settings::read(folders.settings.as_deref()).modules.network {
            return ExitCode::SUCCESS;
        }
    } else if block_on(open_other(&token)) {
        return ExitCode::SUCCESS;
    }
    follow_extension(&folders);
    vstack_app::run(&folders, |Start { news, .. }| {
        let served = news.clone();
        thread::spawn(move || {
            if let Err(error) = block_on(serve(served)) {
                eprintln!("vstack: another one runs already, or there is no D-Bus: {error}");
                std::process::exit(1);
            }
        });
        if !is_background {
            news.send(News::Tray(Picked::Home, token));
        }
        Ok(Box::new(Gnome { folders: folders::folders() }))
    })
}
