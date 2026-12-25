//! Presses the paste keys in the focused window. KDE only allows this, and only tells which app is
//! focused, if our desktop file asks for it.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use smithay_client_toolkit::dispatch2::Dispatch2;
use smithay_client_toolkit::reexports::client::backend::ObjectId;
use smithay_client_toolkit::reexports::client::globals::GlobalList;
use smithay_client_toolkit::reexports::client::{Connection, Proxy, QueueHandle};
use wayland_protocols_plasma::fake_input::client::org_kde_kwin_fake_input::OrgKdeKwinFakeInput;
use wayland_protocols_plasma::plasma_window_management::client::{
    org_kde_plasma_window::{self, OrgKdePlasmaWindow},
    org_kde_plasma_window_management::{self, OrgKdePlasmaWindowManagement},
};

use crate::apps;
use crate::desktop::{Desktop, Quiet};

// Physical keys (evdev), so pasting works in every layout.
const LEFT_CTRL: u32 = 29;
const LEFT_SHIFT: u32 = 42;
const V: u32 = 47;
const ACTIVE: u32 = 1;
const HIDING: Duration = Duration::from_millis(500);
/// Qt apps ignore shortcuts that arrive together with the focus.
const SETTLE: Duration = Duration::from_millis(40);
/// KDE gives the focus back at once, unless something else took it or the window is gone.
const PATIENCE: Duration = Duration::from_millis(1500);

/// Where something was copied.
#[derive(Default)]
pub struct App {
    /// Its id if it has no name.
    pub name: String,
    /// Also the one that had the focus just before.
    pub id: String,
}

pub struct Paster {
    keyboard: Option<OrgKdeKwinFakeInput>,
    windows: HashMap<ObjectId, Window>,
    /// The app that had the focus before, and when it lost that.
    before: Option<(String, Instant)>,
    /// The window that had the focus when the popup opened.
    remembered: Option<OrgKdePlasmaWindow>,
    /// Since when a paste waits for it.
    waiting: Instant,
}

/// What to do about a paste that waits.
#[derive(Debug, PartialEq)]
pub enum Step {
    Wait,
    Press,
    /// Another window would get the keys.
    GiveUp,
}

/// The window that is pasted into.
enum Target {
    /// None had the focus, only something like the desktop or a search bar. KDE tells nothing about those.
    Unknown,
    Closed,
    Unfocused,
    /// Since then.
    Focused(Instant),
}

#[derive(Default)]
struct Window {
    /// Missing until the first event.
    window: Option<OrgKdePlasmaWindow>,
    app: String,
    /// Since when it has the focus.
    active: Option<Instant>,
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
        Self { keyboard, windows: HashMap::new(), before: None, remembered: None, waiting: Instant::now() }
    }

    /// The id of the app that has the focus.
    fn app(&self) -> Option<&str> {
        self.windows.values().find(|window| window.active.is_some()).map(|window| window.app.as_str())
    }

    /// Where a new copy most likely comes from: Wayland doesn't tell.
    pub fn source(&self) -> App {
        let ids = self.ids();
        let id = ids.last().copied().unwrap_or_default();
        let entry = apps::entry(id);
        let name = entry.as_deref().and_then(|entry| apps::value(entry, "Name")).unwrap_or(id).trim().into();
        App { name, id: ids.join(" ") }
    }

    /// The apps that a new copy may come from, the most likely one last.
    fn ids(&self) -> Vec<&str> {
        // Some password managers hide first, and copy then.
        let before = self.before.as_ref().filter(|(_, time)| time.elapsed() < HIDING);
        before.map(|(id, _)| id.as_str()).into_iter().chain(self.app()).collect()
    }

    /// Whether a new copy may come from one of these. Their ids are in small letters.
    pub fn comes_from(&self, apps: &HashSet<String>) -> bool {
        !apps.is_empty() && self.ids().iter().any(|id| apps.contains(&id.to_lowercase()))
    }

    /// The ids of the apps that have a window.
    pub fn running(&self) -> Vec<String> {
        self.windows.values().map(|window| window.app.clone()).collect()
    }

    pub fn remember(&mut self) {
        let active = self.windows.values().find(|window| window.active.is_some());
        self.remembered = active.and_then(|window| window.window.clone());
    }

    /// Give the focus back. KDE only does that by itself if the popup was on the same screen.
    pub fn restore(&mut self) {
        let window = self.remembered.as_ref().filter(|window| self.windows.contains_key(&window.id()));
        if let Some(window) = window {
            window.set_state(ACTIVE, ACTIVE);
        }
    }

    /// A paste begins to wait for the focus.
    pub fn wait(&mut self) {
        self.waiting = Instant::now();
    }

    pub fn step(&self, now: Instant) -> Step {
        let target = match &self.remembered {
            None => Target::Unknown,
            Some(window) => match self.windows.get(&window.id()) {
                None => Target::Closed,
                Some(Window { active: None, .. }) => Target::Unfocused,
                Some(Window { active: Some(since), .. }) => Target::Focused(*since),
            },
        };
        step(target, self.waiting, now)
    }

    pub fn press(&self) {
        let Some(keyboard) = &self.keyboard else { return };
        let app = self.app();
        let keys: &[u32] =
            if app.is_some_and(is_terminal) { &[LEFT_CTRL, LEFT_SHIFT, V] } else { &[LEFT_CTRL, V] };
        keys.iter().for_each(|&key| keyboard.keyboard_key(key, 1));
        keys.iter().rev().for_each(|&key| keyboard.keyboard_key(key, 0));
    }
}

fn step(target: Target, waiting: Instant, now: Instant) -> Step {
    let press = |since: Instant| if now >= since + SETTLE { Step::Press } else { Step::Wait };
    match target {
        Target::Unknown => press(waiting),
        Target::Closed => Step::GiveUp,
        Target::Unfocused => {
            if now >= waiting + PATIENCE {
                Step::GiveUp
            } else {
                Step::Wait
            }
        }
        // It may have it since before the popup opened, if KDE never took it away.
        Target::Focused(since) => press(since.max(waiting)),
    }
}

fn is_terminal(app: &str) -> bool {
    apps::entry(app).is_some_and(|entry| {
        let categories = apps::value(&entry, "Categories");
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
                let active = flags & ACTIVE != 0;
                if known.active.is_some() && !active {
                    desktop.paster.before = Some((known.app.clone(), Instant::now()));
                }
                known.active = active.then(|| known.active.unwrap_or_else(Instant::now));
            }
            Event::Unmapped => {
                if let Some(known) = windows.remove(&window.id()).filter(|known| known.active.is_some()) {
                    desktop.paster.before = Some((known.app, Instant::now()));
                }
                window.destroy();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_only_pressed_in_the_window_from_before() {
        let start = Instant::now();
        let at = |milliseconds| start + Duration::from_millis(milliseconds);
        let step = |target, now| step(target, start, at(now));
        assert_eq!(step(Target::Unfocused, 1000), Step::Wait, "a slow computer");
        assert_eq!(step(Target::Unfocused, 1500), Step::GiveUp);
        assert_eq!(step(Target::Closed, 0), Step::GiveUp);
        assert_eq!(step(Target::Focused(at(1000)), 1010), Step::Wait, "the app has to notice");
        assert_eq!(step(Target::Focused(at(1000)), 1040), Step::Press);
        assert_eq!(step(Target::Focused(at(1490)), 1530), Step::Press, "just in time");
        assert_eq!((step(Target::Unknown, 10), step(Target::Unknown, 40)), (Step::Wait, Step::Press));
        let before = start.checked_sub(Duration::from_secs(1)).unwrap();
        assert_eq!(
            (step(Target::Focused(before), 10), step(Target::Focused(before), 40)),
            (Step::Wait, Step::Press)
        );
    }
}
