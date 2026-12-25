//! The latest items, and which of them the popup shows. Same rules as `extension/history.js`.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use vstack_ipc::{Item, UNDO};
use vstack_kind::{Rank, fold};

use crate::face::Secret;
use crate::kind::{self, Kind, Tab};
use crate::large::Files;
use crate::queue::Change;

/// Of each recent item. The daemon searches the rest.
const SEARCH_CHARS: usize = 10_000;

/// Kept in memory, for the popup.
pub const MAX_ITEMS: usize = 200;

/// A match. The text of the item is only the part to show, and `marks` is what matched in it: the
/// first character and the one after the last.
pub struct Found {
    pub item: Item,
    pub marks: Vec<(u32, u32)>,
    pub mimes: Vec<String>,
    /// The name of its kind, or empty if the history is too old to tell.
    pub kind: String,
    /// None if the history is too old to tell.
    pub rank: Option<Rank>,
}

/// The ids of what is a password or key and deleted soon, and of what only looks like one.
pub type Secrets = (HashSet<String>, HashSet<String>);

/// The id, the name of the app, and seconds since 1970.
pub type Origin = (String, String, i64);

#[derive(Default)]
pub struct List {
    /// Newest first. The latest ones, more after `load_older`, and every pinned one.
    items: Vec<Item>,
    /// Those of them that may not directly follow the one before. They are pinned, and at the end.
    apart: HashSet<String>,
    /// How many are kept besides `apart`, or 0 for the usual.
    extended: usize,
    /// Whether the daemon has no other ones.
    complete: bool,
    /// Matches from the full history that aren't in `items`. Without formats: the daemon has them.
    found: Vec<Item>,
    /// Where the daemon found the query, in recent items too.
    excerpts: HashMap<String, Excerpt>,
    /// The ranks of what the daemon found, and their order.
    ranks: HashMap<String, (Option<Rank>, usize)>,
    /// The rows up to the selected one when that arrived. They stay where they are.
    fixed: Vec<String>,
    query: String,
    /// Whether `found`, `excerpts` and `ranks` are still those of the last query, like the rows.
    outdated: bool,
    /// How well each item matches it, as far as somebody looked.
    matching: Matching,
    tab: Tab,
    rows: Vec<Row>,
    /// What each item is, once it was asked for.
    kinds: HashMap<String, Kind>,
    /// The app that each item was copied from, and when it was last used.
    origins: HashMap<String, (String, i64)>,
    /// What shouldn't be shown.
    secrets: Secrets,
    /// Removed here, but the daemon may not know yet.
    removed: HashSet<String>,
    /// The latest removals, which can still be undone.
    removals: Vec<Removal>,
    /// The number of the last `clear`.
    cleared: i64,
}

/// The part of a text with a match, and what matched: the first character and the one after the last.
pub type Excerpt = (String, Vec<(u32, u32)>);

/// None for items that don't match.
pub type Matching = HashMap<String, Option<Rank>>;

struct Removal {
    /// The ids of all items before it, in order.
    before: Vec<String>,
    gone: Vec<Item>,
    /// Also of matches that weren't in the list.
    ids: Vec<String>,
    undo: Change,
    time: Instant,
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

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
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
        self.fixed.clear();
        self.filter();
    }

    /// Whether there is nothing at all.
    pub fn is_unused(&self) -> bool {
        self.items.is_empty() && self.query.is_empty() && self.tab == Tab::All
    }

    pub fn kind(&self, item: &Item) -> Kind {
        self.kinds.get(&item.id).copied().unwrap_or_else(|| kind::of_item(item))
    }

    /// The whole text of an item is known now, not only a part.
    pub fn recognise(&mut self, item: &Item) {
        self.kinds.insert(item.id.clone(), kind::of_item(item));
    }

    /// What to show of an item instead of its start.
    pub fn excerpt(&self, id: &str) -> Option<&Excerpt> {
        self.excerpts.get(id)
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

    pub fn set_secrets(&mut self, secrets: Secrets) {
        self.secrets = secrets;
    }

    pub fn secret(&self, id: &str) -> Option<Secret> {
        let (certain, guessed) = &self.secrets;
        let guessed = guessed.contains(id).then_some(Secret::Guessed);
        if certain.contains(id) { Some(Secret::Certain) } else { guessed }
    }

    /// The user says whether this is a password or key.
    pub fn mark(&mut self, id: String, secret: bool) -> Change {
        self.secrets.1.remove(&id);
        if secret {
            self.secrets.0.insert(id.clone());
        } else {
            self.secrets.0.remove(&id);
        }
        Change::secret(id, secret)
    }

    pub fn latest(&self) -> Option<&Item> {
        self.items.first()
    }

    /// One of the recent items, also if the popup doesn't show it.
    pub fn recent(&self, id: &str) -> Option<&Item> {
        self.items.iter().find(|item| item.id == id)
    }

    /// The latest copy came from the app with this name and id.
    pub fn copied_from(&mut self, app: String, source: String) -> Option<Change> {
        let id = self.items.first()?.id.clone();
        self.origins.entry(id.clone()).or_default().0 = app.clone();
        (!app.is_empty()).then_some(Change::App { id, app, source })
    }

    /// Whether "Clear all" would do anything.
    pub fn clearable(&self) -> bool {
        self.items.iter().any(|item| !item.pinned)
    }

    /// Show what matches, or everything if the query is empty.
    pub fn search(&mut self, query: String) {
        self.start_search(query);
        self.filter();
    }

    /// The same, but first somebody else can look through these texts, because that may take a while. What
    /// they find goes to `finish_search`. If something else happens before, the list looks itself.
    pub fn start_search(&mut self, query: String) -> Texts {
        self.query = query;
        self.matching.clear();
        self.fixed.clear();
        self.outdated = true;
        let texts = self.items.iter().filter(|_| self.is_searching());
        let texts = texts.map(|item| (item.id.clone(), start(&item.text).to_string())).collect();
        Texts { query: fold(self.query.chars()), texts }
    }

    pub fn finish_search(&mut self, matching: Matching) {
        self.matching.extend(matching);
        self.filter();
    }

    fn is_searching(&self) -> bool {
        !self.query.trim().is_empty()
    }

    /// Matches from the full history, the best first. The rows up to the one with the id `selected`, or else the
    /// first one, stay where they are, because somebody may be about to paste it.
    pub fn found(&mut self, found: Vec<Found>, selected: &str) {
        self.fixed.clear();
        if !std::mem::take(&mut self.outdated) {
            let last = self.position(selected).unwrap_or(0);
            let ids = (0..=last).filter_map(|index| Some(self.get(index)?.id.clone()));
            self.fixed = ids.collect();
        }
        let ranks = found.iter().zip(0..).map(|(found, place)| (found.item.id.clone(), (found.rank, place)));
        self.ranks = ranks.collect();
        self.excerpts = found
            .iter()
            // Of a password it tells nothing.
            .filter(|found| !found.item.text.is_empty())
            .map(|found| (found.item.id.clone(), (found.item.text.clone(), found.marks.clone())))
            .collect();
        for Found { item, mimes, kind, .. } in &found {
            // The text is only a part, so what the history says counts.
            let kind = || Kind::named(kind, Kind::of_formats(mimes.iter(), &item.text));
            self.kinds.entry(item.id.clone()).or_insert_with(kind);
        }
        self.found = found.into_iter().map(|found| found.item).collect();
        self.filter();
    }

    /// The latest items from the daemon, and after `count` of them those that are only here because they are
    /// pinned. They are older than what is here already.
    pub fn load(&mut self, items: Vec<Item>, count: usize) {
        for (index, item) in items.into_iter().enumerate() {
            if index < count {
                self.apart.remove(&item.id);
            }
            let known = |old: &Item| old.id == item.id || same(old, &item);
            if (self.items.len() < self.limit() || item.pinned)
                && !self.removed.contains(&item.id)
                && !self.items.iter().any(known)
            {
                if index >= count {
                    self.apart.insert(item.id.clone());
                }
                self.items.push(item);
            }
        }
        self.complete |= count < MAX_ITEMS;
        self.filter();
    }

    pub fn is_complete(&self) -> bool {
        self.complete
    }

    fn limit(&self) -> usize {
        MAX_ITEMS.max(self.extended)
    }

    /// The item to load older ones after.
    pub fn oldest(&self) -> Option<&str> {
        self.items.iter().map(|item| item.id.as_str()).rfind(|id| !self.apart.contains(*id))
    }

    /// The items that directly follow `oldest`.
    pub fn load_older(&mut self, mut items: Vec<Item>) {
        items.retain(|item| {
            let known = self.items.iter().any(|old| old.id == item.id);
            !self.removed.contains(&item.id) && (!known || self.apart.contains(&item.id))
        });
        for item in &mut items {
            self.kinds.entry(item.id.clone()).or_insert_with(|| kind::of_item(item));
            // The daemon left the contents out.
            item.formats.clear();
        }
        let ids: Vec<String> = items.iter().map(|item| item.id.clone()).collect();
        // A pinned one that is here already moves to its place, with its contents.
        for item in &mut items {
            if let Some(index) = self.items.iter().position(|old| old.id == item.id) {
                *item = self.items.remove(index);
            }
        }
        let end = |ids: &mut dyn DoubleEndedIterator<Item = &String>, count: usize| {
            count - ids.rev().take_while(|id| self.apart.contains(*id)).count()
        };
        let place = end(&mut self.items.iter().map(|item| &item.id), self.items.len());
        self.items.splice(place..place, items);
        for removal in &mut self.removals {
            // So that undoing it still finds the right place.
            removal.before.retain(|id| !ids.contains(id));
            let place = end(&mut removal.before.iter(), removal.before.len());
            removal.before.splice(place..place, ids.iter().cloned());
        }
        self.extended = self.limit() + ids.len();
        self.apart.retain(|id| !ids.contains(id));
        self.complete = ids.is_empty();
        self.filter();
    }

    /// Forget what `load_older` brought.
    pub fn trim(&mut self) {
        self.extended = 0;
        self.drop_oldest();
        self.apart.retain(|id| self.items.iter().any(|item| item.id == *id));
        self.filter();
    }

    /// Only keep as many as are wanted, but every pinned one.
    fn drop_oldest(&mut self) {
        let limit = self.limit();
        let Some(first) = self.items.iter().skip(limit).position(|item| !item.pinned) else { return };
        self.complete = false;
        let rest = self.items.split_off(limit + first).into_iter().filter(|item| item.pinned);
        for item in rest {
            // What was before it may be gone.
            self.apart.insert(item.id.clone());
            self.items.push(item);
        }
    }

    pub fn add(&mut self, mut item: Item, files: Files) -> Change {
        if let Some(old) = self.items.iter().position(|old| same(old, &item)) {
            item = self.items.remove(old);
        }
        let change = Change::Add(item.clone(), files);
        self.put_first(item);
        change
    }

    /// The daemon found the contents of an item under another id, which is gone now.
    pub fn replace(&mut self, id: &str, before: &str) {
        let pinned = self.items.iter().any(|item| item.id == before && item.pinned);
        self.items.retain(|item| item.id != before);
        if pinned {
            self.set_pinned(id, true);
        }
        self.filter();
    }

    /// Of all copied files.
    pub fn paths(&self) -> Vec<String> {
        let files = self.items.iter().chain(&self.found).filter(|item| self.kind(item) == Kind::Files);
        files.flat_map(|item| item.text.lines().map(String::from)).collect()
    }

    /// Move an item to the top. It may come from the full history.
    pub fn touch(&mut self, item: Item) -> Change {
        self.items.retain(|old| old.id != item.id);
        let change = Change::Touch(item.id.clone());
        self.put_first(item);
        change
    }

    /// The same because it was pasted.
    pub fn pasted(&mut self, item: Item) -> Change {
        let id = item.id.clone();
        self.touch(item);
        Change::Paste { id, at: now() }
    }

    pub fn remove(&mut self, index: usize) -> Option<Change> {
        let id = self.get(index)?.id.clone();
        self.take_out(|item| item.id == id, Change::restore(id.clone()));
        Some(Change::remove(id))
    }

    fn take_out(&mut self, test: impl Fn(&Item) -> bool, undo: Change) {
        self.removals.retain(|removal| removal.time.elapsed() <= UNDO);
        let before = self.items.iter().map(|item| item.id.clone()).collect();
        let gone: Vec<Item> = self.items.extract_if(.., |item| test(item)).collect();
        let found = self.found.extract_if(.., |item| test(item));
        let ids: Vec<String> =
            gone.iter().map(|item| item.id.clone()).chain(found.map(|item| item.id)).collect();
        self.removed.extend(ids.iter().cloned());
        self.removals.push(Removal { before, gone, ids, undo, time: Instant::now() });
        self.filter();
    }

    /// How many the last removal took away, and how long it can still be undone.
    pub fn undoable(&self) -> Option<(usize, Duration)> {
        let last = self.removals.last()?;
        let left = UNDO.checked_sub(last.time.elapsed())?;
        Some((last.ids.len(), left))
    }

    /// Bring back what was removed last, if that was only seconds ago. Returns nothing if it wasn't.
    pub fn undo(&mut self) -> Vec<Change> {
        self.removals.retain(|removal| removal.time.elapsed() <= UNDO);
        let Some(Removal { before, gone, ids, undo, .. }) = self.removals.pop() else { return Vec::new() };
        let mut changes = vec![undo];
        self.removed.retain(|id| !ids.contains(id));
        let (twice, gone): (Vec<Item>, _) =
            gone.into_iter().partition(|item| self.items.iter().any(|other| same(other, item)));
        self.items.extend(gone);
        // What came since then stays at the top.
        self.items.sort_by_key(|item| before.iter().position(|id| *id == item.id).map(|place| place + 1));
        // If the same was copied again meanwhile, they become one. The daemon does the same.
        for old in twice {
            if let Some(item) = self.items.iter_mut().find(|item| same(item, &old)) {
                let again = std::mem::replace(&mut item.id, old.id);
                item.pinned |= old.pinned;
                // It may still wait, and would stay in the history if the old one is removed again.
                changes.push(Change::remove(again));
                if item.pinned {
                    changes.push(Change::pin(item.id.clone(), true));
                }
            }
        }
        self.filter();
        changes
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
        // The time, so that it is new after a restart too.
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_micros() as i64);
        self.cleared = now.max(self.cleared + 1);
        self.take_out(|item| !item.pinned, Change::unclear(self.cleared));
        Change::clear(self.cleared)
    }

    /// Everything again, oldest first, for a new and empty history file. Except for what isn't here: large
    /// contents, and those of older items, were with the old one.
    pub fn refill(&mut self) -> Vec<Change> {
        self.items.retain(|item| item.large.is_empty() && !item.formats.is_empty());
        self.apart.clear();
        self.extended = 0;
        self.complete = true;
        self.filter();
        let changes = self.items.iter().rev().flat_map(|item| {
            let (id, app) = (item.id.clone(), self.origin(&item.id).0.to_string());
            [
                Some(Change::Add(item.clone(), Files::new())),
                (!app.is_empty()).then_some(Change::App { id, app, source: String::new() }),
            ]
        });
        changes.flatten().collect()
    }

    fn put_first(&mut self, item: Item) {
        self.origins.entry(item.id.clone()).or_default().1 = now();
        self.apart.remove(&item.id);
        self.items.insert(0, item);
        self.drop_oldest();
        self.filter();
    }

    fn filter(&mut self) {
        if std::mem::take(&mut self.outdated) {
            self.found.clear();
            self.excerpts.clear();
            self.ranks.clear();
        }
        let rows = self.ranked();
        for item in self.items.iter().chain(&self.found) {
            if !self.kinds.contains_key(&item.id) {
                self.kinds.insert(item.id.clone(), kind::of_item(item));
            }
        }
        // Those of items that are gone.
        if self.kinds.len() > 4 * MAX_ITEMS + 2 * (self.items.len() + self.found.len()) {
            let ids: HashSet<&String> = self.items.iter().chain(&self.found).map(|item| &item.id).collect();
            self.kinds.retain(|id, _| ids.contains(id));
            self.origins.retain(|id, _| ids.contains(id));
        }
        self.rows = rows
            .into_iter()
            .filter(|row| {
                let item = match *row {
                    Row::Recent(index) => &self.items[index],
                    Row::Found(index) => &self.found[index],
                };
                self.tab.shows(self.kind(item), item.pinned)
            })
            .collect();
    }
    /// What matches the query, or everything without one, in the order to show it.
    fn ranked(&mut self) -> Vec<Row> {
        if !self.is_searching() {
            return (0..self.items.len()).map(Row::Recent).collect();
        }
        let query = fold(self.query.chars());
        // By the rank, and then the newest first. The daemon knows best how good its matches are, but it only
        // returns some, and what was just copied may not be there yet.
        let mut rows = Vec::new();
        for (index, item) in self.items.iter().enumerate() {
            let here = *self.matching.entry(item.id.clone()).or_insert_with(|| rank(&item.text, &query));
            let known = self.ranks.get(&item.id);
            let Some(rank) = known.map_or(here, |(rank, _)| rank.or(here).or(Some(Rank::Typos))) else {
                continue;
            };
            let place = match known {
                _ if rank <= Rank::Words && !self.apart.contains(&item.id) => (0, index),
                Some((_, place)) => (1, *place),
                None => (2, index),
            };
            rows.push((rank, place, Row::Recent(index)));
        }
        let recent: HashSet<&String> = self.items.iter().map(|item| &item.id).collect();
        for (index, item) in self.found.iter().enumerate().filter(|(_, item)| !recent.contains(&item.id)) {
            let (rank, place) = self.ranks.get(&item.id).copied().unwrap_or((None, index));
            rows.push((rank.unwrap_or(Rank::Typos), (1, place), Row::Found(index)));
        }
        rows.sort_by_key(|&(rank, place, _)| (rank, place));
        let mut rows: Vec<Row> = rows.into_iter().map(|(.., row)| row).collect();
        if !self.fixed.is_empty() {
            let places: HashMap<&String, usize> = self.fixed.iter().zip(0..).collect();
            let id = |row: &Row| match *row {
                Row::Recent(index) => &self.items[index].id,
                Row::Found(index) => &self.found[index].id,
            };
            rows.sort_by_key(|row| places.get(id(row)).copied().unwrap_or(usize::MAX));
        }
        rows
    }
}

/// The start of the texts of the recent items, to look for the words of a query.
pub struct Texts {
    /// Folded.
    query: String,
    texts: Vec<(String, String)>,
}

impl Texts {
    pub fn is_empty(&self) -> bool {
        self.texts.is_empty()
    }

    /// How well the items match.
    pub fn look(self) -> Matching {
        let Self { query, texts } = self;
        texts.into_iter().map(|(id, text)| (id, rank(&text, &query))).collect()
    }
}

/// The same as in the history, except for accents.
fn rank(text: &str, query: &str) -> Option<Rank> {
    // Nothing is left of vowel marks alone.
    if query.trim().is_empty() {
        return None;
    }
    Rank::of(&fold(text.chars().take(SEARCH_CHARS)), query)
}

/// At least `SEARCH_CHARS` of a text, found without looking at each character.
fn start(text: &str) -> &str {
    let end = text.len().min(SEARCH_CHARS * 4);
    let end = (0..=end).rev().find(|&end| text.is_char_boundary(end));
    &text[..end.unwrap_or(0)]
}

/// In seconds since 1970.
fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs() as i64)
}

/// Whether two items have the same contents. Only the daemon can tell that of large ones.
fn same(one: &Item, other: &Item) -> bool {
    !one.formats.is_empty() && one.formats == other.formats && one.large.is_empty() && other.large.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::queue::Lasting;

    fn item(id: &str, text: &str) -> Item {
        Item {
            id: id.into(),
            text: text.into(),
            pinned: false,
            formats: vec![("t".into(), text.into())],
            large: Vec::new(),
        }
    }

    fn match_of(id: &str, text: &str) -> Found {
        Found {
            item: Item { formats: Vec::new(), ..item(id, text) },
            marks: vec![(0, 4)],
            mimes: vec!["t".into()],
            kind: String::new(),
            rank: None,
        }
    }

    fn ranked(id: &str, rank: Rank) -> Found {
        Found { rank: Some(rank), ..match_of(id, id) }
    }

    /// All of them are the latest ones.
    fn load(list: &mut List, items: Vec<Item>) {
        let count = items.len();
        list.load(items, count);
    }

    fn shown(list: &List) -> String {
        (0..list.len()).map(|index| list.get(index).unwrap().id.as_str()).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn new_copies_and_used_ones_go_to_the_top() {
        let mut list = List::default();
        list.add(item("a", "one"), Files::new());
        load(&mut list, vec![item("old", "one"), item("b", "two"), item("c", "three")]);
        assert_eq!(shown(&list), "a b c", "a copy made before the history arrived stays first, and once");
        let Change::Add(sent, _) = list.add(item("x", "three"), Files::new()) else { panic!() };
        assert_eq!((sent.id.as_str(), shown(&list).as_str()), ("c", "c a b"));
        list.touch(item("b", "two"));
        assert_eq!(shown(&list), "b c a");
    }

    #[test]
    fn the_limit_drops_the_oldest_unpinned_item() {
        let mut list = List::default();
        load(&mut list, (0..MAX_ITEMS).map(|n| item(&n.to_string(), &n.to_string())).collect());
        list.toggle_pin(MAX_ITEMS - 1);
        list.add(item("new", "new"), Files::new());
        assert_eq!(list.len(), MAX_ITEMS + 1, "a pinned one stays besides the latest");
        assert!(list.position("199").is_some() && list.position("198").is_some());
        list.add(item("newer", "newer"), Files::new());
        assert!(list.position("199").is_some() && list.position("198").is_none());
        let pinned = |id: &str| Item { pinned: true, ..item(id, id) };
        load(&mut list, vec![item("late", "late"), pinned("old"), pinned("older")]);
        assert_eq!(list.len(), MAX_ITEMS + 3, "older pinned ones are listed too");
        assert!(list.position("late").is_none());
        for n in 0..2 * MAX_ITEMS {
            list.add(pinned(&format!("p{n}")), Files::new());
        }
        assert_eq!(list.len(), 2 * MAX_ITEMS + 3, "no pinned one is dropped");
    }

    #[test]
    fn search_adds_matches_from_the_full_history() {
        let mut list = List::default();
        load(&mut list, vec![item("a", "Red apple"), item("b", "أحمد"), item("c", "green")]);
        list.search("APP red".into());
        assert_eq!(shown(&list), "a");
        list.search("احمد".into());
        assert_eq!(shown(&list), "b", "folded like in the history");
        list.found(vec![match_of("b", "أحمد"), match_of("z", "احمد علي")], "");
        assert_eq!(list.excerpt("b").unwrap().1, [(0, 4)]);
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
        load(&mut list, vec![item("a", "hello"), item("b", "https://example.com"), item("c", "cargo build")]);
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
    fn images_and_files_have_tabs_of_their_own() {
        let image = |id: &str| Item {
            large: vec![("image/png".into(), 5)],
            formats: Vec::new(),
            ..item(id, "Image")
        };
        let mut list = List::default();
        let files = vec![("text/uri-list".into(), b"file:///tmp/a".to_vec())];
        load(&mut list, vec![item("a", "text"), Item { formats: files, ..item("b", "/tmp/a") }, image("c")]);
        list.toggle_pin(2);
        list.add(image("new"), Files::new());
        list.found(vec![Found { mimes: vec!["image/png".into()], ..match_of("old", "Image") }], "");
        assert_eq!((shown(&list), list.paths()), ("new a b c".into(), vec!["/tmp/a".to_string()]));
        list.replace("new", "c");
        assert_eq!(shown(&list), "new a b");
        assert!(list.get(0).unwrap().pinned);
        list.search("ima".into());
        list.found(vec![Found { mimes: vec!["image/png".into()], ..match_of("old", "Image") }], "");
        list.show_tab(Tab::Images);
        assert_eq!(shown(&list), "new old");
        list.search(String::new());
        list.show_tab(Tab::Files);
        assert_eq!(shown(&list), "b");
        assert_eq!(list.refill().len(), 2);
    }

    #[test]
    fn remembers_the_app_of_a_copy() {
        let mut list = List::default();
        list.add(item("a", "one"), Files::new());
        assert!(
            matches!(list.copied_from("Kate".into(), "org.kde.kate".into()), Some(Change::App { id, .. }) if id == "a")
        );
        list.learn(vec![("a".into(), "Old".into(), 5), ("b".into(), "Firefox".into(), 7)]);
        assert_eq!(list.origin("a").0, "Kate");
        assert!(list.origin("a").1 > 5);
        assert_eq!(list.origin("b"), ("Firefox", 7));
        assert_eq!(list.refill().len(), 2);
        assert!(list.copied_from(String::new(), String::new()).is_none());
    }

    #[test]
    fn expired_items_leave_the_list() {
        let mut list = List::default();
        load(&mut list, vec![item("a", "one"), item("b", "two"), item("c", "three")]);
        list.toggle_pin(1);
        list.expire(&["b".into(), "c".into(), "unknown".into()]);
        assert_eq!(shown(&list), "a b");
    }

    #[test]
    fn removed_items_do_not_come_back() {
        let mut list = List::default();
        load(&mut list, vec![item("a", "one"), item("b", "two"), item("c", "three")]);
        assert!(list.remove(0).is_some());
        assert!(list.remove(5).is_none());
        list.toggle_pin(1);
        assert!(list.clearable());
        list.clear();
        assert_eq!((shown(&list).as_str(), list.clearable()), ("c", false));
        // What the daemon had before it heard of all this.
        load(
            &mut list,
            vec![item("a", "one"), item("b", "two"), item("c", "three"), item("d", "older, pinned")],
        );
        assert_eq!(shown(&list), "c d");
    }

    #[test]
    fn removals_can_be_undone() {
        let mut list = List::default();
        load(&mut list, ["a", "b", "c", "d"].map(|id| item(id, id)).into());
        list.toggle_pin(1);
        list.remove(1);
        list.remove(1);
        list.add(item("new", "new"), Files::new());
        assert_eq!(shown(&list), "new a d");
        assert_eq!(list.undoable().unwrap().0, 1);
        assert!(matches!(&list.undo()[..], [Change::Lasting(Lasting::Restore { id })] if id == "c"));
        assert_eq!(shown(&list), "new a c d");
        list.undo();
        assert_eq!(shown(&list), "new a b c d");
        assert!(list.get(2).unwrap().pinned && list.undo().is_empty());
        list.clear();
        assert_eq!(shown(&list), "b");
        assert!(matches!(&list.undo()[..], [Change::Lasting(Lasting::Unclear { .. })]));
        assert_eq!(shown(&list), "new a b c d");
        load(&mut list, vec![item("e", "older")]);
        assert_eq!(shown(&list), "new a b c d e");
        list.remove(5);
        list.removals[0].time -= UNDO * 2;
        assert!(list.undoable().is_none() && list.undo().is_empty(), "too late");
    }

    #[test]
    fn older_items_follow_in_order() {
        let pinned = |id: &str| Item { pinned: true, ..item(id, id) };
        let light = |ids: &str| {
            ids.split(' ')
                .map(|id| Item { formats: vec![("t".into(), vec![])], ..item(id, id) })
                .collect::<Vec<_>>()
        };
        let mut list = List::default();
        list.load(vec![item("a", "a"), item("b", "b"), pinned("p"), pinned("q")], 2);
        assert_eq!((list.oldest(), shown(&list).as_str()), (Some("b"), "a b p q"));
        list.remove(1);
        assert_eq!(list.oldest(), Some("a"));
        list.load_older(light("c p d"));
        assert_eq!((list.oldest(), shown(&list).as_str()), (Some("d"), "a c p d q"));
        assert!(list.get(1).unwrap().formats.is_empty() && !list.get(2).unwrap().formats.is_empty());
        list.undo();
        assert_eq!(shown(&list), "a b c p d q", "back in its place, before what came since");
        list.load_older(light("e q"));
        assert!(!list.is_complete());
        list.load_older(light("d p"));
        assert!(list.is_complete(), "nothing new");
        assert_eq!((list.oldest(), shown(&list).as_str()), (Some("q"), "a b c p d e q"));
        assert_eq!(list.refill().len(), 4, "only what has contents");
    }

    #[test]
    fn older_items_are_forgotten_again() {
        let mut list = List::default();
        load(&mut list, (0..MAX_ITEMS).map(|n| item(&n.to_string(), &n.to_string())).collect());
        let mut older: Vec<Item> = (0..5).map(|n| item(&format!("o{n}"), &format!("o{n}"))).collect();
        older[3].pinned = true;
        list.load_older(older);
        list.add(item("new", "new"), Files::new());
        assert_eq!((list.len(), list.oldest()), (MAX_ITEMS + 5, Some("o3")), "only the oldest had to go");
        assert!(!list.is_complete());
        list.trim();
        assert_eq!((list.len(), list.oldest()), (MAX_ITEMS + 1, Some("198")));
        assert_eq!(list.get(MAX_ITEMS).unwrap().id, "o3");
        // The one that was dropped can be loaded again.
        list.load_older(vec![item("199", "199"), item("o0", "o0")]);
        assert_eq!(list.position("o3"), Some(MAX_ITEMS + 2));
    }

    #[test]
    fn an_undone_removal_becomes_one_with_a_later_copy_of_the_same() {
        let mut list = List::default();
        ["a", "b"].iter().for_each(|text| drop(list.add(item(text, text), Files::new())));
        list.toggle_pin(1);
        list.remove(1);
        list.add(item("again", "a"), Files::new());
        list.add(item("c", "c"), Files::new());
        list.undo();
        let ids: Vec<_> = (0..list.len()).map(|index| list.get(index).unwrap().id.clone()).collect();
        assert_eq!(ids, ["c", "a", "b"]);
        assert!(list.get(1).unwrap().pinned);
    }

    #[test]
    fn somebody_else_can_look_for_the_query() {
        let mut list = List::default();
        for (id, text) in [("a", "one apple"), ("b", "two"), ("c", &format!("{} apple", "é".repeat(20_000)))]
        {
            list.add(item(id, text), Files::new());
        }
        let ids = |list: &List| -> Vec<String> {
            (0..list.len()).map(|index| list.get(index).unwrap().id.clone()).collect()
        };
        let texts = list.start_search("APPLE".into());
        assert_eq!(ids(&list), ["c", "b", "a"], "nothing changes before that");
        list.finish_search(texts.look());
        assert_eq!(ids(&list), ["a"], "too far down in a long text");
        // Something new comes meanwhile: then nobody has to wait.
        let texts = list.start_search("two".into());
        list.add(item("d", "two of them"), Files::new());
        assert_eq!(ids(&list), ["d", "b"]);
        list.finish_search(texts.look());
        assert_eq!(ids(&list), ["d", "b"]);
        assert!(list.start_search(" ".into()).is_empty());
        list.finish_search(HashMap::new());
        // What the history found stays until then, too.
        list.search("old".into());
        list.found(vec![match_of("old", "an old one")], "");
        list.start_search("older".into());
        assert_eq!(ids(&list), ["old"]);
        list.finish_search(HashMap::new());
        assert!(list.is_empty());
    }

    #[test]
    fn a_tab_goes_by_what_the_history_says() {
        let mut list = List::default();
        list.show_tab(Tab::Code);
        list.search("total".into());
        // The part with the match doesn't look like code.
        list.found(vec![Found { kind: "code".into(), ..match_of("old", "the total") }], "");
        assert_eq!(list.len(), 1);
        list.show_tab(Tab::Text);
        assert!(list.is_empty());
    }

    #[test]
    fn a_paste_moves_an_item_to_the_top_and_tells_when() {
        let mut list = List::default();
        list.add(item("a", "one"), Files::new());
        list.add(item("b", "two"), Files::new());
        let old = list.recent("a").unwrap().clone();
        let change = list.pasted(old);
        assert!(matches!(change, Change::Paste { id, at } if id == "a" && at > 0));
        assert_eq!(list.latest().unwrap().id, "a");
    }
    #[test]
    fn matches_from_the_history_keep_the_order_right() {
        let mut list = List::default();
        load(&mut list, vec![item("1", "push the git"), item("2", "git push"), item("3", "got pusj")]);
        list.search("git push".into());
        assert_eq!(shown(&list), "2 1", "the whole query first");
        list.found(
            vec![
                ranked("old whole", Rank::Whole),
                ranked("old words", Rank::Words),
                ranked("app", Rank::Origin),
                ranked("3", Rank::Typos),
                ranked("typo", Rank::Typos),
                ranked("letters", Rank::Initials),
            ],
            "",
        );
        assert_eq!(shown(&list), "2 old whole 1 old words app 3 typo letters");
    }

    #[test]
    fn the_selected_match_stays_where_it_is() {
        let mut list = List::default();
        load(&mut list, vec![item("1", "push the git"), item("2", "git push"), item("3", "a git push")]);
        list.search("git push".into());
        assert_eq!(shown(&list), "2 3 1");
        let found =
            || vec![ranked("3", Rank::Whole), ranked("old", Rank::Whole), ranked("typo", Rank::Typos)];
        list.found(found(), "1");
        assert_eq!(shown(&list), "2 3 1 old typo", "nothing comes before the selected one");
        list.found(found(), "3");
        assert_eq!(shown(&list), "2 3 old 1 typo");
        // The next search starts at the top again.
        list.search("git".into());
        list.found(found(), "1");
        assert_eq!(shown(&list), "1 2 3 old typo");
        list.show_tab(Tab::Code);
        list.show_tab(Tab::All);
        assert_eq!(shown(&list), "1 2 3 old typo");
    }

    #[test]
    fn finds_spelling_variants_like_the_history() {
        let mut list = List::default();
        load(&mut list, vec![item("1", "سنة ٢٠٢٦"), item("2", "ÉCOLE"), item("3", "أحمد")]);
        for (query, expected) in [("2026", "1"), ("سنه", "1"), ("école", "2"), ("احمد", "3"), ("\u{64e}", "")]
        {
            list.search(query.into());
            assert_eq!(shown(&list), expected, "{query}");
        }
    }

    #[test]
    fn a_match_without_its_text_does_not_hide_a_recent_one() {
        let mut list = List::default();
        load(&mut list, vec![item("1", "secret")]);
        list.search("secret".into());
        list.found(vec![Found { rank: Some(Rank::Whole), ..match_of("1", "") }], "");
        assert!(list.excerpt("1").is_none(), "so it can be shown once it is no password");
    }
}
