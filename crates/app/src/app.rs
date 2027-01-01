//! The shell around the modules: the settings, the updates and the first start, and which modules are on. What
//! belongs to a module is passed on to it.

use crate::{tr, words};
use std::path::Path;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

use serde::Deserialize;
use serde_json::{Value, json};
use vstack_logic::files;
use vstack_logic::pause::Pause;
use vstack_logic::shelf::Shelf;
use vstack_logic::state;
use vstack_logic::usage::Limits as NetworkLimits;

use crate::clipboard::{self, Clipboard, ForShelf};
use crate::copy;
use crate::icons::Icons;
use crate::modules::Module;
use crate::network::Network;
use crate::settings::{Settings, Theme, own_packs};
use crate::share::{self, Came, Load, Mode, Place, Share};
use crate::shelf::Saved;
use crate::system::{Act, System as Monitor, View};
use crate::{Hides, Limits, Mailbox, News, Order, Picked, Request, Showing, Update, Wish, system};

pub struct App {
    inbox: mpsc::Receiver<News>,
    /// Brings news from threads that are started here.
    mailbox: Mailbox,
    /// The number of the latest search.
    searches: Arc<AtomicU64>,
    pause: Arc<Mutex<Pause>>,
    settings: Settings,
    /// Whether the first start still has to be shown.
    is_new: bool,
    /// Of the excluded apps.
    icons: Icons,
    /// What is known about new versions.
    update: Update,
    /// For the interface.
    messages: Vec<Value>,
    /// Nothing while the module is off.
    clipboard: Option<Clipboard>,
    network: Option<Network>,
    system: Option<Monitor>,
    devices_scan: u64,
    devices: crate::device_log::Devices,
    /// Only while its module is on.
    shelf: Option<Saved>,
    share: Option<Share>,
    /// The last window was closed while something was still sent or received, which would end with this program.
    wants_end: bool,
    autostart_scan: u64,
    scanning_autostart: bool,
    resources: crate::resources::Resources,
    /// Whether the page of the network can be seen. It also measures for that of the system.
    shows_network: bool,
}

/// What the interface asks for, apart from what `clipboard::Call` has.
#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "lowercase")]
enum Call {
    /// From the settings.
    Set {
        #[serde(flatten)]
        settings: Settings,
    },
    Limits {
        limits: Limits,
    },
    Secrets {
        hide: bool,
    },
    Codes {
        hide: bool,
    },
    /// Tell the settings how much is used now.
    Refresh,
    /// Open the settings. The token lets them come to the front.
    Settings {
        token: String,
    },
    /// Show again what the first start shows.
    Welcome,
    /// The user has seen that.
    Welcomed,
    /// Use these keys to open the popup, even if they do something else already with `force`.
    Shortcut {
        key: i32,
        force: bool,
    },
    /// Ask for the apps that can be excluded.
    Apps,
    /// Never save copies from an app, or save them again.
    Exclude {
        app: crate::App,
        exclude: bool,
    },
    /// Turn a module on or off.
    Module {
        module: Module,
        on: bool,
    },
    /// Open the window with all modules.
    Home,
    /// Show the shelf.
    Shelf,
    /// Put files or a text on it, as they were dropped.
    ShelfAdd {
        #[serde(default)]
        paths: Vec<String>,
        #[serde(default)]
        text: String,
    },
    /// Put a copy of the clipboard on it.
    Shelve {
        id: String,
    },
    ShelfRemove {
        ids: Vec<u64>,
    },
    ShelfClear,
    ShelfUndo,
    /// Keep it when the shelf is cleared, or not any more.
    ShelfPin {
        ids: Vec<u64>,
    },
    /// Show the files of a stack one by one.
    ShelfSplit {
        stack: u64,
    },
    /// Show another shelf.
    ShelfTab {
        id: u64,
    },
    ShelfNewTab,
    ShelfCloseTab,
    /// These were dragged away to be moved. Those that are gone leave the shelf.
    ShelfMoved {
        ids: Vec<u64>,
    },
    /// Another app took these.
    ShelfLeft {
        ids: Vec<u64>,
    },
    /// How the shelf can be opened, and whether what is dragged out leaves it.
    ShelfOptions {
        keys: bool,
        edge: bool,
        tidy: bool,
    },
    /// Put something from the shelf on the clipboard.
    ShelfCopy {
        ids: Vec<u64>,
    },
    /// Whether other devices can be seen there.
    Share {
        place: Place,
        visible: bool,
    },
    /// Whether others may ask to send something.
    ShareMode {
        mode: Mode,
    },
    /// How this computer is called there.
    ShareName {
        name: String,
    },
    /// Pick a device for a copy of the clipboard.
    ShareCopy {
        id: String,
        token: String,
    },
    /// The same for what is on the shelf.
    ShareHeld {
        ids: Vec<u64>,
    },
    /// It is a password, but send it.
    ShareAllow,
    /// Send what was dropped on a device, or what waits.
    ShareSend {
        to: String,
        #[serde(default)]
        paths: Vec<String>,
        #[serde(default)]
        text: String,
    },
    /// Choose files for a device.
    SharePick {
        to: String,
    },
    SharePin {
        id: u64,
        pin: String,
    },
    ShareCancel {
        id: u64,
    },
    ShareAnswer {
        id: u64,
        accept: bool,
    },
    /// Choose the folder for what comes, or for only one transfer, which is accepted then. The number of that is
    /// never 0.
    SharePickFolder {
        id: u64,
    },
    /// It was chosen, or the downloads if it is empty.
    ShareFolder {
        id: u64,
        path: String,
    },
    /// Put the card about something that came away.
    ShareHide {
        id: u64,
    },
    /// Show what came in the file manager.
    ShareShow {
        id: u64,
    },
    Extension {
        enable: bool,
    },
    /// Whether the page of the network module can be seen.
    Network {
        visible: bool,
    },
    /// Tell how much of it was used in so many days, or on one of them, with the graph of all or of an app.
    Usage {
        days: i64,
        day: Option<i64>,
        app: Option<String>,
    },
    /// When to warn about that.
    Warn {
        limits: NetworkLimits,
    },
    /// Save it as a table.
    Table,
    /// Whether the page of the system module can be seen.
    System {
        visible: bool,
    },
    Devices {
        scan: bool,
        /// The screens, which only the interface knows about.
        #[serde(default)]
        displays: Vec<Value>,
    },
    /// Ask whether hardware came or went since the last time.
    DevicesStamp,
    /// Give a device a name of one's own, or take it back with an empty one.
    DeviceName {
        key: String,
        name: String,
    },
    /// Whether to watch for devices also while their page is closed.
    DeviceWatch {
        on: bool,
    },
    /// Forget what came and went.
    DevicesClear,
    /// Take out a drive safely.
    DeviceEject {
        id: String,
    },
    /// Measure how fast a drive writes and reads, a little or in full.
    DriveTest {
        id: String,
        full: bool,
    },
    DriveTestStop,
    DevicesReport {
        report: Value,
        format: crate::device_report::Format,
    },
    Autostart {
        scan: bool,
        action: Option<(String, vstack_monitor::Task)>,
    },
    Resources {
        record: Option<bool>,
        at: Option<u64>,
        #[serde(default)]
        clear: bool,
    },
    /// What to show there, and how often to look, in milliseconds.
    View {
        #[serde(flatten)]
        view: View,
        paused: bool,
        every: u64,
    },
    /// Do something to programs, which are given by number and start.
    Act {
        what: Act,
        programs: Vec<(u32, u64)>,
    },
    ShowExecutable {
        path: std::path::PathBuf,
    },
    /// The last window was closed.
    Closed,
    /// Delete all of that.
    Forget,
    /// Ask for the permission to see which apps use it, on Windows.
    NetworkApps,
    /// Start a speed test, or end it.
    Test {
        start: bool,
    },
    /// Look for a new version.
    Look,
    /// Get and install it.
    Update,
}

/// Any of them.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Asked {
    Shell(Call),
    Clipboard(clipboard::Call),
}

impl App {
    /// The system has started the modules that are on.
    pub fn new(
        inbox: mpsc::Receiver<News>,
        mailbox: Mailbox,
        searches: Arc<AtomicU64>,
        pause: Arc<Mutex<Pause>>,
        settings: Settings,
    ) -> Self {
        let mut app = Self {
            inbox,
            mailbox,
            searches,
            pause,
            settings,
            is_new: system().folders().state("welcomed").is_some_and(|file| !file.exists()),
            icons: Icons::default(),
            update: Update::default(),
            messages: Vec::new(),
            clipboard: None,
            network: None,
            system: None,
            devices_scan: 0,
            devices: Default::default(),
            shelf: None,
            share: None,
            wants_end: false,
            autostart_scan: 0,
            scanning_autostart: false,
            resources: crate::resources::Resources::default(),
            shows_network: false,
        };
        app.shelf = app.settings.modules.shelf.then(Saved::open);
        app.messages.push(app.colors());
        app.show_shelf(false);
        app.watch_shelf();
        app.share = app.settings.modules.share.then(|| Share::new(app.mailbox.clone(), &app.settings));
        app.show_share();
        app.messages.push(app.shown());
        if app.settings.modules.clipboard && system().has_clipboard() {
            app.clipboard = Some(app.new_clipboard());
        }
        if app.settings.modules.network {
            app.network = Some(Network::new(app.mailbox.clone(), app.settings.limits));
        }
        app.system = app.settings.modules.system.then(Monitor::default);
        app.resources.record(app.settings.modules.system && app.settings.resource_history);
        if app.settings.modules.devices {
            app.devices.start(&app.mailbox);
        }
        app.show_network();
        app
    }

    fn new_clipboard(&self) -> Clipboard {
        Clipboard::new(self.mailbox.clone(), self.searches.clone(), self.pause.clone())
    }

    /// For the interface, once.
    pub fn take_messages(&mut self) -> Vec<Value> {
        let mut messages = std::mem::take(&mut self.messages);
        messages.extend(self.clipboard.iter_mut().flat_map(Clipboard::take_messages));
        messages
    }

    pub fn news(&mut self) {
        let mut changed = false;
        while let Ok(news) = self.inbox.try_recv() {
            changed |= self.hear(news);
        }
        if let Some(clipboard) = self.clipboard.as_mut().filter(|_| changed) {
            clipboard.show(false);
        }
    }

    /// Returns whether the list of the clipboard is different now.
    fn hear(&mut self, news: News) -> bool {
        match news {
            News::Pointer(x, y, is_covered) => {
                let is_quiet = is_covered && self.settings.quiet;
                if self.settings.drop && !is_quiet && self.clipboard.is_some() {
                    self.messages.push(json!({"copied": [x, y], "calm": self.is_calm()}));
                }
            }
            News::Open => {
                let (calm, light) = (self.is_calm(), self.is_light());
                match &mut self.clipboard {
                    Some(clipboard) => clipboard.open(calm, light),
                    None => self.refresh_settings(Showing::Home(String::new())), // from the tray: there is no popup
                }
            }
            News::Limits(showing, known) => self.show_settings(showing, known),
            News::Tray(Picked::Settings, token) => self.open_settings(token),
            News::Tray(Picked::Home, token) => self.open(Showing::Home(token)),
            News::Tray(Picked::Update, _) => self.update(),
            News::Tray(Picked::Shelf, token) if self.shelf.is_none() => self.open(Showing::Home(token)),
            News::Tray(Picked::Shelf, _) => self.show_shelf(true),
            News::Traffic(number, speeds) => {
                if self.network.as_ref().is_some_and(|network| network.is_current(number)) {
                    self.resources.traffic(Some(&speeds));
                    if let Some(monitor) = &self.system {
                        monitor.hear(Some(&speeds));
                    }
                    self.messages.push(json!({"traffic": speeds}));
                }
            }
            News::Monitor(number, shown) => {
                if self.system.as_ref().is_some_and(|monitor| monitor.is_current(number)) {
                    self.messages.push(json!({"monitor": shown}));
                }
            }
            News::Devices(number, shown) => {
                if self.settings.modules.devices
                    && let Some(shown) = self.devices.hear(number, self.devices_scan, shown)
                {
                    self.messages.push(json!({"devices": shown}));
                }
            }
            News::Ejected(id, name, result) => {
                let message = match &result {
                    Ok(()) => tr!("%1 can be removed now.", &name),
                    Err(error) => tr!("%1 could not be ejected: %2", &name, error),
                }
                .to_string();
                system().notify(&message);
                if let Some(shown) = self.devices.ejected(&id, result.is_ok(), message) {
                    self.messages.push(json!({"devices": shown}));
                }
            }
            News::DriveTest(test) => {
                if matches!(test["phase"].as_str(), Some("done" | "stopped" | "failed")) {
                    self.devices.tested();
                }
                self.messages.push(json!({"driveTest": test}));
            }
            News::Autostart(number, shown) => {
                self.scanning_autostart = false;
                if self.settings.modules.system && self.autostart_scan == number {
                    self.messages.push(json!({"autostart": shown}));
                }
            }
            News::Acted(trouble) => self.messages.push(json!({"acted": trouble})),
            News::Usage(usage) => self.messages.push(json!({"usage": usage})),
            News::SpeedTest(test, step) => {
                if let Some(network) = &mut self.network {
                    network.hear(&test, step);
                    self.messages.push(json!({"speedTest": network.shown_test()}));
                }
            }
            News::Share(number, told) => self.hear_share(number, told),
            News::ShareFolder(id, path) => self.share_folder(id, path),
            News::ShareFiles(to, paths) => {
                self.share_with(&to, (!paths.is_empty()).then_some(Load::Files(paths)))
            }
            News::Tray(picked, _) => {
                if let Some(clipboard) = &mut self.clipboard {
                    clipboard.tray(picked);
                }
            }
            News::Shortcut(shortcut) => {
                self.messages.push(json!({"shortcut": shortcut}));
                if std::mem::take(&mut self.is_new) {
                    self.welcome();
                }
            }
            News::Running(ids) => {
                // In a thread, because it may read a file of each app.
                let news = self.mailbox.clone();
                thread::spawn(move || news.send(News::Apps(system().apps(&ids))));
            }
            News::Apps(apps) => self.messages.push(json!({"apps": apps})),
            News::Update(update) => {
                self.messages.push(json!({"update": update}));
                self.update = update;
            }
            // Some may still be on their way when a module is turned off.
            news => return self.clipboard.as_mut().is_some_and(|clipboard| clipboard.hear(news)),
        }
        false
    }

    pub fn call(&mut self, request: &Value) -> Value {
        match Asked::deserialize(request) {
            Ok(Asked::Shell(call)) => return self.answer(call),
            Ok(Asked::Clipboard(call)) => {
                return self.clipboard.as_mut().map_or(Value::Null, |clipboard| clipboard.call(call));
            }
            Err(_) => eprintln!("vstack: the interface asked for something unknown: {}", request["do"]),
        }
        Value::Null
    }

    fn answer(&mut self, call: Call) -> Value {
        match call {
            Call::Set { settings } => {
                // The apps and the modules have calls of their own.
                if settings.updates != self.settings.updates {
                    system().update(Wish::Choose(settings.updates));
                }
                self.settings = Settings {
                    excluded: std::mem::take(&mut self.settings.excluded),
                    modules: self.settings.modules,
                    shelf_keys: self.settings.shelf_keys,
                    shelf_edge: self.settings.shelf_edge,
                    shelf_tidy: self.settings.shelf_tidy,
                    share_always: self.settings.share_always,
                    share_name: std::mem::take(&mut self.settings.share_name),
                    share_last: std::mem::take(&mut self.settings.share_last),
                    share_folder: std::mem::take(&mut self.settings.share_folder),
                    resource_history: self.settings.resource_history,
                    limits: self.settings.limits,
                    ..settings
                };
                self.save_settings();
                let was_arabic = words::is_arabic();
                self.settings.language.speak();
                system().changed(&self.settings);
                self.messages.push(self.shown());
                self.messages.push(
                    json!({"calm": self.is_calm(), "light": self.is_light(), "pack": self.settings.pack}),
                );
                if was_arabic != words::is_arabic() {
                    self.refresh_settings(Showing::Update); // some of what they show comes from here
                    if let Some(clipboard) = &mut self.clipboard {
                        clipboard.show(false);
                    }
                }
            }
            Call::Settings { token } => self.open_settings(token),
            Call::Welcome => self.welcome(),
            Call::Welcomed => {
                if let Some(Err(error)) =
                    system().folders().state("welcomed").map(|file| state::write(&file, "1"))
                {
                    eprintln!("vstack: the state can't be saved: {error}");
                }
            }
            Call::Shortcut { key, force } => system().change_shortcut(key, force),
            Call::Apps => system().order(Order::Running),
            Call::Exclude { app, exclude } => {
                self.settings.exclude(app, exclude);
                self.save_settings();
                system().order(Order::Exclude(self.settings.excluded_ids()));
                let excluded = self.excluded();
                self.messages.push(json!({"excluded": excluded}));
            }
            Call::Module { module, on } => self.switch(module, on),
            Call::Home => self.open(Showing::Home(String::new())),
            Call::Shelf => self.show_shelf(true),
            Call::ShelfAdd { paths, text } => self.change_shelf(|shelf| {
                shelf.add_files(&paths);
                shelf.add_text(&text);
            }),
            Call::Shelve { id } => self.shelve(&id),
            Call::ShelfRemove { ids } => self.change_shelf(|shelf| shelf.remove(&ids)),
            Call::ShelfClear => self.change_shelf(Shelf::clear),
            Call::ShelfUndo => self.change_shelf(Shelf::undo),
            Call::ShelfPin { ids } => self.change_shelf(|shelf| shelf.pin(&ids)),
            Call::ShelfSplit { stack } => self.change_shelf(|shelf| shelf.split(stack)),
            Call::ShelfTab { id } => self.change_shelf(|shelf| shelf.show_tab(id)),
            Call::ShelfNewTab => self.change_shelf(Shelf::add_tab),
            Call::ShelfCloseTab => self.change_shelf(Shelf::close_tab),
            Call::ShelfMoved { ids } => self.change_shelf(|shelf| shelf.moved(&ids)),
            Call::ShelfLeft { ids } => self.shelf_left(&ids),
            Call::ShelfOptions { keys, edge, tidy } => {
                let settings = &mut self.settings;
                (settings.shelf_keys, settings.shelf_edge, settings.shelf_tidy) = (keys, edge, tidy);
                self.save_settings();
                self.watch_shelf();
                self.show_shelf(false);
            }
            Call::ShelfCopy { ids } => self.copy_from_shelf(&ids),
            Call::Share { place, visible } => self.change_share(|share| share.show(place, visible)),
            Call::ShareMode { mode } => {
                self.change_share(|share| share.receive(mode));
                self.settings.share_always = mode == Mode::Always;
                self.save_settings();
            }
            Call::ShareName { name } => {
                self.change_share(|share| share.rename(&name));
                self.settings.share_name = name.trim().into();
                self.save_settings();
            }
            Call::ShareCopy { id, token } => self.share_copy(&id, token),
            Call::ShareHeld { ids } => {
                let Some(saved) = &self.shelf else { return Value::Null };
                match saved.taken(&ids) {
                    (files, _) if !files.is_empty() => {
                        self.put_in_share(Load::Files(files), false, String::new());
                    }
                    (_, texts) if !texts.is_empty() => {
                        self.put_in_share(Load::Text(texts.join("\n")), false, String::new());
                    }
                    _ => {}
                }
            }
            Call::ShareAllow => self.change_share(Share::allow),
            Call::ShareSend { to, paths, text } => {
                let load = if !paths.is_empty() {
                    Some(Load::Files(paths))
                } else {
                    (!text.is_empty()).then_some(Load::Text(text))
                };
                self.share_with(&to, load);
            }
            Call::SharePick { to } => {
                let mailbox = self.mailbox.clone();
                system().pick_files(
                    false,
                    Box::new(move |paths| {
                        if !paths.is_empty() {
                            mailbox.send(News::ShareFiles(to, paths));
                        }
                    }),
                );
            }
            Call::SharePickFolder { id } => {
                let mailbox = self.mailbox.clone();
                system().pick_files(
                    true,
                    Box::new(move |paths| {
                        if let Some(path) = paths.into_iter().next() {
                            mailbox.send(News::ShareFolder(id, path));
                        }
                    }),
                );
            }
            Call::ShareFolder { id, path } => self.share_folder(id, path),
            Call::ShareHide { id } => self.change_share(|share| share.hide(id)),
            Call::SharePin { id, pin } => self.change_share(|share| share.send_with(id, pin)),
            Call::ShareCancel { id } => self.change_share(|share| share.cancel(id)),
            Call::ShareAnswer { id, accept } => self.change_share(|share| share.answer(id, accept, None)),
            Call::ShareShow { id } => {
                let paths = self.share.as_ref().map(|share| share.paths(id)).unwrap_or_default();
                if !paths.is_empty() {
                    system().show_files(paths, String::new());
                }
            }
            Call::Extension { enable } => {
                if enable && system().needs_extension() {
                    system().enable_extension();
                }
                self.refresh_settings(Showing::Update);
            }
            Call::Network { visible } => {
                self.shows_network = visible;
                self.show_network();
                if let Some(network) = &self.network {
                    self.messages.push(json!({"speedTest": network.shown_test()}));
                }
            }
            Call::Usage { days, day, app } => {
                if let Some(network) = &self.network {
                    network.show_usage(days, day, app);
                }
            }
            Call::Warn { limits } => {
                self.settings.limits = limits;
                self.save_settings();
                if let Some(network) = &self.network {
                    network.limit(limits);
                }
            }
            Call::Table => {
                if let Some(network) = &self.network {
                    network.save_table();
                }
            }
            Call::System { visible } => {
                if let Some(monitor) = &mut self.system {
                    monitor.show(visible, &self.mailbox);
                }
                self.show_network();
            }
            Call::Devices { scan, displays } => {
                self.devices_scan += 1;
                self.devices.look(scan, displays);
                if scan && self.settings.modules.devices {
                    let (number, news) = (self.devices_scan, self.mailbox.clone());
                    thread::spawn(move || news.send(News::Devices(number, vstack_monitor::devices())));
                }
            }
            Call::DevicesStamp => {
                if self.settings.modules.devices {
                    return json!(vstack_monitor::devices_stamp());
                }
            }
            Call::DeviceName { key, name } => {
                if self.settings.modules.devices
                    && let Some(shown) = self.devices.rename(key, &name)
                {
                    self.messages.push(json!({"devices": shown}));
                }
            }
            Call::DeviceWatch { on } => {
                if self.settings.modules.devices
                    && let Some(shown) = self.devices.watch(on, &self.mailbox)
                {
                    self.messages.push(json!({"devices": shown}));
                }
            }
            Call::DevicesClear => {
                if self.settings.modules.devices
                    && let Some(shown) = self.devices.clear()
                {
                    self.messages.push(json!({"devices": shown}));
                }
            }
            Call::DeviceEject { id } => {
                if self.settings.modules.devices
                    && let Some((name, shown)) = self.devices.ejecting(&id)
                {
                    let news = self.mailbox.clone();
                    thread::spawn(move || {
                        let result = vstack_monitor::eject(&id);
                        news.send(News::Ejected(id, name, result));
                    });
                    self.messages.push(json!({"devices": shown}));
                }
            }
            Call::DriveTest { id, full } => {
                if self.settings.modules.devices
                    && let Some((stop, ceiling)) = self.devices.testing(&id)
                {
                    let news = self.mailbox.clone();
                    thread::spawn(move || {
                        let tell = |test: &vstack_monitor::Test| {
                            let mut test = json!(test);
                            test["id"] = id.clone().into();
                            test
                        };
                        let done = vstack_monitor::speed_test(&id, full, ceiling, &stop, |test| {
                            news.send(News::DriveTest(tell(test)));
                        });
                        news.send(News::DriveTest(tell(&done)));
                    });
                }
            }
            Call::DriveTestStop => self.devices.stop_test(),
            Call::DevicesReport { report, format } => {
                if self.settings.modules.devices {
                    let message = match crate::device_report::save(&report, format) {
                        Ok(file) => tr!("Saved as %1", file.display()),
                        Err(error) => tr!("The device report could not be saved: %1", error),
                    };
                    system().notify(&message);
                }
            }
            Call::Autostart { scan, action } => {
                if !scan {
                    self.autostart_scan += 1;
                } else if self.settings.modules.system && !self.scanning_autostart {
                    self.autostart_scan += 1;
                    self.scanning_autostart = true;
                    let (number, news) = (self.autostart_scan, self.mailbox.clone());
                    thread::spawn(move || {
                        news.send(News::Autostart(number, vstack_monitor::autostart(action)))
                    });
                } else {
                    return json!({"started": false});
                }
                return json!({"started": true});
            }
            Call::Resources { record, at, clear } => {
                if !self.settings.modules.system {
                    return Value::Null;
                }
                if let Some(record) = record {
                    self.settings.resource_history = record;
                    self.resources.record(record);
                    self.show_network();
                    self.save_settings();
                }
                return self.resources.show(at, clear);
            }
            Call::View { view, paused, every } => {
                if let Some(monitor) = &self.system {
                    monitor.view(view, paused, every);
                }
            }
            Call::Act { what, programs } => {
                if let Some(monitor) = &self.system {
                    monitor.act(what, programs);
                }
            }
            Call::ShowExecutable { path } => {
                if self.system.as_ref().is_some_and(Monitor::is_visible)
                    && path.is_absolute()
                    && path.is_file()
                    && let Ok(path) = path.into_os_string().into_string()
                {
                    system().show_files(vec![path], String::new());
                }
            }
            Call::Closed => {
                self.wants_end = true;
                self.end_if_done();
            }
            Call::Forget => {
                if let Some(network) = &self.network {
                    network.clear();
                }
            }
            Call::NetworkApps => {
                if let Some(network) = &self.network {
                    network.show_apps();
                }
            }
            Call::Test { start } => {
                if let Some(network) = &mut self.network {
                    network.test(start);
                    self.messages.push(json!({"speedTest": network.shown_test()}));
                }
            }
            Call::Look => system().update(Wish::Look),
            Call::Update => self.update(),
            Call::Refresh => system().request(Request::Limits(Showing::Update)),
            Call::Secrets { hide } => system().request(Request::HideSecrets(hide)),
            Call::Codes { hide } => system().request(Request::HideCodes(hide)),
            Call::Limits { limits } => system().request(Request::SetLimits(limits)),
        }
        Value::Null
    }

    fn show_shelf(&mut self, open: bool) {
        if let Some(saved) = &self.shelf {
            let shown = saved.shown(open, self.clipboard.is_some(), &self.settings);
            self.messages.push(json!({"shelf": shown}));
        }
    }

    /// On GNOME the program ends with its last window, but not while something is sent or received.
    fn end_if_done(&mut self) {
        if self.wants_end && !self.share.as_ref().is_some_and(Share::needs_us) {
            self.wants_end = false;
            system().closed(&self.settings);
        }
    }

    fn show_share(&mut self) {
        let shown = self.share.as_ref().map(Share::shown);
        self.messages.push(json!({"share": shown}));
    }

    fn change_share(&mut self, change: impl FnOnce(&mut Share)) {
        if let Some(share) = &mut self.share {
            change(share);
            self.show_share();
            self.end_if_done();
        }
    }

    /// Send this to a device, or what waits if it is nothing.
    fn share_with(&mut self, to: &str, load: Option<Load>) {
        self.change_share(|share| share.send(to, load));
        if let Some(share) = self.share.as_ref().filter(|share| share.last() != self.settings.share_last) {
            self.settings.share_last = share.last().into();
            self.save_settings();
        }
    }

    fn share_folder(&mut self, id: u64, path: String) {
        if !path.is_empty() && !share::can_save_in(Path::new(&path)) {
            return system().notify(&tr!("Files can't be saved in %1.", path));
        }
        if id != 0 {
            return self.change_share(|share| share.answer(id, true, Some(path.into())));
        }
        self.change_share(|share| share.save_in(&path));
        self.settings.share_folder = path;
        self.save_settings();
    }

    fn hear_share(&mut self, number: u64, told: Option<vstack_logic::share::Told>) {
        let Some(share) = &mut self.share else { return };
        let (id, note) = match share.hear(number, told) {
            Some(Came::Text { id, from, text }) => (id, self.keep_text(&from, &text)),
            Some(Came::Files { id, paths }) => match &mut self.shelf {
                Some(saved) => {
                    saved.shelf.add_files(&paths);
                    saved.save();
                    let note = share.came_to(&paths, true);
                    self.show_shelf(false);
                    (id, note)
                }
                None => (id, share.came_to(&paths, false)),
            },
            None => (0, String::new()),
        };
        self.change_share(|share| share.note(id, note));
    }

    /// A text that came goes on the clipboard, or into a file if there is none. Returns what to tell about it.
    fn keep_text(&mut self, from: &str, text: &str) -> String {
        let offer = copy::text_item(text).map_err(|error| error.to_string());
        let kept = match (&mut self.clipboard, offer) {
            (Some(clipboard), Ok((item, files))) => {
                system().order(Order::Offer(item.clone(), files.clone(), false, false));
                // While copies aren't saved, this isn't either.
                if crate::lock(&self.pause).left().is_none() {
                    let app = copy::Origin { name: from.into(), id: String::new() };
                    clipboard.hear(News::Copied(copy::Copied { number: 0, item, files, app }));
                    clipboard.show(false);
                }
                Ok(tr!("On your clipboard").to_string())
            }
            (None, Ok(_)) => share::keep_text(text, &self.settings.share_folder)
                .map(|file| tr!("Saved as %1", file.display())),
            (_, Err(error)) => Err(error),
        };
        kept.unwrap_or_else(|error| tr!("The text could not be saved: %1", error))
    }

    fn share_copy(&mut self, id: &str, token: String) {
        let Some(clipboard) = self.clipboard.as_ref().filter(|_| self.share.is_some()) else { return };
        let (load, is_secret) = match clipboard.for_share(id) {
            Ok((ForShelf::Files(paths), is_secret)) => (Load::Files(paths), is_secret),
            Ok((ForShelf::Text(text), is_secret)) => (Load::Text(text), is_secret),
            Ok((ForShelf::Image(mime, file), is_secret)) => match share::keep_image(&mime, file) {
                Ok(path) => (Load::Files(vec![path]), is_secret),
                Err(error) => {
                    eprintln!("vstack: an image can't be sent: {error}");
                    return system().notify(tr!("The image could not be written to a file."));
                }
            },
            Err(reason) => return system().notify(reason),
        };
        self.put_in_share(load, is_secret, token);
    }

    /// Show the devices that this can go to. The token lets the window come to the front.
    fn put_in_share(&mut self, load: Load, is_secret: bool, token: String) {
        if self.share.is_some() {
            self.wants_end = false;
            self.change_share(|share| share.put(load, is_secret));
            self.messages.push(json!({"send": token}));
        }
    }

    fn watch_shelf(&self) {
        let (on, settings) = (self.shelf.is_some(), &self.settings);
        system().watch_shelf(on && settings.shelf_keys);
    }

    fn change_shelf(&mut self, change: impl FnOnce(&mut Shelf)) {
        if let Some(saved) = &mut self.shelf {
            change(&mut saved.shelf);
            saved.save();
            self.show_shelf(false);
        }
    }

    /// Take off what another app took, and close the shelf if that was all.
    fn shelf_left(&mut self, ids: &[u64]) {
        let Some(saved) = self.shelf.as_mut().filter(|_| self.settings.shelf_tidy) else { return };
        let done = saved.leave(ids);
        saved.save();
        let mut shown = saved.shown(false, self.clipboard.is_some(), &self.settings);
        shown["done"] = done.into();
        self.messages.push(json!({"shelf": shown}));
    }

    /// Put a copy on the shelf, and show that.
    fn shelve(&mut self, id: &str) {
        let (Some(clipboard), Some(saved)) = (&self.clipboard, &mut self.shelf) else { return };
        match clipboard.for_shelf(id) {
            Ok(ForShelf::Files(paths)) => saved.shelf.add_files(&paths),
            Ok(ForShelf::Text(text)) => saved.shelf.add_text(&text),
            Ok(ForShelf::Image(mime, file)) => {
                if let Err(error) = saved.keep_image(&mime, file) {
                    eprintln!("vstack: an image can't be put on the shelf: {error}");
                    system().notify(tr!("The image could not be written to a file."));
                }
            }
            Err(reason) => return system().notify(reason),
        }
        saved.save();
        self.show_shelf(true);
    }

    /// All the files among these, or else the texts below each other.
    fn copy_from_shelf(&self, ids: &[u64]) {
        let Some(saved) = &self.shelf else { return };
        let (files, texts) = saved.taken(ids);
        let offer = if !files.is_empty() {
            let uris: Vec<_> = files.iter().map(|path| vstack_logic::shelf::uri(path)).collect();
            copy::files_item(&uris)
        } else if !texts.is_empty() {
            copy::text_item(&texts.join("\n"))
        } else {
            return;
        };
        match offer {
            // Without the clipboard module there is nothing that could offer it.
            Ok((item, files)) if self.clipboard.is_some() => {
                system().order(Order::Offer(item, files, false, false));
            }
            Ok(_) => {}
            Err(error) => eprintln!("vstack: something from the shelf can't be copied: {error}"),
        }
    }

    /// Turn a module on or off, and remember that.
    fn switch(&mut self, module: Module, on: bool) {
        if on != self.settings.modules.has(module) {
            if let Err(reason) = self.try_switch(module, on) {
                system().notify(&reason);
            } else {
                self.settings.modules.set(module, on);
                self.save_settings();
            }
        }
        self.refresh_settings(Showing::Update); // or the switch would show what was asked for
    }

    fn try_switch(&mut self, module: Module, on: bool) -> Result<(), String> {
        if module == Module::Network {
            // Without it the thread that measures saves what is left, and ends.
            self.network = on.then(|| Network::new(self.mailbox.clone(), self.settings.limits));
            self.show_network();
            return Ok(());
        }
        if module == Module::System {
            self.autostart_scan += 1;
            self.system = on.then(Monitor::default);
            if on {
                self.resources.record(self.settings.resource_history);
            } else {
                self.resources = crate::resources::Resources::default();
            }
            self.show_network();
            return Ok(());
        }
        if module == Module::Shelf {
            self.shelf = on.then(Saved::open);
            self.watch_shelf();
            self.show_shelf(false);
            if !on {
                self.messages.push(json!({"shelf": null}));
            }
            return Ok(());
        }
        if module == Module::Share {
            self.share = on.then(|| Share::new(self.mailbox.clone(), &self.settings));
            self.show_share();
            return Ok(());
        }
        if module == Module::Devices {
            self.devices_scan += 1;
            if on {
                self.devices.start(&self.mailbox);
            } else {
                self.devices.stop();
            }
            return Ok(());
        }
        if !on && !system().has_tray() {
            // Without its shortcut and an icon, nothing could open the settings again.
            return Err(tr!(
                "The clipboard can't be turned off without a system tray: nothing else opens Vstack."
            )
            .into());
        }
        system().switch(module, on, &self.settings).map_err(|error| {
            eprintln!("vstack: a module can't be started: {error}");
            tr!("The clipboard could not be started.").to_string()
        })?;
        if on {
            self.clipboard = Some(self.new_clipboard());
            system().ask_shortcut();
        } else if let Some(clipboard) = self.clipboard.take() {
            self.messages.extend(clipboard.stop());
        }
        Ok(())
    }

    /// It measures often for its own page, and for the apps in that of the system.
    fn show_network(&mut self) {
        let is_needed = self.shows_network
            || self.system.as_ref().is_some_and(Monitor::is_visible)
            || self.resources.is_recording();
        match &mut self.network {
            Some(network) => network.show(is_needed),
            None => {
                self.resources.traffic(None);
                if let Some(monitor) = &self.system {
                    monitor.hear(None);
                }
            }
        }
    }

    fn update(&self) {
        let is_ready = matches!(self.update, Update::Ready { .. });
        system().update(if is_ready { Wish::Install } else { Wish::Get });
    }

    fn open_settings(&mut self, token: String) {
        self.open(Showing::Open(token));
    }

    fn open(&mut self, showing: Showing) {
        self.wants_end = false;
        if self.clipboard.is_some() {
            system().ask_shortcut();
        }
        self.refresh_settings(showing);
    }

    /// Once everything that they show is known.
    fn refresh_settings(&mut self, showing: Showing) {
        if self.clipboard.is_some() {
            system().request(Request::Limits(showing));
        } else {
            self.show_settings(showing, None);
        }
    }

    fn save_settings(&self) {
        if let Err(error) = self.settings.write(system().folders().settings.as_deref()) {
            eprintln!("vstack: the settings can't be saved: {error}");
            system().notify(tr!("The setting could not be saved."));
        }
    }

    /// The apps whose copies are never saved, with their icons.
    fn excluded(&mut self) -> Vec<crate::App> {
        let mut apps = self.settings.excluded.clone();
        self.icons.learn(apps.iter().map(|app| app.name.clone()).collect());
        for app in &mut apps {
            app.icon = self.icons.get(&app.name).into();
        }
        apps
    }

    /// Show how Vstack works, and what can be chosen.
    fn welcome(&mut self) {
        self.refresh_settings(Showing::Update); // whether passwords are hidden
        self.messages.push(json!({"welcome": {"tray": system().has_tray()}}));
    }

    fn show_settings(&mut self, showing: Showing, known: Option<(Limits, (u32, u64), Hides)>) {
        let (token, home) = match showing {
            Showing::Open(token) => (Some(token), None),
            Showing::Home(token) => (None, Some(token)),
            Showing::Update => (None, None),
        };
        let count = known.map(|(_, (count, _), _)| words::count("%n copies", count.into()));
        let space = |megabytes| match megabytes {
            0..1000 => format!("{megabytes} MB"),
            _ => format!("{} GB", f64::from(megabytes) / 1e3),
        };
        let used = known.map(|((.., most), (_, bytes), _)| tr!("%1 of %2", files::size(bytes), space(most)));
        let full = known.map(|((.., most), (_, bytes), _)| bytes as f64 / (f64::from(most) * 1e6));
        let excluded = self.excluded();
        self.messages.push(self.colors()); // a new file of the user shows up when the settings open
        self.messages.push(json!({"settings": {
            "limits": known.map(|(limits, ..)| limits),
            "secrets": known.map(|(.., hides)| hides.secrets),
            "codes": known.map(|(.., hides)| hides.codes),
            "count": count,
            "used": used,
            "full": full,
            "chosen": self.settings,
            // Not on GNOME without our extension.
            "hasClipboard": system().has_clipboard(),
            "needsExtension": system().needs_extension(),
            "excluded": excluded,
            // Nothing if that isn't up to Vstack here.
            "update": system().has_updates().then_some(&self.update),
            "version": env!("CARGO_PKG_VERSION"),
            "token": token,
        }}));
        if let Some(home) = home {
            self.messages.push(json!({"home": home}));
        }
    }

    fn is_calm(&self) -> bool {
        !self.settings.animations || system().is_calm()
    }

    fn colors(&self) -> Value {
        let own = own_packs(system().folders().settings.as_deref());
        json!({"light": self.is_light(), "ownPacks": own, "pack": self.settings.pack})
    }

    /// What the interface needs at once, besides the colours.
    fn shown(&self) -> Value {
        json!({"arabic": words::is_arabic(), "design": self.settings.design, "glass": self.settings.glass, "screen": self.settings.screen})
    }

    fn is_light(&self) -> bool {
        match self.settings.theme {
            Theme::System => system().is_light(),
            theme => theme == Theme::Light,
        }
    }
}

#[cfg(test)]
pub mod tests {
    use std::fs::File;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use vstack_ipc::Item;

    use super::*;
    use crate::copy::{Copied, Origin};
    use crate::large::Files;
    use crate::modules::Modules;
    use crate::{Folders, SYSTEM, System, lock};

    static SWITCHED: Mutex<Vec<bool>> = Mutex::new(Vec::new());
    static ASKED: AtomicUsize = AtomicUsize::new(0);
    static METERS: AtomicUsize = AtomicUsize::new(0);
    static HAS_TRAY: AtomicBool = AtomicBool::new(true);

    /// Counts what it is asked for.
    struct Fake(Folders);

    /// All tests share it.
    pub fn fake() {
        let _ = SYSTEM.set(Box::new(Fake(Folders::default())));
    }

    impl System for Fake {
        fn switch(&self, _: Module, on: bool, _: &Settings) -> Result<(), String> {
            lock(&SWITCHED).push(on);
            Ok(())
        }
        fn order(&self, _: Order) {
            ASKED.fetch_add(1, Ordering::Relaxed);
        }
        fn request(&self, _: Request) {
            ASKED.fetch_add(1, Ordering::Relaxed);
        }
        fn find_pointer(&self) {
            ASKED.fetch_add(1, Ordering::Relaxed);
        }
        fn pause_changed(&self) {
            ASKED.fetch_add(1, Ordering::Relaxed);
        }
        fn notify(&self, _: &str) {}
        fn open_link(&self, _: String, _: String) {}
        fn show_files(&self, _: Vec<String>, _: String) {}
        fn ask_shortcut(&self) {
            ASKED.fetch_add(1, Ordering::Relaxed);
        }
        fn change_shortcut(&self, _: i32, _: bool) {}
        fn watch_shelf(&self, _: bool) {}
        fn has_tray(&self) -> bool {
            HAS_TRAY.load(Ordering::Relaxed)
        }
        fn is_calm(&self) -> bool {
            true
        }
        fn is_light(&self) -> bool {
            true
        }
        fn icons(&self, apps: &[&str]) -> Vec<String> {
            vec![String::new(); apps.len()]
        }
        fn apps(&self, _: &[String]) -> Vec<crate::App> {
            Vec::new()
        }
        fn image(&self, _: &str) -> Option<(String, File)> {
            None
        }
        fn thumbnail(&self, _: &str) -> Option<Vec<u8>> {
            None
        }
        fn folders(&self) -> &Folders {
            &self.0
        }
        fn meter(&self) -> Option<Box<dyn crate::network::Meter>> {
            METERS.fetch_add(1, Ordering::Relaxed);
            None
        }
    }

    #[test]
    fn the_devices_page_is_answered() {
        fake();
        let settings = Settings {
            modules: Modules { clipboard: false, devices: true, ..Modules::default() },
            ..Settings::default()
        };
        let mut app = App::new(
            mpsc::channel().1,
            Mailbox(mpsc::channel().0),
            Arc::default(),
            Arc::new(Mutex::new(Pause::open(None))),
            settings,
        );
        app.take_messages();
        let mouse = json!({"kind": "usb", "id": "a:b", "name": "mouse", "plugged": true});
        let scanned = |app: &mut App, rows: Value| {
            let number = app.devices_scan;
            app.hear(News::Devices(number, json!({"rows": rows, "modes": {}, "partial": false})));
            app.take_messages().pop().unwrap_or_default()["devices"].take()
        };
        app.call(&json!({"do": "devices", "scan": true, "displays": []}));
        assert_eq!(scanned(&mut app, json!([mouse]))["rows"][0]["key"], "usb|a:b|mouse");
        app.call(&json!({"do": "devicename", "key": "usb|a:b|mouse", "name": " Desk "}));
        assert_eq!(app.take_messages()[0]["devices"]["rows"][0]["alias"], "Desk");
        // Only a drive of the list can be ejected, and taking it out is no dropout.
        app.call(&json!({"do": "deviceeject", "id": "sdz"}));
        app.call(&json!({"do": "drivetest", "id": "sdz", "full": true}));
        app.call(&json!({"do": "driveteststop"}));
        assert!(app.take_messages().is_empty());
        app.call(&json!({"do": "devices", "scan": true}));
        let after = scanned(&mut app, json!([]));
        assert_eq!(
            (&after["events"][0]["what"], &after["events"][0]["name"]),
            (&json!("disconnected"), &json!("Desk"))
        );
        app.call(&json!({"do": "devicesclear"}));
        assert_eq!(app.take_messages()[0]["devices"]["events"], json!([]));
    }

    #[test]
    fn the_shelf_holds_what_is_put_on_it() {
        fake();
        let settings = Settings {
            modules: Modules { clipboard: false, shelf: true, ..Modules::default() },
            ..Settings::default()
        };
        let mut app = App::new(
            mpsc::channel().1,
            Mailbox(mpsc::channel().0),
            Arc::default(),
            Arc::new(Mutex::new(Pause::open(None))),
            settings,
        );
        app.take_messages();
        let mut held = |request: Value| {
            app.call(&request);
            app.take_messages().pop().unwrap_or_default()["shelf"].take()
        };
        let shelf = held(json!({"do": "shelfadd", "paths": ["/no/such/file"], "text": "a note"}));
        assert_eq!(
            (&shelf["items"][0]["name"], &shelf["items"][1]["missing"]),
            (&json!("a note"), &json!(true))
        );
        let shelf = held(json!({"do": "shelfremove", "ids": [1]}));
        assert_eq!((shelf["items"].as_array().map(Vec::len), &shelf["canUndo"]), (Some(1), &json!(true)));
        // Without the clipboard there is nothing to copy with, and asking for it does nothing.
        assert_eq!(
            (&shelf["canCopy"], held(json!({"do": "shelfcopy", "ids": [2]}))),
            (&json!(false), Value::Null)
        );
        assert_eq!(held(json!({"do": "shelf"}))["open"], json!(true));
        // What another app took leaves, and an empty shelf is done. But only if the user wants that.
        held(json!({"do": "shelfoptions", "keys": true, "edge": true, "tidy": false}));
        assert_eq!(held(json!({"do": "shelfleft", "ids": [2]})), Value::Null);
        let shelf = held(json!({"do": "shelfoptions", "keys": true, "edge": true, "tidy": true}));
        assert_eq!(shelf["items"].as_array().map(Vec::len), Some(1));
        let shelf = held(json!({"do": "shelfleft", "ids": [2]}));
        assert_eq!((&shelf["items"], &shelf["done"]), (&json!([]), &json!(true)));
    }

    #[test]
    fn a_module_that_is_off_does_nothing() {
        fake();
        let (news, inbox) = mpsc::channel();
        let settings =
            Settings { modules: Modules { clipboard: false, ..Modules::default() }, ..Settings::default() };
        let mut app = App::new(
            inbox,
            Mailbox(mpsc::channel().0),
            Arc::default(),
            Arc::new(Mutex::new(Pause::open(None))),
            settings,
        );
        let copy = || {
            let item = Item {
                id: "a".into(),
                text: "a".into(),
                pinned: false,
                formats: Vec::new(),
                large: Vec::new(),
            };
            News::Copied(Copied { number: 1, item, files: Files::new(), app: Origin::default() })
        };
        let rows = |messages: &[Value]| {
            let rows = messages.iter().filter_map(|message| message["rows"].as_array());
            rows.map(Vec::len).collect::<Vec<_>>()
        };
        app.take_messages();
        // What the user does, and what is still on its way.
        for sent in
            [copy(), News::Tray(Picked::Clear, String::new()), News::Tray(Picked::Pause, String::new())]
        {
            news.send(sent).unwrap();
        }
        app.news();
        assert_eq!(app.call(&json!({"do": "search", "text": "a"})), Value::Null);
        assert!(app.take_messages().is_empty());
        news.send(News::Open).unwrap();
        app.news();
        let shown = app.take_messages();
        assert_eq!(shown.last().unwrap()["home"], "", "a click on the tray opens the window instead");
        assert_eq!((ASKED.load(Ordering::Relaxed), lock(&SWITCHED).len()), (0, 0));

        app.call(&json!({"do": "module", "module": "clipboard", "on": true}));
        news.send(copy()).unwrap();
        app.news();
        assert_eq!(rows(&app.take_messages()).last(), Some(&1));
        assert!(app.clipboard.is_some() && app.settings.modules.clipboard);

        // The popup doesn't wait for the history: a change that comes next could get stuck behind that.
        let asked = ASKED.load(Ordering::Relaxed);
        app.call(&json!({"do": "times"}));
        assert_eq!((rows(&app.take_messages()).len(), ASKED.load(Ordering::Relaxed)), (1, asked));

        app.call(&json!({"do": "module", "module": "clipboard", "on": false}));
        assert!(app.clipboard.is_none() && !app.settings.modules.clipboard);
        let gone = app.take_messages();
        assert!(gone.iter().any(|message| message["rows"] == json!([]) && message["after"] == 0));
        assert_eq!(*lock(&SWITCHED), [true, false]);
        let asked = ASKED.load(Ordering::Relaxed);
        news.send(copy()).unwrap();
        app.news();
        assert_eq!(ASKED.load(Ordering::Relaxed), asked);

        // The network is only measured while that module is on.
        let see = |visible| json!({"do": "network", "visible": visible});
        let measured = || {
            thread::sleep(std::time::Duration::from_millis(100));
            METERS.load(Ordering::Relaxed)
        };
        app.call(&see(true));
        assert!(app.network.is_none() && measured() == 0, "it is off at first");
        app.call(&json!({"do": "module", "module": "network", "on": true}));
        assert_eq!(measured(), 1, "what is used counts also if nobody looks");
        app.call(&see(true));
        app.call(&see(true));
        assert_eq!(measured(), 1);
        app.call(&json!({"do": "module", "module": "network", "on": false}));
        assert!(
            app.network.is_none()
                && app.settings.modules == Modules { clipboard: false, ..Modules::default() }
        );

        // Otherwise nothing could open Vstack any more.
        app.call(&json!({"do": "module", "module": "clipboard", "on": true}));
        HAS_TRAY.store(false, Ordering::Relaxed);
        app.call(&json!({"do": "module", "module": "clipboard", "on": false}));
        assert!(app.clipboard.is_some() && app.settings.modules.clipboard);
    }

    #[test]
    fn the_interface_is_understood() {
        let call = |value| match Asked::deserialize(&value).unwrap() {
            Asked::Shell(call) => call,
            Asked::Clipboard(call) => panic!("{call:?}"),
        };
        let set = call(json!({"do": "set", "animations": false, "drop": true}));
        assert!(matches!(set, Call::Set { settings } if !settings.animations && settings.drop));
        let limits = call(json!({"do": "limits", "limits": [1000, 7, 250]}));
        assert!(matches!(limits, Call::Limits { limits: (1000, 7, 250) }));
        let exclude =
            call(json!({"do": "exclude", "exclude": true, "app": {"id": "a", "name": "A", "open": true}}));
        assert!(matches!(exclude, Call::Exclude { app, exclude: true } if app.id == "a" && !app.open));
        let shortcut = call(json!({"do": "shortcut", "key": 268435542, "force": false}));
        assert!(matches!(shortcut, Call::Shortcut { key: 0x1000_0056, force: false }));
        let module = call(json!({"do": "module", "module": "clipboard", "on": false}));
        assert!(matches!(module, Call::Module { module: Module::Clipboard, on: false }));
        for (request, is_known) in
            [(json!({"do": "reset", "restore": true}), true), (json!({"do": "a"}), false)]
        {
            assert_eq!(matches!(Asked::deserialize(&request), Ok(Asked::Clipboard(_))), is_known);
        }
    }
}
