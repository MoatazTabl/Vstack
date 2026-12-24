//! Vstack for KDE Plasma on Wayland: watches the clipboard, and shows the history beside the pointer
//! when the shortcut is pressed. The interface is in `ui/`.

mod apps;
mod bus;
mod clipboard;
mod desktop;
mod face;
mod kind;
mod list;
mod paste;
mod pause;
mod pointer;
mod queue;
mod sequence;
mod state;
mod ui;

use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};

use apps::Icons;
use bus::{News, Request};
use desktop::Order;
use kind::{Kind, Tab, color_values};
use list::List;
use pause::{Left, Pause};
use queue::Change;
use sequence::Sequence;
use serde::Deserialize;
use serde_json::{Value, json};
use smithay_client_toolkit::reexports::calloop::channel;
use vstack_ipc::Item;

/// Brings news from other threads to the one of the interface.
#[derive(Clone)]
pub struct Mailbox(mpsc::Sender<News>);

impl Mailbox {
    pub fn send(&self, news: News) {
        // Fails only while the program ends.
        if self.0.send(news).is_ok() {
            ui::wake();
        }
    }
}

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct App {
    inbox: mpsc::Receiver<News>,
    requests: mpsc::Sender<Request>,
    orders: channel::Sender<Order>,
    /// Asks where the mouse is.
    pointer: mpsc::Sender<()>,
    /// The number of the latest search.
    searches: Arc<AtomicU64>,
    pause: Arc<Mutex<Pause>>,
    list: List,
    icons: Icons,
    /// What to paste one after another.
    sequence: Sequence,
    /// The item in the preview, if the list only has its start.
    full: Option<Item>,
    /// The chosen item still has to be loaded, to be pasted like this.
    loading: Option<(String, Paste)>,
    /// For the interface.
    messages: Vec<Value>,
}

/// How to paste an item.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(tag = "how", rename_all = "lowercase")]
enum Paste {
    Rich,
    Plain,
    /// Changed in the way that suits it.
    Special,
    /// Only these lines.
    Lines {
        lines: Vec<usize>,
    },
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
    Tab {
        tab: usize,
    },
    /// Returns what the preview shows.
    Preview {
        id: String,
    },
    /// Put an item on the clipboard.
    Choose {
        id: String,
        #[serde(flatten)]
        how: Paste,
    },
    /// The popup is gone, so the keys arrive in the app.
    Paste,
    Pin {
        id: String,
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
}

fn main() -> ExitCode {
    if !ui::init() {
        eprintln!("vstack-kde: the interface can't be loaded");
        return ExitCode::FAILURE;
    }
    let (sender, inbox) = mpsc::channel();
    let news = Mailbox(sender);
    let pause = Arc::new(Mutex::new(Pause::open(state::file("paused"))));
    let orders = match desktop::start(pause.clone(), news.clone()) {
        Ok(orders) => orders,
        Err(error) => {
            eprintln!("vstack-kde: KDE's clipboard can't be used: {error}");
            return ExitCode::FAILURE;
        }
    };
    let (requests, requested) = mpsc::channel();
    let searches = Arc::new(AtomicU64::new(0));
    let pointer = pointer::start(news.clone());
    bus::start(requested, searches.clone(), news);
    if lock(&pause).left() == Some(Left::UntilResumed) {
        bus::notify("Vstack is still paused. Copies are not saved until you resume it in the popup.");
    }
    let mut app = App {
        inbox,
        requests,
        orders,
        pointer,
        searches,
        pause,
        list: List::default(),
        icons: Icons::default(),
        sequence: Sequence::default(),
        full: None,
        loading: None,
        messages: Vec::new(),
    };
    app.show(true);
    ExitCode::from(ui::run(app) as u8)
}

impl App {
    fn news(&mut self) {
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
            News::Copied(item, app) => {
                let change = self.list.add(item);
                self.change(Some(change));
                let origin = self.list.copied_from(app);
                self.change(origin);
                let _ = self.pointer.send(());
            }
            News::Pointer(x, y) => {
                self.messages.push(json!({"copied": [x, y], "calm": state::is_calm()}));
                return false;
            }
            News::Recent(items) => {
                self.list.load(items);
                self.show(false);
                self.messages.push(json!({"ready": true}));
                return false;
            }
            News::Found(number, items) if number == self.searches.load(Ordering::Relaxed) => {
                self.list.found(items);
            }
            News::Origins(origins) => self.list.learn(origins),
            News::Expired(ids) => self.list.expire(&ids),
            News::Pinned(id) => self.list.set_pinned(&id, true),
            News::Damaged(path) => {
                bus::notify(format!(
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
                self.show(false); // the times have changed
                self.messages.push(json!({"toggle": true, "calm": state::is_calm()}));
                return false;
            }
            News::KlipperGone => {
                let _ = self.orders.send(Order::ExpectPutBack);
                return false;
            }
            News::Found(..) => return false,
            News::Pasted(offer) => {
                let count = self.sequence.next().map_or(0, |(.., count)| count);
                let Some(item) = self.sequence.pasted(offer) else { return false };
                let change = self.list.touch(item);
                self.change(Some(change));
                if !self.offer_next() {
                    self.sequence.cancel();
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

    /// Pass a change on to the daemon.
    fn change(&self, change: Option<Change>) {
        if let Some(change) = change {
            let _ = self.requests.send(Request::Change(change));
        }
    }

    /// Tell the interface what is in the list. After a search it starts at the top again, otherwise the
    /// same item stays selected.
    fn show(&mut self, restart: bool) {
        let items = || (0..self.list.len()).filter_map(|index| self.list.get(index));
        self.icons.learn(items().map(|item| self.list.origin(&item.id).0));
        let rows = items().map(|item| {
            let (app, used_at) = self.list.origin(&item.id);
            let (excerpt, place) = (self.list.excerpt(&item.id), self.sequence.place(&item.id));
            face::face(item, self.list.kind(item), app, self.icons.get(app), used_at, excerpt, place)
        });
        let message = json!({
            "rows": rows.collect::<Vec<_>>(),
            "restart": restart,
            "tab": Tab::ALL.iter().position(|&tab| tab == self.list.tab()),
            "empty": self.list.is_unused(),
            "clearable": self.list.clearable(),
            "ordered": self.sequence.len(),
            "undo": self.list.undoable().map(|(count, left)| json!({"count": count, "left": left.as_millis() as u64})),
            "pause": self.paused(),
        });
        self.messages.push(message);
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
                eprintln!("vstack-kde: the interface asked for something unknown: {error}");
                return Value::Null;
            }
        };
        match call {
            Call::Open => drop(self.orders.send(Order::Remember)),
            Call::Reset { restore } => {
                if restore {
                    let _ = self.orders.send(Order::Restore);
                }
                self.full = None;
                self.loading = None;
                if !self.sequence.is_running() {
                    self.sequence.cancel();
                }
                self.list.show_tab(Tab::All);
                self.search(String::new());
            }
            Call::Search { text } => self.search(text),
            Call::Tab { tab } => {
                self.list.show_tab(Tab::ALL.get(tab).copied().unwrap_or_default());
                self.show(true);
            }
            Call::Preview { id } => return self.preview(&id),
            Call::Choose { id, how } => self.choose(&id, how),
            Call::Paste => drop(self.orders.send(Order::Paste)),
            Call::Pin { id } => {
                let change = self.list.position(&id).and_then(|index| self.list.toggle_pin(index));
                self.change(change);
                self.show(false);
            }
            Call::Delete { id } => {
                let change = self.list.position(&id).and_then(|index| self.list.remove(index));
                self.change(change);
                self.keep_ordered(|item| item.id != id);
                self.show(false);
            }
            Call::Clear => {
                let change = self.list.clear();
                self.change(Some(change));
                self.keep_ordered(|item| item.pinned);
                self.show(false);
            }
            Call::Undo => {
                let change = self.list.undo();
                let undone = change.is_some();
                self.change(change);
                if undone {
                    self.search_all();
                    self.show(false);
                }
                return undone.into();
            }
            Call::Order { id } => {
                if let Some(item) = self.item(&id).cloned() {
                    if item.formats.is_empty() {
                        // Found in the full history: its contents are still in the daemon.
                        let _ = self.requests.send(Request::Get(id));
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
                self.sequence.keep(|item| !item.formats.is_empty());
                if !self.offer_next() {
                    bus::notify("Those copies could not be loaded.");
                }
            }
            Call::Pause | Call::Keep | Call::Resume => {
                let mut pause = lock(&self.pause);
                match call {
                    Call::Pause => pause.start(),
                    Call::Keep => pause.keep(),
                    _ => pause.resume(),
                }
                drop(pause);
                self.messages.push(json!({"pause": self.paused()}));
            }
        }
        Value::Null
    }

    /// Show what matches, first from the recent items and then also from the full history.
    fn search(&mut self, query: String) {
        self.list.search(query);
        self.search_all();
        self.show(true);
    }

    /// Ask for matches from the full history.
    fn search_all(&mut self) {
        let number = self.searches.fetch_add(1, Ordering::Relaxed) + 1;
        let query = self.list.query();
        if !query.trim().is_empty() {
            let _ = self.requests.send(Request::Search(number, query.to_string()));
        }
    }

    /// Put the next item of the paste order on the clipboard. Returns false if none is left.
    fn offer_next(&mut self) -> bool {
        let Some((number, item)) = self.sequence.offer() else { return false };
        let _ = self.orders.send(Order::OfferNext(item, number));
        self.show_next();
        true
    }

    /// Tell the interface which item of the paste order is the next one.
    fn show_next(&mut self) {
        let next = self.sequence.next().filter(|_| self.sequence.is_running());
        let next = next.map_or(Value::Null, |(item, place, count)| {
            let mut next = face::face(item, self.list.kind(item), "", "", 0, None, place);
            next["count"] = count.into();
            next
        });
        self.messages.push(json!({"next": next}));
    }

    fn unorder(&mut self) {
        self.sequence.cancel();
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
    fn preview(&mut self, id: &str) -> Value {
        let Some(item) = self.item(id) else { return Value::Null };
        let full = self.full.as_ref().filter(|full| full.id == id);
        let partial = full.is_none() && item.formats.is_empty();
        if partial {
            let _ = self.requests.send(Request::Get(id.to_string()));
        }
        let (app, used_at) = self.list.origin(id);
        let text = full.map_or(&item.text, |full| &full.text).clone();
        let shown = Item { id: id.into(), text, pinned: item.pinned, formats: Vec::new() };
        face::preview(&shown, self.list.kind(item), app, used_at, partial)
    }

    fn choose(&mut self, id: &str, how: Paste) {
        self.unorder();
        let Some(item) = self.item(id).cloned() else {
            return self.messages.push(json!({"close": true}));
        };
        if item.formats.is_empty() {
            // Found in the full history: its contents are still in the daemon.
            let _ = self.requests.send(Request::Get(id.to_string()));
            self.loading = Some((id.to_string(), how));
        } else {
            self.offer(item, &how);
        }
    }

    /// Put an item on the clipboard, and at the top of the list.
    fn offer(&mut self, item: Item, how: &Paste) {
        let order = match changed(&item, self.list.kind(&item), how) {
            Some(text) => Order::Offer(Item { text, formats: Vec::new(), ..item.clone() }, true),
            None => Order::Offer(item.clone(), *how == Paste::Plain),
        };
        let _ = self.orders.send(order);
        let change = self.list.touch(item);
        self.change(Some(change));
        self.messages.push(json!({"offered": true}));
    }

    /// An item arrived from the full history, or it couldn't be loaded.
    fn loaded(&mut self, id: &str, item: Option<Item>) {
        if let Some(item) = &item {
            self.list.recognise(item);
            self.sequence.complete(item);
        }
        if let Some((_, how)) = self.loading.take_if(|(waiting, _)| waiting == id) {
            if let Some(item) = item {
                self.offer(item, &how);
            } else {
                bus::notify("That copy could not be loaded.");
                self.messages.push(json!({"close": true}));
            }
        } else if item.is_some() {
            self.full = item;
            self.messages.push(json!({"loaded": id}));
        }
    }
}

/// The text to paste instead of the item.
fn changed(item: &Item, kind: Kind, how: &Paste) -> Option<String> {
    let text = &item.text;
    match how {
        Paste::Rich | Paste::Plain => None,
        Paste::Text { text } => Some(text.clone()),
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
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paste(text: &str, how: &Paste) -> Option<String> {
        let item = Item { id: String::new(), text: text.into(), pinned: false, formats: Vec::new() };
        changed(&item, Kind::of(text), how)
    }

    #[test]
    fn a_clip_can_be_pasted_changed() {
        let special = |text: &str| paste(text, &Paste::Special).unwrap();
        assert_eq!(special("hello"), "HELLO");
        assert_eq!(special("def a(b):\n    return b"), "def a(b): return b");
        assert_eq!(special("https://example.com/a"), "example.com/a");
        assert_eq!(special("#2F6FB0"), "rgb(47, 111, 176)");
        assert_eq!(paste("a\nb\nc", &Paste::Lines { lines: vec![0, 2, 9] }).unwrap(), "a\nc");
        assert_eq!(paste("a", &Paste::Rich), None);
    }

    #[test]
    fn the_interface_is_understood() {
        let call = |value| Call::deserialize(&value).unwrap();
        let chosen = call(json!({"do": "choose", "id": "a", "how": "lines", "lines": [1, 2]}));
        assert!(matches!(chosen, Call::Choose { how: Paste::Lines { lines }, .. } if lines == [1, 2]));
        let chosen = call(json!({"do": "choose", "id": "a", "how": "rich"}));
        assert!(matches!(chosen, Call::Choose { how: Paste::Rich, .. }));
        assert!(matches!(call(json!({"do": "reset", "restore": true})), Call::Reset { restore: true }));
    }
}
