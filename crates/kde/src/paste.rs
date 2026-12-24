//! Presses the paste keys in the focused window. KDE only allows this, and only tells which app is
//! focused, if our desktop file asks for it.

use std::collections::HashMap;
use std::path::PathBuf;
use std::{env, fs};

use smithay_client_toolkit::dispatch2::Dispatch2;
use smithay_client_toolkit::reexports::client::backend::ObjectId;
use smithay_client_toolkit::reexports::client::globals::GlobalList;
use smithay_client_toolkit::reexports::client::{Connection, Proxy, QueueHandle};
use wayland_protocols_plasma::fake_input::client::org_kde_kwin_fake_input::OrgKdeKwinFakeInput;
use wayland_protocols_plasma::plasma_window_management::client::{
    org_kde_plasma_window::{self, OrgKdePlasmaWindow},
    org_kde_plasma_window_management::{self, OrgKdePlasmaWindowManagement},
};

use crate::desktop::{Desktop, Quiet};

// Physical keys (evdev), so pasting works in every layout.
const LEFT_CTRL: u32 = 29;
const LEFT_SHIFT: u32 = 42;
const V: u32 = 47;
const ACTIVE: u32 = 1;

pub struct Paster {
    keyboard: Option<OrgKdeKwinFakeInput>,
    windows: HashMap<ObjectId, Window>,
    /// The window that had the focus when the popup opened.
    remembered: Option<OrgKdePlasmaWindow>,
}

#[derive(Default)]
struct Window {
    /// Missing until the first event.
    window: Option<OrgKdePlasmaWindow>,
    app: String,
    active: bool,
}

impl Paster {
    pub fn new(globals: &GlobalList, qh: &QueueHandle<Desktop>) -> Self {
        let keyboard: Option<OrgKdeKwinFakeInput> = globals.bind(qh, 4..=5, Quiet).ok();
        match &keyboard {
            Some(keyboard) => keyboard.authenticate("Vstack".into(), "Paste the copy you choose".into()),
            None => eprintln!(
                "vstack-kde: KDE doesn't allow pasting. Is io.github.MoatazTabl.Vstack.desktop installed?"
            ),
        }
        // It keeps reporting windows by itself.
        let _: Result<OrgKdePlasmaWindowManagement, _> = globals.bind(qh, 13..=16, Windows);
        Self { keyboard, windows: HashMap::new(), remembered: None }
    }

    /// The id of the app that has the focus.
    fn app(&self) -> Option<&str> {
        self.windows.values().find(|window| window.active).map(|window| window.app.as_str())
    }

    /// Its name, or its id if it has none. This is where a new copy most likely comes from: Wayland
    /// doesn't tell.
    pub fn app_name(&self) -> String {
        let Some(app) = self.app() else { return String::new() };
        let entry = desktop_entry(app);
        let name =
            entry.as_deref().and_then(|entry| entry.lines().find_map(|line| line.strip_prefix("Name=")));
        name.unwrap_or(app).trim().to_string()
    }

    pub fn remember(&mut self) {
        let active = self.windows.values().find(|window| window.active);
        self.remembered = active.and_then(|window| window.window.clone());
    }

    /// Give the focus back. KDE only does that by itself if the popup was on the same screen.
    pub fn restore(&mut self) {
        let window = self.remembered.take().filter(|window| self.windows.contains_key(&window.id()));
        if let Some(window) = window {
            window.set_state(ACTIVE, ACTIVE);
        }
    }

    pub fn paste(&self) {
        let Some(keyboard) = &self.keyboard else { return };
        let app = self.app();
        let keys: &[u32] =
            if app.is_some_and(is_terminal) { &[LEFT_CTRL, LEFT_SHIFT, V] } else { &[LEFT_CTRL, V] };
        keys.iter().for_each(|&key| keyboard.keyboard_key(key, 1));
        keys.iter().rev().for_each(|&key| keyboard.keyboard_key(key, 0));
    }
}

fn desktop_entry(app: &str) -> Option<String> {
    let data = env::var("XDG_DATA_DIRS").ok().filter(|folders| !folders.is_empty());
    let data = data.unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let own = env::home_dir().map(|home| home.join(".local/share"));
    own.into_iter()
        .chain(data.split(':').map(PathBuf::from))
        .find_map(|folder| fs::read_to_string(folder.join(format!("applications/{app}.desktop"))).ok())
}

fn is_terminal(app: &str) -> bool {
    desktop_entry(app).is_some_and(|entry| {
        let categories = entry.lines().find_map(|line| line.strip_prefix("Categories="));
        categories.is_some_and(|list| list.split(';').any(|name| name == "TerminalEmulator"))
    })
}

struct Windows;
struct Details;

impl Dispatch2<OrgKdePlasmaWindowManagement, Desktop> for Windows {
    fn event(
        &self,
        _: &mut Desktop,
        manager: &OrgKdePlasmaWindowManagement,
        event: org_kde_plasma_window_management::Event,
        _: &Connection,
        qh: &QueueHandle<Desktop>,
    ) {
        if let org_kde_plasma_window_management::Event::WindowWithUuid { uuid, .. } = event {
            manager.get_window_by_uuid(uuid, qh, Details);
        }
    }
}

impl Dispatch2<OrgKdePlasmaWindow, Desktop> for Details {
    fn event(
        &self,
        desktop: &mut Desktop,
        window: &OrgKdePlasmaWindow,
        event: org_kde_plasma_window::Event,
        _: &Connection,
        _: &QueueHandle<Desktop>,
    ) {
        use org_kde_plasma_window::Event;
        let windows = &mut desktop.paster.windows;
        match event {
            Event::AppIdChanged { app_id } => windows.entry(window.id()).or_default().app = app_id,
            Event::StateChanged { flags } => {
                let known = windows.entry(window.id()).or_default();
                known.window = Some(window.clone());
                known.active = flags & ACTIVE != 0;
            }
            Event::Unmapped => {
                windows.remove(&window.id());
                window.destroy();
            }
            _ => {}
        }
    }
}
