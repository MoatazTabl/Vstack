//! The latest items, and which of them the popup shows. Same rules as `extension/history.js`.

use std::collections::{HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

use vstack_ipc::Item;

use crate::bus::{MAX_ITEMS, Origin};
use crate::kind::{Kind, Tab};
use crate::queue::Change;

/// Of each recent item. The daemon searches the rest.
const SEARCH_CHARS: usize = 10_000;

#[derive(Default)]
pub struct List {
    /// Newest first.
    items: Vec<Item>,
    /// Matches from the full history that aren't in `items`. Without formats: the daemon has them.
    found: Vec<Item>,
    query: String,
    tab: Tab,
    rows: Vec<Row>,
    /// What each item is, once it was asked for.
    kinds: HashMap<String, Kind>,
    /// The app that each item was copied from, and when it was last used.
    origins: HashMap<String, (String, i64)>,
    /// Removed here, but the daemon may not know yet.
    removed: HashSet<String>,
}

#[derive(Clone, Copy)]
enum Row {
    Recent(usize),
    Found(usize),
}

impl List {
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn get(&self, index: usize) -> Option<&Item> {
        self.rows.get(index).map(|row| match *row {
            Row::Recent(index) => &self.items[index],
            Row::Found(index) => &self.found[index],
        })
    }

    pub fn position(&self, id: &str) -> Option<usize> {
        (0..self.len()).find(|&index| self.get(index).is_some_and(|item| item.id == id))
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn tab(&self) -> Tab {
        self.tab
    }

    pub fn show_tab(&mut self, tab: Tab) {
        self.tab = tab;
        self.filter();
    }

    /// Whether there is nothing at all.
    pub fn is_unused(&self) -> bool {
        self.items.is_empty() && self.query.is_empty() && self.tab == Tab::All
    }

    pub fn kind(&self, item: &Item) -> Kind {
        self.kinds.get(&item.id).copied().unwrap_or_else(|| Kind::of(&item.text))
    }

    /// The app that an item was copied from and when it was last used, as far as that is known.
    pub fn origin(&self, id: &str) -> (&str, i64) {
        self.origins.get(id).map_or(("", 0), |(app, used_at)| (app, *used_at))
    }

    pub fn learn(&mut self, origins: Vec<Origin>) {
        for (id, app, used_at) in origins {
            let known = self.origins.entry(id).or_default();
            // What was copied since then is newer.
            if known.0.is_empty() {
                known.0 = app;
            }
            known.1 = known.1.max(used_at);
        }
    }

    /// The latest copy came from this app.
    pub fn copied_from(&mut self, app: String) -> Option<Change> {
        let id = self.items.first()?.id.clone();
        self.origins.entry(id.clone()).or_default().0 = app.clone();
        (!app.is_empty()).then_some(Change::App { id, app })
    }

    /// Whether "Clear all" would do anything.
    pub fn clearable(&self) -> bool {
        self.items.iter().any(|item| !item.pinned)
    }

    /// Show what matches, or everything if the query is empty.
    pub fn search(&mut self, query: String) {
        self.query = query;
        self.found.clear();
        self.filter();
    }

    /// Matches from the full history.
    pub fn found(&mut self, items: Vec<Item>) {
        self.found = items;
        self.filter();
    }

    /// Items from the daemon. They are older than what is here.
    pub fn load(&mut self, items: Vec<Item>) {
        for item in items {
            let known = |old: &Item| old.id == item.id || old.formats == item.formats;
            if (self.items.len() < MAX_ITEMS || item.pinned)
                && !self.removed.contains(&item.id)
                && !self.items.iter().any(known)
            {
                self.items.push(item);
            }
        }
        self.filter();
    }

    pub fn add(&mut self, mut item: Item) -> Change {
        if let Some(old) = self.items.iter().position(|old| old.formats == item.formats) {
            item = self.items.remove(old);
        }
        let change = Change::Add(item.clone());
        self.put_first(item);
        change
    }

    /// Move an item to the top. It may come from the full history.
    pub fn touch(&mut self, item: Item) -> Change {
        self.items.retain(|old| old.id != item.id);
        let change = Change::Touch(item.id.clone());
        self.put_first(item);
        change
    }

    pub fn remove(&mut self, index: usize) -> Option<Change> {
        let id = self.get(index)?.id.clone();
        self.items.retain(|item| item.id != id);
        self.found.retain(|item| item.id != id);
        self.removed.insert(id.clone());
        self.filter();
        Some(Change::remove(id))
    }

    /// The daemon removed these. One that is pinned by now is kept here, and can still be pasted.
    pub fn expire(&mut self, ids: &[String]) {
        let ids: HashSet<&String> = ids.iter().collect();
        let stays = |item: &Item| item.pinned || !ids.contains(&item.id);
        self.items.retain(stays);
        self.found.retain(stays);
        self.filter();
    }

    pub fn toggle_pin(&mut self, index: usize) -> Option<Change> {
        let item = self.get(index)?;
        let (id, pinned) = (item.id.clone(), !item.pinned);
        self.set_pinned(&id, pinned);
        Some(Change::pin(id, pinned))
    }

    pub fn set_pinned(&mut self, id: &str, pinned: bool) {
        let both = self.items.iter_mut().chain(&mut self.found);
        both.filter(|item| item.id == id).for_each(|item| item.pinned = pinned);
        if self.tab == Tab::Pinned {
            self.filter();
        }
    }

    /// Remove everything that isn't pinned.
    pub fn clear(&mut self) -> Change {
        let gone = self.items.iter().chain(&self.found).filter(|item| !item.pinned);
        self.removed.extend(gone.map(|item| item.id.clone()));
        self.items.retain(|item| item.pinned);
        self.found.retain(|item| item.pinned);
        self.filter();
        Change::CLEAR
    }

    /// Everything again, oldest first, for a new and empty history file.
    pub fn refill(&self) -> Vec<Change> {
        let changes = self.items.iter().rev().flat_map(|item| {
            let (id, app) = (item.id.clone(), self.origin(&item.id).0.to_string());
            [Some(Change::Add(item.clone())), (!app.is_empty()).then_some(Change::App { id, app })]
        });
        changes.flatten().collect()
    }

    fn put_first(&mut self, item: Item) {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs() as i64);
        self.origins.entry(item.id.clone()).or_default().1 = now;
        self.items.insert(0, item);
        if self.items.len() > MAX_ITEMS {
            // Pinned ones are always listed, however many there are.
            let oldest = self.items.iter().rposition(|item| !item.pinned).filter(|&index| index > 0);
            oldest.map(|index| self.items.remove(index));
        }
        self.filter();
    }

    fn filter(&mut self) {
        let query = self.query.to_lowercase();
        let terms: Vec<&str> = query.split_whitespace().collect();
        let matches = |item: &Item| {
            terms.is_empty() || {
                let text = item.text.chars().take(SEARCH_CHARS).collect::<String>().to_lowercase();
                terms.iter().all(|term| text.contains(term))
            }
        };
        let recent: Vec<usize> = (0..self.items.len()).filter(|&index| matches(&self.items[index])).collect();
        // The daemon also finds other spellings and typos, among the recent items too.
        let more = self.found.iter().enumerate().filter_map(|(index, found)| {
            match self.items.iter().position(|item| item.id == found.id) {
                Some(known) => (!recent.contains(&known)).then_some(Row::Recent(known)),
                None => Some(Row::Found(index)),
            }
        });
        let more: Vec<Row> = if terms.is_empty() { Vec::new() } else { more.collect() };
        let rows = recent.into_iter().map(Row::Recent).chain(more);
        for item in self.items.iter().chain(&self.found) {
            if !self.kinds.contains_key(&item.id) {
                self.kinds.insert(item.id.clone(), Kind::of(&item.text));
            }
        }
        // Those of items that are gone.
        if self.kinds.len() > 4 * MAX_ITEMS + 2 * (self.items.len() + self.found.len()) {
            let ids: HashSet<&String> = self.items.iter().chain(&self.found).map(|item| &item.id).collect();
            self.kinds.retain(|id, _| ids.contains(id));
            self.origins.retain(|id, _| ids.contains(id));
        }
        self.rows = rows
            .filter(|row| {
                let item = match *row {
                    Row::Recent(index) => &self.items[index],
                    Row::Found(index) => &self.found[index],
                };
                self.tab.shows(self.kind(item), item.pinned)
            })
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, text: &str) -> Item {
        Item { id: id.into(), text: text.into(), pinned: false, formats: vec![("t".into(), text.into())] }
    }

    fn match_of(id: &str, text: &str) -> Item {
        Item { formats: Vec::new(), ..item(id, text) }
    }

    fn shown(list: &List) -> String {
        (0..list.len()).map(|index| list.get(index).unwrap().id.as_str()).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn new_copies_and_used_ones_go_to_the_top() {
        let mut list = List::default();
        list.add(item("a", "one"));
        list.load(vec![item("old", "one"), item("b", "two"), item("c", "three")]);
        assert_eq!(shown(&list), "a b c", "a copy made before the history arrived stays first, and once");
        let Change::Add(sent) = list.add(item("x", "three")) else { panic!() };
        assert_eq!((sent.id.as_str(), shown(&list).as_str()), ("c", "c a b"));
        list.touch(item("b", "two"));
        assert_eq!(shown(&list), "b c a");
    }

    #[test]
    fn the_limit_drops_the_oldest_unpinned_item() {
        let mut list = List::default();
        list.load((0..MAX_ITEMS).map(|n| item(&n.to_string(), &n.to_string())).collect());
        list.toggle_pin(MAX_ITEMS - 1);
        list.add(item("new", "new"));
        assert_eq!(list.len(), MAX_ITEMS);
        assert!(list.position("199").is_some() && list.position("198").is_none());
        let pinned = |id: &str| Item { pinned: true, ..item(id, id) };
        list.load(vec![item("late", "late"), pinned("old"), pinned("older")]);
        assert_eq!(list.len(), MAX_ITEMS + 2, "older pinned ones are listed too");
        assert!(list.position("late").is_none());
        for n in 0..2 * MAX_ITEMS {
            list.add(pinned(&format!("p{n}")));
        }
        assert_eq!(list.len(), 2 * MAX_ITEMS + 3, "no pinned one is dropped");
    }

    #[test]
    fn search_adds_matches_from_the_full_history() {
        let mut list = List::default();
        list.load(vec![item("a", "Red apple"), item("b", "أحمد"), item("c", "green")]);
        list.search("APP red".into());
        assert_eq!(shown(&list), "a");
        list.search("احمد".into());
        assert_eq!(shown(&list), "");
        list.found(vec![match_of("b", "أحمد"), match_of("z", "احمد علي")]);
        assert_eq!(shown(&list), "b z");
        assert!(!list.get(0).unwrap().formats.is_empty() && list.get(1).unwrap().formats.is_empty());
        list.toggle_pin(1);
        assert!(list.get(1).unwrap().pinned);
        list.search(String::new());
        assert_eq!(shown(&list), "a b c");
    }

    #[test]
    fn tabs_show_one_kind() {
        let mut list = List::default();
        list.load(vec![item("a", "hello"), item("b", "https://example.com"), item("c", "cargo build")]);
        list.show_tab(Tab::Links);
        assert_eq!(shown(&list), "b");
        list.show_tab(Tab::Pinned);
        assert_eq!((shown(&list).as_str(), list.is_unused()), ("", false));
        list.set_pinned("a", true);
        list.show_tab(Tab::Pinned);
        assert_eq!(shown(&list), "a");
        list.toggle_pin(0);
        assert_eq!(shown(&list), "", "an unpinned item leaves this tab");
    }

    #[test]
    fn remembers_the_app_of_a_copy() {
        let mut list = List::default();
        list.add(item("a", "one"));
        assert!(matches!(list.copied_from("Kate".into()), Some(Change::App { id, .. }) if id == "a"));
        list.learn(vec![("a".into(), "Old".into(), 5), ("b".into(), "Firefox".into(), 7)]);
        assert_eq!(list.origin("a").0, "Kate");
        assert!(list.origin("a").1 > 5);
        assert_eq!(list.origin("b"), ("Firefox", 7));
        assert_eq!(list.refill().len(), 2);
        assert!(list.copied_from(String::new()).is_none());
    }

    #[test]
    fn expired_items_leave_the_list() {
        let mut list = List::default();
        list.load(vec![item("a", "one"), item("b", "two"), item("c", "three")]);
        list.toggle_pin(1);
        list.expire(&["b".into(), "c".into(), "unknown".into()]);
        assert_eq!(shown(&list), "a b");
    }

    #[test]
    fn removed_items_do_not_come_back() {
        let mut list = List::default();
        list.load(vec![item("a", "one"), item("b", "two"), item("c", "three")]);
        assert!(list.remove(0).is_some());
        assert!(list.remove(5).is_none());
        list.toggle_pin(1);
        assert!(list.clearable());
        list.clear();
        assert_eq!((shown(&list).as_str(), list.clearable()), ("c", false));
        // What the daemon had before it heard of all this.
        list.load(vec![item("a", "one"), item("b", "two"), item("c", "three"), item("d", "older, pinned")]);
        assert_eq!(shown(&list), "c d");
    }
}
