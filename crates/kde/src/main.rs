//! Vstack for KDE Plasma on Wayland. What it does is in `vstack-app`, and the interface is in `ui/`.

mod apps;
mod bus;
mod clipboard;
mod desktop;
mod graphics;
mod paste;
mod pointer;
mod shortcut;
mod state;
mod tray;

use std::fs::File;
use std::process::ExitCode;
use std::sync::mpsc::{self, Sender};

use smithay_client_toolkit::reexports::calloop::channel;
use vstack_app::{App, Folders, Mailbox, Order, Request, Start, System};

struct Kde {
    folders: Folders,
    news: Mailbox,
    orders: channel::Sender<Order>,
    requests: Sender<Request>,
    pointer: Sender<()>,
    tray: Sender<()>,
}

/// Nobody listens to these any more while the program ends.
impl System for Kde {
    fn order(&self, order: Order) {
        let _ = self.orders.send(order);
    }

    fn request(&self, request: Request) {
        let _ = self.requests.send(request);
    }

    fn find_pointer(&self) {
        let _ = self.pointer.send(());
    }

    fn pause_changed(&self) {
        let _ = self.tray.send(());
    }

    fn notify(&self, text: &str) {
        bus::notify(text);
    }

    fn open_link(&self, address: String, token: String) {
        bus::open_link(address, token);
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
        bus::image(id)
    }

    fn thumbnail(&self, id: &str) -> Option<Vec<u8>> {
        bus::thumbnail(id)
    }

    fn folders(&self) -> &Folders {
        &self.folders
    }
}

fn start(start: Start, folders: Folders) -> Result<Box<dyn System>, String> {
    let Start { news, pause, excluded, searches, .. } = start;
    let orders = desktop::start(pause.clone(), &excluded, news.clone())
        .map_err(|error| format!("KDE's clipboard can't be used: {error}"))?;
    let (requests, requested) = mpsc::channel();
    let pointer = pointer::start(news.clone());
    bus::start(requested, searches, news.clone());
    shortcut::watch(news.clone());
    let tray = tray::start(pause, news.clone());
    Ok(Box::new(Kde { folders, news, orders, requests, pointer, tray }))
}

fn main() -> ExitCode {
    graphics::choose();
    vstack_app::run(&state::folders(), |begin| start(begin, state::folders()))
}
