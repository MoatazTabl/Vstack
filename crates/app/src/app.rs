//! What happens when the user does something, or when there is news.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

use serde::Deserialize;
use serde_json::{Value, json};
use vstack_ipc::{Item, MAX_BYTES};
use vstack_logic::arrivals::Arrivals;
use vstack_logic::face::{self, Around, Secret};
use vstack_logic::files::{self, Known};
use vstack_logic::kind::{Kind, Tab, color_values};
use vstack_logic::links;
use vstack_logic::list::{List, Texts};
use vstack_logic::pause::{Left, Pause};
use vstack_logic::queue::Change;
use vstack_logic::sequence::Sequence;
use vstack_logic::state;

use crate::copy::{self, Copied};
use crate::large::{self, Files};
use crate::settings::{Settings, Theme};
use crate::{
    Hides, Limits, Mailbox, News, Order, PRESSED, Picked, Request, Showing, Update, Wish, export, lock,
    system, trace,
};

pub struct App {
    inbox: mpsc::Receiver<News>,
    /// The number of the latest search.
    searches: Arc<AtomicU64>,
    pause: Arc<Mutex<Pause>>,
    settings: Settings,
    /// Whether the first start still has to be shown.
    is_new: bool,
    list: List,
    arrivals: Arrivals,
    /// Whether older items were asked for.
    loading_older: bool,
    /// Of the apps, by name.
    icons: HashMap<String, String>,
    /// What to paste one after another.
    sequence: Sequence,
    /// The large contents of the items in there, by id.
    ordered: HashMap<String, Files>,
    /// What was found at the paths of copied files.
    known: Known,
    /// Brings news from threads that are started here.
    mailbox: Mailbox,
    /// The item in the preview, if the list only has its start.
    full: Option<Item>,
    /// The chosen item still has to be loaded, to be pasted like this.
    loading: Option<(String, Paste)>,
    /// Looks through the recent items, so that typing never waits for it.
    looker: mpsc::Sender<(u64, Texts)>,
    /// The list is still the one from before the last letter.
    looking: bool,
    /// What is known about new versions.
    update: Update,
    /// For the interface.
    messages: Vec<Value>,
    /// The rows that it has.
    shown: Vec<Value>,
    /// The id of the selected one while there is a query, or empty for the first one.
    selected: String,
}

/// How to paste an item.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(tag = "how", rename_all = "lowercase")]
enum Paste {
    Rich,
    Plain,
    /// Changed in the way that suits it.
    Special,
    /// A link without tracking codes.
    Clean,
    /// Only these lines.
    Lines {
        lines: Vec<usize>,
    },
    /// The user changed it. That is a copy of its own.
    Edited {
        text: String,
    },
    /// The path of a file with the image, which is only there for this session.
    Path,
    /// Something else instead, made from the item.
    Text {
        text: String,
    },
}

/// What the interface asks for. See `tell` in `ui/Popup.qml`.
#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "lowercase")]
enum Call {
    /// The popup is about to open.
    Open,
    /// The popup was closed: no search, and the first tab. `restore` if nothing else took the focus.
    Reset {
        restore: bool,
    },
    Search {
        text: String,
    },
    /// This row of the matches is selected now, so it has to stay where it is.
    Select {
        id: String,
    },
    /// Show what the last search found, before a key does something with it.
    Settle,
    Tab {
        tab: usize,
    },
    /// Returns what the preview shows. A password or key only with `show`.
    Preview {
        id: String,
        show: bool,
    },
    /// Returns the item as a QR code. A password or key stays hidden.
    Qr {
        id: String,
    },
    /// Returns the text to edit, or null if there is none. `loading` if it has to be asked for again
    /// once the item is loaded.
    Edit {
        id: String,
    },
    /// Put an item on the clipboard.
    Choose {
        id: String,
        #[serde(flatten)]
        how: Paste,
    },
    /// Open a link in the browser. The token lets that come to the front.
    Link {
        id: String,
        token: String,
    },
    /// The popup is gone, so the keys arrive in the app.
    Paste,
    /// Save an image in the folder for pictures, with the time in its name.
    Save {
        id: String,
        time: String,
    },
    Pin {
        id: String,
    },
    /// The user says whether it is a password or key.
    Mark {
        id: String,
        secret: bool,
    },
    Delete {
        id: String,
    },
    Clear,
    /// Bring back what was removed last. Returns whether there was something.
    Undo,
    /// Add an item to the paste order, or take it out.
    Order {
        id: String,
    },
    /// Forget the paste order.
    Unorder,
    /// Each paste gives the next item of the paste order from now on.
    Start,
    Pause,
    Keep,
    Resume,
    /// The end of the list is near.
    More,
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
    /// Finish an update.
    Restart,
    /// Look for a new version.
    Look,
    /// Get and install it.
    Update,
}

/// Runs until the app is gone.
fn look_through(texts: &mpsc::Receiver<(u64, Texts)>, news: &Mailbox) {
    while let Ok(mut latest) = texts.recv() {
        // More may have been typed since.
        while let Ok(later) = texts.try_recv() {
            latest = later;
        }
        let (number, texts) = latest;
        news.send(News::Matching(number, texts.look()));
    }
}

impl App {
    pub fn new(
        inbox: mpsc::Receiver<News>,
        mailbox: Mailbox,
        searches: Arc<AtomicU64>,
        pause: Arc<Mutex<Pause>>,
        settings: Settings,
    ) -> Self {
        let (looker, texts) = mpsc::channel();
        let news = mailbox.clone();
        thread::spawn(move || look_through(&texts, &news));
        let mut app = Self {
            inbox,
            searches,
            pause,
            settings,
            is_new: system().folders().state("welcomed").is_some_and(|file| !file.exists()),
            list: List::default(),
            arrivals: Arrivals::default(),
            loading_older: false,
            icons: HashMap::new(),
            sequence: Sequence::default(),
            ordered: HashMap::new(),
            known: Known::new(),
            mailbox,
            full: None,
            loading: None,
            looker,
            looking: false,
            update: Update::default(),
            messages: Vec::new(),
            shown: Vec::new(),
            selected: String::new(),
        };
        app.messages.push(json!({"light": app.is_light()}));
        app.show(true);
        app
    }

    /// For the interface, once.
    pub fn take_messages(&mut self) -> Vec<Value> {
        std::mem::take(&mut self.messages)
    }

    /// Look up the icons of the apps that are new.
    fn learn_icons(&mut self, apps: Vec<String>) {
        let mut new: Vec<&str> = apps.iter().map(String::as_str).collect();
        new.retain(|app| !app.is_empty() && !self.icons.contains_key(*app));
        new.sort_unstable();
        new.dedup();
        if !new.is_empty() {
            let icons = system().icons(&new);
            self.icons.extend(new.into_iter().map(String::from).zip(icons));
        }
    }

    /// Empty if there is none.
    fn icon(&self, app: &str) -> &str {
        self.icons.get(app).map_or("", String::as_str)
    }

    pub fn news(&mut self) {
        let mut changed = false;
        while let Ok(news) = self.inbox.try_recv() {
            changed |= self.hear(news);
        }
        if changed {
            self.show(false);
        }
    }

    /// Returns whether the list is different now.
    fn hear(&mut self, news: News) -> bool {
        match news {
            News::Copied(Copied { number, item, files, app }) => {
                trace(&format!("copy {number} listed"));
                large::remember(&item.id, &files);
                let change = self.list.add(item, files);
                self.change(Some(change));
                let origin = self.list.copied_from(app.name, app.id);
                self.change(origin);
                let id = self.list.latest().map(|item| item.id.clone()).unwrap_or_default();
                let newer = self.arrivals.arrived(number, id);
                // The drop is for what was copied just now.
                if newer.is_empty() {
                    system().find_pointer();
                }
                for item in newer {
                    if let Some(item) = self.list.recent(&item).cloned() {
                        let change = self.list.touch(item);
                        self.change(Some(change));
                    }
                }
            }
            News::NotPasted => {
                eprintln!("vstack: nothing was pasted: the window did not get the focus back");
                system().notify(
                    "Nothing was pasted, because the window is not in front anymore. The copy is on the clipboard.",
                );
                return false;
            }
            News::Pointer(x, y) => {
                if self.settings.drop {
                    self.messages.push(json!({"copied": [x, y], "calm": self.is_calm()}));
                }
                return false;
            }
            News::Recent(items, count) => {
                self.list.load(items, count);
                self.show(false);
                self.messages.push(json!({"ready": true}));
                return false;
            }
            News::Matching(number, matching) => {
                if self.looking && number == self.searches.load(Ordering::Relaxed) {
                    self.list.finish_search(matching);
                    self.show(true);
                }
                return false;
            }
            News::Found(number, items) if number == self.searches.load(Ordering::Relaxed) => {
                self.list.found(items, &self.selected);
            }
            News::Older(after, items) => {
                // Not if the popup was closed, or the list changed at its end.
                if !std::mem::take(&mut self.loading_older) {
                    return false;
                }
                if self.list.oldest() == Some(&after) {
                    self.list.load_older(items);
                }
            }
            News::Limits(showing, known) => {
                self.show_settings(showing, known);
                return false;
            }
            News::Tray(picked, token) => {
                self.tray(picked, token);
                return false;
            }
            News::Secrets(secrets) => self.list.set_secrets(secrets),
            News::Origins(origins) => self.list.learn(origins),
            News::Expired(ids) => {
                export::take_back(Some(&ids));
                self.list.expire(&ids);
            }
            News::Replaces(id, before) => self.list.replace(&id, &before),
            News::Looked(known) => {
                if known == self.known {
                    return false;
                }
                self.known = known;
            }
            News::Pinned(id) => self.list.set_pinned(&id, true),
            News::Damaged(path) => {
                system().notify(&format!(
                    "The history file was damaged, so Vstack started a new one. The old file is kept: {path}"
                ));
                // The new file is empty, but the latest copies are still here.
                self.list.refill().into_iter().for_each(|change| self.change(Some(change)));
                return false;
            }
            News::Loaded(id, item) => {
                self.loaded(&id, item);
                return false;
            }
            News::Open => {
                trace("shortcut heard");
                self.look();
                self.show(false); // the times have changed
                // 0 if it was opened in another way.
                let pressed = PRESSED.swap(0, Ordering::Relaxed);
                self.messages.push(json!({
                    "toggle": true, "calm": self.is_calm(), "light": self.is_light(), "pressed": pressed,
                }));
                return false;
            }
            News::Shortcut(shortcut) => {
                self.messages.push(json!({"shortcut": shortcut}));
                if std::mem::take(&mut self.is_new) {
                    self.welcome();
                }
                return false;
            }
            News::Outdated(outdated) => {
                self.messages.push(json!({"outdated": outdated}));
                return false;
            }
            News::Running(ids) => {
                // In a thread, because it may read a file of each app.
                let news = self.mailbox.clone();
                thread::spawn(move || news.send(News::Apps(system().apps(&ids))));
                return false;
            }
            News::Apps(apps) => {
                self.messages.push(json!({"apps": apps}));
                return false;
            }
            News::Update(update) => {
                self.messages.push(json!({"update": update}));
                self.update = update;
                return false;
            }
            News::KlipperGone => {
                system().order(Order::ExpectPutBack);
                return false;
            }
            News::Found(..) => return false,
            News::Pasted(offer) => {
                let count = self.sequence.next().map_or(0, |(.., count)| count);
                let Some(item) = self.sequence.pasted(offer) else { return false };
                let change = self.list.pasted(item);
                self.change(Some(change));
                if !self.offer_next() {
                    self.sequence.cancel();
                    self.ordered.clear();
                    self.messages.push(json!({"next": {"done": count}}));
                }
            }
            News::Replaced(offer) => {
                if !self.sequence.is_waiting(offer) {
                    return false;
                }
                self.unorder();
            }
        }
        true
    }

    /// Whether the copied files are still there. In a thread, because a disk may have to wake up first.
    fn look(&self) {
        let (paths, news) = (self.list.paths(), self.mailbox.clone());
        if !paths.is_empty() {
            thread::spawn(move || news.send(News::Looked(files::look(paths))));
        }
    }

    fn around<'a>(&'a self, id: &str) -> Around<'a> {
        let (app, used_at) = self.list.origin(id);
        Around { app, icon: self.icon(app), used_at, files: &self.known, secret: self.list.secret(id) }
    }

    /// Pass a change on to the daemon.
    fn change(&self, change: Option<Change>) {
        if let Some(change) = change {
            system().request(Request::Change(change));
        }
    }

    /// Tell the interface what is in the list. After a search it starts at the top again, otherwise the
    /// same item stays selected.
    fn show(&mut self, mut restart: bool) {
        if std::mem::take(&mut self.looking) {
            self.list.finish_search(HashMap::new()); // it looks through the rest itself
            restart = true;
        }
        if restart {
            self.selected.clear();
        }
        let ids = (0..self.list.len()).filter_map(|index| Some(self.list.get(index)?.id.as_str()));
        self.learn_icons(ids.map(|id| self.list.origin(id).0.to_string()).collect());
        let items = || (0..self.list.len()).filter_map(|index| self.list.get(index));
        let rows = items().map(|item| {
            let (excerpt, place) = (self.list.excerpt(&item.id), self.sequence.place(&item.id));
            face::face(item, self.list.kind(item), self.around(&item.id), excerpt, place)
        });
        let rows: Vec<Value> = rows.collect();
        // There may be thousands, so only those that changed are sent, with how many stay around them.
        let (before, after) = common(&self.shown, &rows);
        let message = json!({
            "rows": rows[before..rows.len() - after],
            "before": before,
            "after": after,
            "restart": restart,
            "tab": Tab::ALL.iter().position(|&tab| tab == self.list.tab()),
            "empty": self.list.is_unused(),
            "clearable": self.list.clearable(),
            "more": self.has_more(),
            // What a search finds isn't in the order of time.
            "days": self.list.query().trim().is_empty(),
            "ordered": self.sequence.len(),
            "undo": self.list.undoable().map(|(count, left)| json!({"count": count, "left": left.as_millis() as u64})),
            "pause": self.paused(),
        });
        self.messages.push(message);
        self.shown = rows;
    }

    /// In seconds, 0 if it lasts until the user resumes, below 0 if copies are saved.
    fn paused(&self) -> i64 {
        match lock(&self.pause).left() {
            None => -1,
            Some(Left::UntilResumed) => 0,
            Some(Left::Time(left)) => left.as_secs().max(1) as i64,
        }
    }

    pub fn call(&mut self, request: &Value) -> Value {
        let call = match Call::deserialize(request) {
            Ok(call) => call,
            Err(error) => {
                eprintln!("vstack: the interface asked for something unknown: {error}");
                return Value::Null;
            }
        };
        match call {
            Call::Open => system().order(Order::Remember),
            Call::Reset { restore } => {
                if restore {
                    system().order(Order::Restore);
                }
                self.full = None;
                self.loading = None;
                if !self.sequence.is_running() {
                    self.sequence.cancel();
                    self.ordered.clear();
                }
                self.loading_older = false;
                self.list.trim();
                self.list.show_tab(Tab::All);
                self.search(String::new());
            }
            Call::Search { text } => self.search(text),
            Call::Select { id } => self.selected = id,
            Call::Settle if self.looking => self.show(true),
            Call::Settle => {}
            Call::Tab { tab } => {
                self.list.show_tab(Tab::ALL.get(tab).copied().unwrap_or_default());
                self.search_all(); // the daemon only looked for what the last tab shows
                self.show(true);
            }
            Call::Preview { id, show } => return self.preview(&id, show, false),
            Call::Qr { id } => return self.preview(&id, false, true),
            Call::Edit { id } => return self.edit(&id),
            Call::Choose { id, how } => self.choose(&id, how),
            Call::Link { id, token } => {
                if let Some(address) = self.item(&id).and_then(|item| links::address(&item.text)) {
                    system().open_link(address, token);
                }
            }
            Call::Paste => system().order(Order::Paste),
            Call::Save { id, time } => save(id, time),
            Call::Pin { id } => {
                let change = self.list.position(&id).and_then(|index| self.list.toggle_pin(index));
                self.change(change);
                self.show(false);
            }
            Call::Mark { id, secret } => {
                let change = self.list.mark(id, secret);
                self.change(Some(change));
                if !secret {
                    self.search_all(); // what it found said nothing about this one
                }
                self.show(false);
            }
            Call::Delete { id } => {
                let change = self.list.position(&id).and_then(|index| self.list.remove(index));
                self.change(change);
                self.keep_ordered(|item| item.id != id);
                export::take_back(Some(&[id]));
                self.show(false);
            }
            Call::Clear => self.clear(),
            Call::Undo => {
                let changes = self.list.undo();
                let undone = !changes.is_empty();
                changes.into_iter().for_each(|change| self.change(Some(change)));
                if undone {
                    self.search_all();
                    self.show(false);
                }
                return undone.into();
            }
            Call::Order { id } => {
                if let Some(item) = self.item(&id).cloned() {
                    if !is_complete(&item) {
                        system().request(Request::Get(id));
                    }
                    self.sequence.toggle(item);
                    self.show(false);
                }
            }
            Call::Unorder => {
                self.unorder();
                self.show(false);
            }
            Call::Start => {
                let ordered = &self.ordered;
                self.sequence.keep(|item| is_complete(item) || ordered.contains_key(&item.id));
                if !self.offer_next() {
                    system().notify("Those copies could not be loaded.");
                }
            }
            Call::Pause => self.change_pause(Pause::start),
            Call::Keep => self.change_pause(Pause::keep),
            Call::Resume => self.change_pause(Pause::resume),
            Call::More => {
                if self.has_more()
                    && !self.loading_older
                    && let Some(oldest) = self.list.oldest()
                {
                    system().request(Request::Older(oldest.into()));
                    self.loading_older = true;
                }
            }
            Call::Set { settings } => {
                // The apps have a call of their own.
                if settings.updates != self.settings.updates {
                    system().update(Wish::Choose(settings.updates));
                }
                self.settings =
                    Settings { excluded: std::mem::take(&mut self.settings.excluded), ..settings };
                self.save_settings();
                self.messages.push(json!({"calm": self.is_calm(), "light": self.is_light()}));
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
            Call::Restart => system().request(Request::Restart),
            Call::Look => system().update(Wish::Look),
            Call::Update => self.update(),
            Call::Refresh => system().request(Request::Limits(Showing::Update)),
            Call::Secrets { hide } => system().request(Request::HideSecrets(hide)),
            Call::Codes { hide } => system().request(Request::HideCodes(hide)),
            Call::Limits { limits } => system().request(Request::SetLimits(limits)),
        }
        Value::Null
    }

    fn change_pause(&mut self, change: impl FnOnce(&mut Pause)) {
        change(&mut lock(&self.pause));
        self.messages.push(json!({"pause": self.paused()}));
        system().pause_changed();
    }

    fn clear(&mut self) {
        let change = self.list.clear();
        self.change(Some(change));
        self.keep_ordered(|item| item.pinned);
        export::take_back(None);
        self.show(false);
    }

    fn tray(&mut self, picked: Picked, token: String) {
        match picked {
            Picked::Pause => self.change_pause(Pause::start),
            Picked::Keep => self.change_pause(Pause::keep),
            Picked::Resume => self.change_pause(Pause::resume),
            Picked::Clear => self.clear(),
            Picked::Settings => self.open_settings(token),
            Picked::Update => self.update(),
        }
    }

    fn update(&self) {
        let is_ready = matches!(self.update, Update::Ready { .. });
        system().update(if is_ready { Wish::Install } else { Wish::Get });
    }

    /// Once everything that they show is known.
    fn open_settings(&self, token: String) {
        system().ask_shortcut();
        system().request(Request::Limits(Showing::Open(token)));
    }

    fn save_settings(&self) {
        if let Err(error) = self.settings.write(system().folders().settings.as_deref()) {
            eprintln!("vstack: the settings can't be saved: {error}");
            system().notify("The setting could not be saved.");
        }
    }

    /// The apps whose copies are never saved, with their icons.
    fn excluded(&mut self) -> Vec<crate::App> {
        let mut apps = self.settings.excluded.clone();
        self.learn_icons(apps.iter().map(|app| app.name.clone()).collect());
        for app in &mut apps {
            app.icon = self.icon(&app.name).into();
        }
        apps
    }

    /// Show how Vstack works, and what can be chosen.
    fn welcome(&mut self) {
        system().request(Request::Limits(Showing::Update)); // whether passwords are hidden
        self.messages.push(json!({"welcome": {"tray": system().has_tray()}}));
    }

    fn show_settings(&mut self, showing: Showing, known: Option<(Limits, (u32, u64), Hides)>) {
        let token = match showing {
            Showing::Open(token) => Some(token),
            Showing::Update => None,
        };
        let count = known.map(|(_, (count, _), _)| match count {
            1 => "1 copy".into(),
            0..1000 => format!("{count} copies"),
            _ => format!("{},{:03} copies", count / 1000, count % 1000),
        });
        let space = |megabytes| match megabytes {
            0..1000 => format!("{megabytes} MB"),
            _ => format!("{} GB", f64::from(megabytes) / 1e3),
        };
        let used =
            known.map(|((.., most), (_, bytes), _)| format!("{} of {}", files::size(bytes), space(most)));
        let full = known.map(|((.., most), (_, bytes), _)| bytes as f64 / (f64::from(most) * 1e6));
        let excluded = self.excluded();
        self.messages.push(json!({"light": self.is_light(), "settings": {
            "limits": known.map(|(limits, ..)| limits),
            "secrets": known.map(|(.., hides)| hides.secrets),
            "codes": known.map(|(.., hides)| hides.codes),
            "count": count,
            "used": used,
            "full": full,
            "chosen": self.settings,
            "excluded": excluded,
            // Nothing if that isn't up to Vstack here.
            "update": system().has_updates().then_some(&self.update),
            "version": env!("CARGO_PKG_VERSION"),
            "token": token,
        }}));
    }

    fn is_calm(&self) -> bool {
        !self.settings.animations || system().is_calm()
    }

    fn is_light(&self) -> bool {
        match self.settings.theme {
            Theme::System => system().is_light(),
            theme => theme == Theme::Light,
        }
    }

    /// Whether older items could be added to what is shown. A search looks at them anyway, and pinned ones
    /// are all here.
    fn has_more(&self) -> bool {
        !self.list.is_complete() && self.list.query().trim().is_empty() && self.list.tab() != Tab::Pinned
    }

    /// Show what matches, first from the recent items and then also from the full history.
    fn search(&mut self, query: String) {
        let texts = self.list.start_search(query);
        self.search_all();
        let number = self.searches.load(Ordering::Relaxed);
        self.looking = !texts.is_empty() && self.looker.send((number, texts)).is_ok();
        if !self.looking {
            self.list.finish_search(HashMap::new());
            self.show(true);
        }
    }

    /// Ask for matches from the full history.
    fn search_all(&mut self) {
        let number = self.searches.fetch_add(1, Ordering::Relaxed) + 1;
        let query = self.list.query();
        if !query.trim().is_empty() {
            system().request(Request::Search(number, query.to_string(), self.list.tab()));
        }
    }

    /// Put the next item of the paste order on the clipboard. Returns false if none is left.
    fn offer_next(&mut self) -> bool {
        let Some((number, item)) = self.sequence.offer() else { return false };
        let files = self.ordered.get(&item.id).cloned().unwrap_or_default();
        system().order(Order::OfferNext(item, files, number));
        self.show_next();
        true
    }

    /// Tell the interface which item of the paste order is the next one.
    fn show_next(&mut self) {
        let next = self.sequence.next().filter(|_| self.sequence.is_running());
        let next = next.map_or(Value::Null, |(item, place, count)| {
            let mut next = face::face(item, self.list.kind(item), self.around(&item.id), None, place);
            next["count"] = count.into();
            next
        });
        self.messages.push(json!({"next": next}));
    }

    fn unorder(&mut self) {
        self.sequence.cancel();
        self.ordered.clear();
        self.show_next();
    }

    /// Take removed items out of the paste order.
    fn keep_ordered(&mut self, test: impl Fn(&Item) -> bool) {
        let first = self.sequence.next().map(|(item, ..)| item.id.clone());
        self.sequence.keep(test);
        if self.sequence.is_running() && self.sequence.next().map(|(item, ..)| &item.id) != first.as_ref() {
            self.offer_next();
        } else {
            self.show_next();
        }
    }

    fn item(&self, id: &str) -> Option<&Item> {
        self.list.position(id).and_then(|index| self.list.get(index))
    }

    /// If only the start of the item is known, ask for the rest.
    fn preview(&mut self, id: &str, show: bool, as_qr: bool) -> Value {
        let Some(item) = self.item(id) else { return Value::Null };
        if let Some(secret) = self.list.secret(id).filter(|_| !show) {
            return face::covered(item, secret, self.around(id));
        }
        let full = self.full.as_ref().filter(|full| full.id == id);
        // Nothing is missing of an image: Qt asks for the picture by itself.
        let partial = full.is_none() && item.formats.is_empty() && item.large.is_empty();
        if partial {
            system().request(Request::Get(id.to_string()));
        }
        if as_qr {
            let whole = full.unwrap_or(item);
            let text = whole.large.is_empty().then_some(whole.text.as_str());
            return face::qr(item, self.list.kind(item), text, partial);
        }
        let Item { text, large, .. } = full.unwrap_or(item).clone();
        let shown = Item { id: id.into(), text, pinned: item.pinned, formats: Vec::new(), large };
        face::preview(&shown, self.list.kind(item), self.around(id), partial)
    }

    fn edit(&self, id: &str) -> Value {
        let Some(item) = self.item(id) else { return Value::Null };
        if matches!(self.list.kind(item), Kind::Image | Kind::Files) {
            return Value::Null;
        }
        let item = self.full.as_ref().filter(|full| full.id == id).unwrap_or(item);
        if !item.large.is_empty() {
            system().notify("That copy is too long to be edited.");
            return Value::Null;
        }
        if is_complete(item) {
            return json!({"text": item.text});
        }
        system().request(Request::Get(id.to_string()));
        json!({"loading": true})
    }

    /// Paste what the user made of an item, which stays as it was.
    fn offer_edited(&mut self, id: &str, text: &str) {
        let (item, files) = match copy::text_item(text) {
            Ok(item) => item,
            Err(error) => {
                eprintln!("vstack: an edited copy can't be pasted: {error}");
                system().notify("The edited copy could not be pasted.");
                return self.messages.push(json!({"close": true}));
            }
        };
        let (app, secret) = (self.list.origin(id).0.to_string(), self.list.secret(id));
        system().order(Order::Offer(item.clone(), files.clone(), true, secret.is_some()));
        large::remember(&item.id, &files);
        let change = self.list.add(item, files);
        self.change(Some(change));
        let origin = self.list.copied_from(app, String::new());
        self.change(origin);
        if secret == Some(Secret::Certain)
            && let Some(id) = self.list.get(0).map(|item| item.id.clone())
        {
            let change = self.list.mark(id, true); // what became of a password is one too
            self.change(Some(change));
        }
        self.messages.push(json!({"offered": true}));
    }

    fn choose(&mut self, id: &str, mut how: Paste) {
        self.unorder();
        if let Paste::Edited { text } = &how {
            let item = self.full.as_ref().filter(|full| full.id == id).or(self.item(id));
            if !item.is_some_and(|item| as_edited(&item.text) == *text) {
                return self.offer_edited(id, text);
            }
            how = Paste::Rich; // nothing was changed
        }
        let Some(item) = self.item(id).cloned() else {
            return self.messages.push(json!({"close": true}));
        };
        if is_complete(&item) {
            self.offer(item, Files::new(), &how);
        } else {
            system().request(Request::Get(id.to_string()));
            self.loading = Some((id.to_string(), how));
        }
    }

    /// Put an item on the clipboard, and at the top of the list.
    fn offer(&mut self, item: Item, files: Files, how: &Paste) {
        let kind = self.list.kind(&item);
        let mut whole = item.clone();
        // The item only has the start of a very long text.
        if let Some((_, file)) = files.iter().find(|(mime, _)| mime == copy::TEXT)
            && matches!(how, Paste::Special | Paste::Lines { .. })
        {
            match large::text(file, MAX_BYTES) {
                Ok(text) => whole.text = text,
                Err(error) => eprintln!("vstack: a long copy can't be read: {error}"),
            }
        }
        let secret = self.list.secret(&item.id).is_some();
        let other = match how {
            Paste::Path => match lend(&item.id, &files) {
                Some(path) => Some(path),
                None => {
                    system().notify("The image could not be written to a file.");
                    return self.messages.push(json!({"close": true}));
                }
            },
            _ => changed(&whole, kind, how),
        };
        let order = match other {
            Some(text) => {
                let only = Item { text, formats: Vec::new(), large: Vec::new(), ..whole };
                Order::Offer(only, Files::new(), true, secret)
            }
            None => Order::Offer(whole, files, *how == Paste::Plain, secret),
        };
        system().order(order);
        let change = self.list.pasted(item);
        self.change(Some(change));
        self.messages.push(json!({"offered": true}));
    }

    /// An item arrived from the full history, or it couldn't be loaded.
    fn loaded(&mut self, id: &str, item: Option<(Item, Files)>) {
        if let Some((item, files)) = &item {
            self.list.recognise(item);
            self.sequence.complete(item);
            if self.sequence.place(id) > 0 {
                self.ordered.insert(id.into(), files.clone());
            }
        }
        if let Some((_, how)) = self.loading.take_if(|(waiting, _)| waiting == id) {
            if let Some((item, files)) = item {
                self.offer(item, files, &how);
            } else {
                system().notify("That copy could not be loaded.");
                self.messages.push(json!({"close": true}));
            }
        } else if let Some((item, _)) = item {
            self.full = Some(item);
            self.messages.push(json!({"loaded": id}));
        }
    }
}

/// Write the image among these to a file for other programs. Returns its path.
fn lend(id: &str, files: &Files) -> Option<String> {
    let (mime, image) = files.iter().find(|(mime, _)| large::is_image(mime))?;
    let path = export::lend(id, image, mime);
    let path = path.inspect_err(|error| eprintln!("vstack: an image can't be written: {error}")).ok()?;
    path.into_os_string().into_string().ok()
}

/// Save an image, and say where it is. In a thread, because the daemon and the disk may take a while.
fn save(id: String, time: String) {
    thread::spawn(move || {
        let Some((mime, image)) = large::image(&id) else {
            return system().notify("That image could not be loaded.");
        };
        match export::save(&image, &mime, &time) {
            Ok(path) => system().notify(&format!("The image was saved: {}", path.display())),
            Err(error) => {
                eprintln!("vstack: an image can't be saved: {error}");
                system().notify("The image could not be saved.");
            }
        }
    });
}

/// Whether everything of an item is here. Large contents, and what was found in the full history, are
/// still in the daemon.
fn is_complete(item: &Item) -> bool {
    !item.formats.is_empty() && item.large.is_empty()
}

/// The way a text comes back from Qt's editor if nothing was changed.
fn as_edited(text: &str) -> String {
    text.replace("\r\n", "\n").replace(['\r', '\u{2028}', '\u{2029}'], "\n").replace('\u{a0}', " ")
}

/// How many are the same at the start, and then how many at the end.
fn common(old: &[Value], new: &[Value]) -> (usize, usize) {
    let before = old.iter().zip(new).take_while(|(old, new)| old == new).count();
    let rest = old[before..].iter().rev().zip(new[before..].iter().rev());
    (before, rest.take_while(|(old, new)| old == new).count())
}

/// The text to paste instead of the item.
fn changed(item: &Item, kind: Kind, how: &Paste) -> Option<String> {
    let text = &item.text;
    match how {
        _ if kind == Kind::Image => None,
        Paste::Rich | Paste::Plain | Paste::Path => None,
        Paste::Text { text } | Paste::Edited { text } => Some(text.clone()),
        Paste::Clean => Some(links::clean(text)),
        Paste::Lines { lines } => {
            let all: Vec<&str> = text.lines().collect();
            let chosen: Vec<&str> = lines.iter().filter_map(|&line| all.get(line).copied()).collect();
            Some(chosen.join("\n"))
        }
        Paste::Special => Some(match kind {
            Kind::Text => text.to_uppercase(),
            Kind::Code(_) => text.split_whitespace().collect::<Vec<_>>().join(" "),
            Kind::Link => {
                let link = text.trim();
                link.strip_prefix("https://").or(link.strip_prefix("http://")).unwrap_or(link).to_string()
            }
            Kind::Color(color) => color_values(color)[1].clone(),
            Kind::Image => return None,
            Kind::Files => text.lines().map(|path| files::split(path).0).collect::<Vec<_>>().join("\n"),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paste(text: &str, how: &Paste) -> Option<String> {
        let item = Item {
            id: String::new(),
            text: text.into(),
            pinned: false,
            formats: Vec::new(),
            large: Vec::new(),
        };
        changed(&item, Kind::of(text), how)
    }

    #[test]
    fn a_clip_can_be_pasted_changed() {
        let special = |text: &str| paste(text, &Paste::Special).unwrap();
        assert_eq!(special("hello"), "HELLO");
        assert_eq!(special("def a(b):\n    return b"), "def a(b): return b");
        assert_eq!(special("https://example.com/a"), "example.com/a");
        assert_eq!(special("#2F6FB0"), "rgb(47, 111, 176)");
        assert_eq!(paste("https://a.com/?id=1&utm_source=b", &Paste::Clean).unwrap(), "https://a.com/?id=1");
        assert_eq!(paste("a\nb\nc", &Paste::Lines { lines: vec![0, 2, 9] }).unwrap(), "a\nc");
        assert_eq!(paste("a", &Paste::Rich), None);
    }

    #[test]
    fn only_changed_rows_are_sent() {
        let rows = |text: &str| text.chars().map(|c| json!(c.to_string())).collect::<Vec<_>>();
        for (old, new, expected) in [
            ("", "ab", (0, 0)),
            ("abc", "abc", (3, 0)),
            ("abc", "abcd", (3, 0)),
            ("abc", "axc", (1, 1)),
            ("abc", "ac", (1, 1)),
            ("aa", "a", (1, 0)),
            ("a", "aa", (1, 0)),
            ("ab", "", (0, 0)),
        ] {
            assert_eq!(common(&rows(old), &rows(new)), expected, "{old} {new}");
        }
    }

    #[test]
    fn the_interface_is_understood() {
        let call = |value| Call::deserialize(&value).unwrap();
        let chosen = call(json!({"do": "choose", "id": "a", "how": "lines", "lines": [1, 2]}));
        assert!(matches!(chosen, Call::Choose { how: Paste::Lines { lines }, .. } if lines == [1, 2]));
        let chosen = call(json!({"do": "choose", "id": "a", "how": "rich"}));
        assert!(matches!(chosen, Call::Choose { how: Paste::Rich, .. }));
        let set = call(json!({"do": "set", "animations": false, "drop": true}));
        assert!(matches!(set, Call::Set { settings } if !settings.animations && settings.drop));
        let limits = call(json!({"do": "limits", "limits": [1000, 7, 250]}));
        assert!(matches!(limits, Call::Limits { limits: (1000, 7, 250) }));
        let exclude =
            call(json!({"do": "exclude", "exclude": true, "app": {"id": "a", "name": "A", "open": true}}));
        assert!(matches!(exclude, Call::Exclude { app, exclude: true } if app.id == "a" && !app.open));
        let shortcut = call(json!({"do": "shortcut", "key": 268435542, "force": false}));
        assert!(matches!(shortcut, Call::Shortcut { key: 0x1000_0056, force: false }));
        assert!(matches!(call(json!({"do": "reset", "restore": true})), Call::Reset { restore: true }));
    }
}
