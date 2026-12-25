//! The search index: the texts, their words, for typos and first letters, and where and when they were copied. It
//! is only in memory, and made from the history when that is opened.
//!
//! The texts lie in chunks, in the order of the items, and are simply looked through from the newest on. Of a long
//! text only the start is there. What else it contains is known roughly, and then checked in the file.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, BuildHasherDefault, Hasher, RandomState};
use std::hint::black_box;
use std::mem::take;
use std::ops::Range;
use std::sync::{Arc, Mutex, PoisonError};

use memchr::memmem::Finder;
use rusqlite::{Connection, OptionalExtension, Row};
use vstack_kind::fold;

use crate::accents::plain;
use crate::search::{MIN_INDEXED_CHARS, Typed, letters, pairs};
use crate::words::{INITIALS, follow, searchable, steps, words};
use crate::{Result, Tab};

/// Of each item, and the same again if it has accents.
const TEXT_BYTES: usize = 4096;
/// Of each item, in their order. After that come as many others that are not among those. Only typos are looked
/// for in them, and in what comes after that, they are looked for in the file.
const MAX_WORDS: usize = 4096;
/// Set in the number of a word that doesn't follow the one before it in the text.
const APART: u32 = 1 << 31;
const CHUNK_BYTES: usize = 1 << 16;
/// More would make it slow to take one out.
const CHUNK_ENTRIES: usize = 1024;
/// Between texts. It is never a part of one.
const END: u8 = 0xff;
/// Of what is remembered about a long text.
const MAX_GRAM_WORDS: usize = 1024;

/// So that nothing of a deleted copy stays in memory that is free again.
fn overwrite(bytes: &mut [u8]) {
    bytes.fill(END);
    black_box(bytes);
}

/// What can change about an item.
#[derive(Clone, Copy)]
struct State {
    seq: i64,
    used_at: i64,
    /// Its place in `Index::apps`.
    app: u32,
    /// One bit for each of `Tab::ALL`.
    tabs: u8,
    is_removed: bool,
    is_secret: bool,
}

/// Which items a search is about.
#[derive(Clone, Default)]
pub(crate) struct Only {
    pub tab: Tab,
    /// Without what is hidden as a password.
    pub no_secrets: bool,
    /// It has to be from one of each.
    pub origins: Vec<Origins>,
}

/// The apps or days that a word of the query stands for.
#[derive(Clone, Default)]
pub(crate) struct Origins {
    apps: Vec<u32>,
    /// In seconds since 1970.
    pub time: Range<i64>,
}

impl Origins {
    pub(crate) fn is_empty(&self) -> bool {
        self.apps.is_empty() && self.time.is_empty()
    }
}

struct Entry {
    n: i64,
    state: State,
    /// Where its text is in the chunk. After it comes the same without accents, if it has some, up to `plain`.
    start: u32,
    end: u32,
    plain: u32,
    /// The end of its words in the chunk. They start where those of the entry before end.
    words: u32,
    rest: Option<Box<Rest>>,
}

/// What is known about a text that is too long.
struct Rest {
    /// A bit for each one, two and three letters that follow each other anywhere in it, though several share
    /// one. If one of a term is missing, the text doesn't contain the term.
    grams: Vec<u64>,
    /// Whether it has more than `MAX_WORDS`.
    more_words: bool,
}

/// An entry on its way into a chunk.
struct Loose {
    n: i64,
    state: State,
    text: Vec<u8>,
    /// The length of the text without the one without accents.
    folded: usize,
    words: Vec<u32>,
    rest: Option<Box<Rest>>,
}

impl Drop for Loose {
    fn drop(&mut self) {
        overwrite(&mut self.text);
    }
}

/// Never grows over the space that it asked for first, because that would leave a copy behind.
struct Chunk {
    text: Vec<u8>,
    words: Vec<u32>,
    entries: Vec<Entry>,
    /// Bytes of items that are gone.
    unused: usize,
    /// How many entries have a `rest`.
    long: usize,
}

impl Drop for Chunk {
    fn drop(&mut self) {
        overwrite(&mut self.text);
    }
}

impl Chunk {
    fn new(bytes: usize) -> Self {
        Self { text: Vec::with_capacity(bytes), words: Vec::new(), entries: Vec::new(), unused: 0, long: 0 }
    }

    fn has_space(&self, bytes: usize) -> bool {
        self.text.capacity() - self.text.len() >= bytes && self.entries.len() < CHUNK_ENTRIES
    }

    fn push(&mut self, mut item: Loose) {
        let start = self.text.len();
        self.text.extend_from_slice(&item.text);
        self.words.extend_from_slice(&item.words);
        self.long += usize::from(item.rest.is_some());
        self.entries.push(Entry {
            n: item.n,
            state: item.state,
            start: start as u32,
            end: (start + item.folded) as u32,
            plain: self.text.len() as u32,
            words: self.words.len() as u32,
            rest: item.rest.take(),
        });
    }

    fn words(&self, index: usize) -> &[u32] {
        let start = if index == 0 { 0 } else { self.entries[index - 1].words };
        &self.words[start as usize..self.entries[index].words as usize]
    }

    fn take(&mut self, index: usize) -> Loose {
        let words = self.words(index).to_vec();
        let entry = self.entries.remove(index);
        let (start, end) = (entry.start as usize, entry.plain as usize);
        let text = self.text[start..end].to_vec();
        overwrite(&mut self.text[start..end]);
        self.unused += end - start;
        self.long -= usize::from(entry.rest.is_some());
        self.words.drain(entry.words as usize - words.len()..entry.words as usize);
        for later in &mut self.entries[index..] {
            later.words -= words.len() as u32;
        }
        let folded = (entry.end - entry.start) as usize;
        Loose { n: entry.n, state: entry.state, text, folded, words, rest: entry.rest }
    }
}

/// The keys are hashes already.
#[derive(Default)]
struct Hashed(u64);

impl Hasher for Hashed {
    fn write(&mut self, _: &[u8]) {
        unreachable!("only numbers are looked up");
    }
    fn write_u64(&mut self, hash: u64) {
        self.0 = hash;
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

/// Every distinct word, for typos.
#[derive(Default)]
struct Words {
    hasher: RandomState,
    /// By their hash, or the next number that is free.
    ids: HashMap<u64, u32, BuildHasherDefault<Hashed>>,
    all: Vec<Box<str>>,
    letters: Vec<u64>,
    pairs: Vec<u64>,
    /// How often it is in the items.
    uses: Vec<u32>,
    free: Vec<u32>,
}

impl Words {
    fn find(&self, word: &str) -> Option<u32> {
        let mut hash = self.hasher.hash_one(word);
        loop {
            let id = *self.ids.get(&hash)?;
            if *self.all[id as usize] == *word {
                return Some(id);
            }
            hash = hash.wrapping_add(1);
        }
    }

    fn add(&mut self, word: &str) -> u32 {
        let mut hash = self.hasher.hash_one(word);
        while let Some(&id) = self.ids.get(&hash) {
            if *self.all[id as usize] == *word {
                self.uses[id as usize] += 1;
                return id;
            }
            hash = hash.wrapping_add(1);
        }
        let id = self.free.pop().unwrap_or(self.all.len() as u32);
        if id as usize == self.all.len() {
            self.all.push(word.into());
            self.letters.push(letters(word.chars()));
            self.pairs.push(pairs(word));
            self.uses.push(1);
        } else {
            self.all[id as usize] = word.into();
            self.letters[id as usize] = letters(word.chars());
            self.pairs[id as usize] = pairs(word);
            self.uses[id as usize] = 1;
        }
        self.ids.insert(hash, id);
        id
    }

    fn remove(&mut self, id: u32) {
        let index = id as usize;
        self.uses[index] -= 1;
        if self.uses[index] > 0 {
            return;
        }
        let word = take(&mut self.all[index]);
        let mut hash = self.hasher.hash_one(&*word);
        while self.ids.get(&hash).is_some_and(|&other| other != id) {
            hash = hash.wrapping_add(1);
        }
        self.ids.remove(&hash);
        // Those that had to go further must still be found.
        let mut next = hash.wrapping_add(1);
        while let Some(other) = self.ids.remove(&next) {
            let mut place = self.hasher.hash_one(&*self.all[other as usize]);
            while self.ids.contains_key(&place) {
                place = place.wrapping_add(1);
            }
            self.ids.insert(place, other);
            next = next.wrapping_add(1);
        }
        overwrite(&mut word.into_string().into_bytes());
        self.letters[index] = 0;
        self.free.push(id);
    }
}

/// Which items changed since the index last looked, and whether their contents are others now.
type Changed = Arc<Mutex<HashMap<i64, bool>>>;

pub(crate) struct Index {
    changed: Changed,
    /// Oldest first, like the entries in each.
    chunks: Vec<Chunk>,
    /// The `seq` of each item.
    places: HashMap<i64, i64>,
    words: Words,
    /// Folded names.
    apps: Vec<String>,
}

/// A term of the query. Short ones are looked for with their accents.
struct Term {
    finder: Finder<'static>,
    is_short: bool,
    grams: Vec<u64>,
}

impl Index {
    pub(crate) fn load(db: &mut Connection) -> Result<Self> {
        let mut index = Self {
            changed: Changed::default(),
            chunks: Vec::new(),
            places: HashMap::new(),
            words: Words::default(),
            apps: Vec::new(),
        };
        index.listen(db)?;
        let mut items = db.prepare(&format!("SELECT {STATE}, n, text, folded FROM items ORDER BY seq"))?;
        let mut rows = items.query([])?;
        while let Some(row) = rows.next()? {
            let state = index.state(row)?;
            index.add(row.get("n")?, state, row.get_ref("text")?.as_str()?, row.get_ref("folded")?.as_str()?);
        }
        Ok(index)
    }

    /// Hear about every change from now on, instead of another index.
    fn listen(&self, db: &mut Connection) -> Result<()> {
        let told = self.changed.clone();
        db.update_hook(Some(move |action, _: &str, table: &str, n: i64| {
            // A removed item only changes its state, a deleted one may leave its number to another.
            let other = table == "items" && action != rusqlite::hooks::Action::SQLITE_UPDATE;
            if other || table == "items" || table == "removed" {
                *told.lock().unwrap_or_else(PoisonError::into_inner).entry(n).or_default() |= other;
            }
        }))
    }

    /// Learn what changed. Until then, what was deleted is still here.
    pub(crate) fn refresh(&mut self, db: &Connection) -> Result<()> {
        let changed = take(&mut *self.changed.lock().unwrap_or_else(PoisonError::into_inner));
        let mut query = db.prepare_cached(&format!("SELECT {STATE} FROM items WHERE n = ?"))?;
        let mut found = Vec::new();
        for (n, other) in changed {
            let state = query.query_row([n], |row| self.state(row)).optional()?;
            if other || state.is_none() {
                self.remove(n);
            }
            found.extend(state.map(|state| (n, state)));
        }
        // Most are the newest now, so that they are added at the end.
        found.sort_unstable_by_key(|(_, state)| state.seq);
        let mut texts = db.prepare_cached("SELECT text, folded FROM items WHERE n = ?")?;
        for (n, state) in found {
            match self.places.get(&n) {
                None => texts.query_row([n], |row| {
                    self.add(n, state, row.get_ref(0)?.as_str()?, row.get_ref(1)?.as_str()?);
                    Ok(())
                })?,
                Some(&seq) if seq == state.seq => {
                    let (chunk, index) = self.place(seq);
                    self.chunks[chunk].entries[index].state = state;
                }
                Some(&seq) => {
                    let mut item = self.take(seq);
                    item.state = state;
                    self.insert(item);
                }
            }
        }
        Ok(())
    }

    /// Of a row with the columns `STATE`.
    fn state(&mut self, row: &Row) -> Result<State> {
        let kind = row.get_ref("kind")?.as_str()?;
        let pinned = row.get("pinned")?;
        let shows = |tab: &Tab| match tab {
            Tab::All => true,
            Tab::Pinned => pinned,
            tab => tab.kinds().contains(&kind),
        };
        let app = fold(row.get_ref("app")?.as_str()?.chars());
        // There are only a few.
        let place = self.apps.iter().position(|known| *known == app).unwrap_or_else(|| {
            self.apps.push(app);
            self.apps.len() - 1
        });
        Ok(State {
            seq: row.get("seq")?,
            used_at: row.get("used_at")?,
            app: place as u32,
            tabs: Tab::ALL.iter().rev().fold(0, |bits, tab| bits << 1 | u8::from(shows(tab))),
            is_removed: row.get("is_removed")?,
            is_secret: row.get("is_secret")?,
        })
    }

    fn add(&mut self, n: i64, state: State, text: &str, folded: &str) {
        let (words, more_words) = self.add_words(text);
        let mut item = Loose { n, state, text: Vec::new(), folded: 0, words, rest: None };
        let mut grams = None;
        let plain = plain(folded);
        let plain = plain.as_deref();
        let start = |text: &str| {
            let end = text.len().min(TEXT_BYTES);
            (0..=end).rev().find(|&end| text.is_char_boundary(end)).unwrap_or(0)
        };
        let starts = [
            &folded.as_bytes()[..start(folded)],
            plain.map_or(&[], |plain| &plain.as_bytes()[..start(plain)]),
        ];
        // All at once, because growing would leave a copy behind.
        item.text.reserve_exact(starts[0].len() + starts[1].len() + 2);
        item.text.extend_from_slice(starts[0]);
        item.text.push(END);
        item.folded = item.text.len();
        if plain.is_some() {
            item.text.extend_from_slice(starts[1]);
            item.text.push(END);
        }
        if folded.len() > TEXT_BYTES || plain.is_some_and(|plain| plain.len() > TEXT_BYTES) {
            grams = Some(all_grams(folded, plain.unwrap_or(folded)));
        }
        if grams.is_some() || more_words {
            item.rest = Some(Box::new(Rest { grams: grams.unwrap_or_default(), more_words }));
        }
        self.insert(item);
    }

    /// The numbers of the words of a text, and whether it has more.
    fn add_words(&mut self, text: &str) -> (Vec<u32>, bool) {
        let mut ids = Vec::new();
        let mut known = HashSet::new();
        let mut has_more = false;
        words(searchable(text), |word, place| {
            if ids.len() < MAX_WORDS {
                let apart = if place.is_part { 0 } else { APART };
                ids.push(self.words.add(word) | apart);
                return;
            }
            if known.is_empty() {
                known.extend(ids.iter().map(|id| id & !APART));
            }
            if has_more || self.words.find(word).is_some_and(|id| known.contains(&id)) {
                return;
            }
            if ids.len() == 2 * MAX_WORDS {
                has_more = true;
                return;
            }
            let id = self.words.add(word);
            known.insert(id);
            ids.push(id | APART);
        });
        ids.shrink_to_fit();
        (ids, has_more)
    }

    fn insert(&mut self, item: Loose) {
        let bytes = item.text.len();
        self.places.insert(item.n, item.state.seq);
        let newest = self.chunks.last().and_then(|chunk| chunk.entries.last()).map(|last| last.state.seq);
        if newest.is_none_or(|newest| newest < item.state.seq) {
            if !self.chunks.last().is_some_and(|chunk| chunk.has_space(bytes)) {
                self.chunks.push(Chunk::new(CHUNK_BYTES.max(bytes)));
            }
            self.chunks.last_mut().unwrap().push(item);
            return;
        }
        // Only if something comes back to an old place.
        let (chunk, index) = self.place(item.state.seq);
        self.pack(chunk, Some((index, item)));
    }

    /// Write a chunk again without what is unused, and maybe with another item.
    fn pack(&mut self, chunk: usize, more: Option<(usize, Loose)>) {
        let old = &mut self.chunks[chunk];
        let mut items: Vec<Loose> = (0..old.entries.len()).rev().map(|index| old.take(index)).collect();
        items.reverse();
        if let Some((index, item)) = more {
            items.insert(index, item);
        }
        let mut new = Chunk::new(items.iter().map(|item| item.text.len()).sum());
        items.into_iter().for_each(|item| new.push(item));
        self.chunks[chunk] = new;
    }

    /// The chunk and the entry with this `seq`, or where it would be.
    fn place(&self, seq: i64) -> (usize, usize) {
        let ends_before = |chunk: &Chunk| chunk.entries.last().is_none_or(|last| last.state.seq < seq);
        let chunk = self.chunks.partition_point(ends_before);
        (chunk, self.chunks[chunk].entries.partition_point(|entry| entry.state.seq < seq))
    }

    fn take(&mut self, seq: i64) -> Loose {
        let (chunk, index) = self.place(seq);
        let place = &mut self.chunks[chunk];
        let item = place.take(index);
        self.places.remove(&item.n);
        if place.entries.is_empty() {
            self.chunks.remove(chunk);
        } else if place.unused > place.text.len() / 2 {
            self.pack(chunk, None);
        }
        item
    }

    fn remove(&mut self, n: i64) {
        if let Some(&seq) = self.places.get(&n) {
            let item = self.take(seq);
            item.words.iter().for_each(|&word| self.words.remove(word & !APART));
        }
    }

    /// Its place in the order of the items.
    pub(crate) fn seq(&self, n: i64) -> i64 {
        self.places.get(&n).copied().unwrap_or(0)
    }

    /// The apps with a name that has this folded word, or that begins like it.
    pub(crate) fn origins(&self, term: &str) -> Origins {
        // Two letters are the start of too many words.
        let is_long = term.chars().count() >= MIN_INDEXED_CHARS;
        let is_app = |app: &str| {
            let mut words = app.split(|c: char| !c.is_alphanumeric()).chain([app]);
            words.any(|word| if is_long { word.starts_with(term) } else { word == term })
        };
        let apps = (0..).zip(&self.apps).filter(|(_, app)| is_app(app)).map(|(place, _)| place);
        Origins { apps: apps.collect(), time: 0..0 }
    }

    /// The newest first.
    pub(crate) fn items(&self, only: &Only) -> impl Iterator<Item = i64> {
        let entries = self.chunks.iter().rev().flat_map(|chunk| chunk.entries.iter().rev());
        entries.filter(|entry| entry.state.is_in(only)).map(|entry| entry.n)
    }

    /// The items with every term of a folded query, in the order to show them, and whether each contains the
    /// whole query. `read` gets the whole folded text of one.
    pub(crate) fn exact(
        &self,
        query: &str,
        only: &Only,
        limit: usize,
        read: impl Fn(i64) -> Result<String>,
    ) -> Result<Vec<(i64, bool)>> {
        let mut terms: Vec<Term> = query.split_whitespace().map(|term| self.term(term)).collect();
        let phrase = (terms.len() > 1).then(|| self.phrase(query));
        // The longest is the rarest, more or less.
        terms.sort_by_key(|term| std::cmp::Reverse(term.finder.needle().len()));
        let Some(rarest) = terms.first() else { return Ok(Vec::new()) };
        let (mut whole, mut apart) = (Vec::new(), Vec::new());
        for chunk in self.chunks.iter().rev() {
            // Within a chunk from the oldest on, because that is the fast direction.
            let mut found = Vec::new();
            let next =
                |from: usize| rarest.finder.find(&chunk.text[from..]).map_or(usize::MAX, |at| from + at);
            let mut place = next(0);
            for entry in &chunk.entries {
                if place == usize::MAX && chunk.long == 0 {
                    break;
                }
                if place < entry.start as usize {
                    place = next(entry.start as usize);
                }
                let is_here = place < entry.plain as usize;
                if (!is_here && entry.rest.is_none()) || !entry.state.is_in(only) {
                    continue;
                }
                let is_whole = contains(chunk, entry, &terms, phrase.as_ref(), &read)?;
                found.extend(is_whole.map(|is_whole| (entry.n, is_whole)));
            }
            for (n, is_whole) in found.into_iter().rev() {
                if is_whole { &mut whole } else { &mut apart }.push((n, is_whole));
            }
            if whole.len() >= limit || (phrase.is_none() && apart.len() >= limit) {
                break;
            }
        }
        whole.append(&mut apart);
        whole.truncate(limit);
        Ok(whole)
    }

    fn term(&self, folded: &str) -> Term {
        let is_short = folded.chars().count() < MIN_INDEXED_CHARS;
        let plain = if is_short { None } else { plain(folded) };
        let text = plain.as_deref().unwrap_or(folded);
        Term { finder: Finder::new(text).into_owned(), is_short, grams: grams(text, is_short).collect() }
    }

    /// The whole query, with its accents and spaces.
    fn phrase(&self, folded: &str) -> Term {
        let plain = plain(folded);
        let grams = grams(plain.as_deref().unwrap_or(folded), false).collect();
        Term { finder: Finder::new(folded).into_owned(), is_short: true, grams }
    }

    /// The words that are like this one, with the number of typos.
    pub(crate) fn find_similar(&self, word: &Typed) -> Vec<(usize, u32)> {
        const BLOCK: usize = 64;
        let mut found = Vec::new();
        let Words { all, letters, pairs, .. } = &self.words;
        for (block, (letters, pairs)) in letters.chunks(BLOCK).zip(pairs.chunks(BLOCK)).enumerate() {
            // Most are ruled out here. In a loop of its own, that is several times faster.
            let mut unlike = [true; BLOCK];
            for ((unlike, letters), pairs) in unlike.iter_mut().zip(letters).zip(pairs) {
                *unlike = word.is_unlike(*letters, *pairs);
            }
            for index in (0..letters.len()).filter(|&index| !unlike[index]) {
                // A number that is free has no letters, so it is never like anything.
                if !word.lacks_too_many(letters[index]) {
                    let id = block * BLOCK + index;
                    found.extend(word.typos(&all[id]).map(|typos| (typos, id as u32)));
                }
            }
        }
        found
    }

    pub(crate) fn word(&self, id: u32) -> &str {
        &self.words.all[id as usize]
    }

    /// The items with words that `find_similar` doesn't know. Their text has to be read.
    pub(crate) fn with_more_words(&self, only: &Only) -> impl Iterator<Item = i64> {
        let entries = self.chunks.iter().filter(|chunk| chunk.long > 0).flat_map(|chunk| &chunk.entries);
        let has_more = |entry: &&Entry| entry.rest.as_ref().is_some_and(|rest| rest.more_words);
        entries.filter(has_more).filter(|entry| entry.state.is_in(only)).map(|entry| entry.n)
    }

    /// The items with one word of each group, which have the typos that `find_similar` returned. The fewest
    /// typos first, and the newest first within that.
    pub(crate) fn with_words(
        &self,
        groups: &[Vec<(usize, u32)>],
        only: &Only,
        limit: usize,
    ) -> Vec<(usize, i64)> {
        // A bit for each word that is wanted, so that all others are skipped at once.
        let mut wanted = vec![0u64; self.words.all.len().div_ceil(64)];
        let ids = || groups.iter().flatten().map(|(_, id)| *id);
        ids().for_each(|id| wanted[id as usize / 64] |= 1 << (id % 64));
        // Rare words often came together, so whole chunks can be skipped by their numbers.
        let first = ids().min().unwrap_or(0);
        let count = ids().max().unwrap_or(0) - first;
        let least: usize =
            groups.iter().map(|group| group.iter().map(|(typos, _)| *typos).min().unwrap_or(0)).sum();
        let (mut found, mut best) = (Vec::new(), 0);
        for chunk in self.chunks.iter().rev() {
            let near = |sum: u32, id: &u32| sum + u32::from((id & !APART).wrapping_sub(first) <= count);
            if chunk.words.iter().fold(0, near) == 0 {
                continue;
            }
            for (index, entry) in chunk.entries.iter().enumerate().rev() {
                let words = chunk.words(index).iter().map(|id| id & !APART);
                let has: Vec<u32> =
                    words.filter(|id| wanted[*id as usize / 64] >> (id % 64) & 1 == 1).collect();
                if has.is_empty() || !entry.state.is_in(only) {
                    continue;
                }
                let fewest = |group: &Vec<(usize, u32)>| {
                    group.iter().filter(|(_, id)| has.contains(id)).map(|(typos, _)| *typos).min()
                };
                if let Some(typos) = groups.iter().map(fewest).sum() {
                    found.push((typos, entry.n));
                    best += usize::from(typos == least);
                    if best == limit {
                        return found.into_iter().filter(|(typos, _)| *typos == least).collect();
                    }
                }
            }
        }
        found.sort_by_key(|(typos, _)| *typos);
        found.truncate(limit);
        found
    }

    /// The newest items with words that follow each other and begin with these letters.
    // shortcut: only among the first `MAX_WORDS` of an item, look in the file if someone misses one
    pub(crate) fn with_initials(&self, query: &str, only: &Only, limit: usize) -> Vec<i64> {
        const NONE: [u8; *INITIALS.end()] = [0; *INITIALS.end()];
        let letters: Vec<char> = query.chars().collect();
        let steps: Vec<_> = self.words.all.iter().map(|word| steps(&letters, word)).collect();
        let mut found = Vec::new();
        for chunk in self.chunks.iter().rev() {
            for (index, entry) in chunk.entries.iter().enumerate().rev() {
                let mut reached = 0;
                let is_found = chunk.words(index).iter().filter(|id| *id & APART == 0).any(|id| {
                    let steps = steps[*id as usize];
                    if steps == NONE {
                        reached = 0;
                        return false;
                    }
                    follow(&mut reached, steps, letters.len())
                });
                if is_found && entry.state.is_in(only) {
                    found.push(entry.n);
                    if found.len() == limit {
                        return found;
                    }
                }
            }
        }
        found
    }

    /// For the test that nothing stays behind.
    #[cfg(test)]
    pub(crate) fn holds(&self, text: &str) -> bool {
        let chunks = &mut self.chunks.iter();
        chunks.any(|chunk| memchr::memmem::find(&chunk.text, text.as_bytes()).is_some())
            || self.words.all.iter().any(|word| word.contains(text))
    }
}

/// None if a term is missing, otherwise whether the whole phrase is there, or true without one.
fn contains(
    chunk: &Chunk,
    entry: &Entry,
    terms: &[Term],
    phrase: Option<&Term>,
    read: impl Fn(i64) -> Result<String>,
) -> Result<Option<bool>> {
    let folded = &chunk.text[entry.start as usize..entry.end as usize];
    let plain =
        if entry.plain > entry.end { &chunk.text[entry.end as usize..entry.plain as usize] } else { folded };
    let is_in = |term: &Term, folded: &[u8], plain: &[u8]| {
        term.finder.find(if term.is_short { folded } else { plain }).is_some()
    };
    let is_here = |term: &Term| is_in(term, folded, plain);
    let is_all_here = terms.iter().all(is_here);
    let has_phrase = |here: bool| here && phrase.is_none_or(is_here);
    let Some(rest) = &entry.rest else { return Ok(is_all_here.then(|| has_phrase(true))) };
    if has_phrase(is_all_here) {
        return Ok(Some(true));
    }
    let may_have = |term: &Term| is_here(term) || rest.may_have(&term.grams);
    let may_be_whole = phrase.is_some_and(may_have);
    if !terms.iter().all(may_have) || (is_all_here && !may_be_whole) {
        return Ok(is_all_here.then_some(false));
    }
    let folded = read(entry.n)?;
    let plain = self::plain(&folded);
    let (folded, plain) = (folded.as_bytes(), plain.as_deref().unwrap_or(&folded).as_bytes());
    let is_in = |term: &Term| is_in(term, folded, plain);
    Ok(terms.iter().all(is_in).then(|| phrase.is_none_or(is_in)))
}

/// The columns of `Index::state`.
const STATE: &str = "seq, used_at, pinned, kind, app, n IN (SELECT n FROM removed) AS is_removed,
    expires NOT IN (0, -2) AS is_secret";

impl State {
    fn is_in(&self, only: &Only) -> bool {
        !self.is_removed
            && self.tabs >> (only.tab as u8) & 1 == 1
            && !(only.no_secrets && self.is_secret)
            && only
                .origins
                .iter()
                .all(|origins| origins.time.contains(&self.used_at) || origins.apps.contains(&self.app))
    }
}

impl Rest {
    fn may_have(&self, grams: &[u64]) -> bool {
        let bits = self.grams.len() as u64 * 64;
        grams.iter().all(|gram| self.grams[(gram % bits / 64) as usize] >> (gram % 64) & 1 == 1)
    }
}

/// What has to be in a text that contains this one: each three letters that follow each other, or all of it if
/// it is shorter.
fn grams(text: &str, is_short: bool) -> impl Iterator<Item = u64> {
    let count = text.chars().count().min(MIN_INDEXED_CHARS);
    let mut last = [0; MIN_INDEXED_CHARS];
    text.chars().enumerate().filter_map(move |(index, c)| {
        last.rotate_left(1);
        last[MIN_INDEXED_CHARS - 1] = c as u32;
        (index + 1 >= count).then(|| gram(&last[MIN_INDEXED_CHARS - count..], is_short))
    })
}

/// Short ones are kept apart, because they are looked for in the text with accents.
fn gram(letters: &[u32], is_short: bool) -> u64 {
    let start = letters.len() as u64 + 8 * u64::from(is_short);
    let hash = letters
        .iter()
        .fold(start, |hash, &c| (hash ^ u64::from(c)).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29));
    hash ^ hash >> 32
}

fn all_grams(folded: &str, plain: &str) -> Vec<u64> {
    let mut all = vec![0; (plain.len() / 16).next_power_of_two().clamp(64, MAX_GRAM_WORDS)];
    let bits = all.len() as u64 * 64;
    let mut add = |gram: u64| all[(gram % bits / 64) as usize] |= 1 << (gram % 64);
    grams(plain, false).for_each(&mut add);
    // A long term can have one or two letters without its accents.
    let mut before = None;
    for (text, is_short) in [(folded, true), (plain, false)] {
        for c in text.chars() {
            add(gram(&[c as u32], is_short));
            if let Some(before) = before.replace(c as u32) {
                add(gram(&[before, c as u32], is_short));
            }
        }
        before = None;
    }
    all
}

#[cfg(test)]
mod tests {
    use super::{MIN_INDEXED_CHARS, Only, plain};
    use crate::{Item, Limits, Mark, Match, Rank, Store, Tab};

    /// SplitMix64
    struct Random(u64);

    impl Random {
        fn below(&mut self, end: usize) -> usize {
            self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            ((z ^ (z >> 31)) % end as u64) as usize
        }

        fn pick<'a>(&mut self, all: &[&'a str]) -> &'a str {
            all[self.below(all.len())]
        }
    }

    const WORDS: &str = "invoice report reports server getUserProfile user_profile École ecole naïve Straße \
        ΣΊΣΥΦΟΣ σίσυφος İstanbul e\u{301}cole a\u{308}b résumé RÉSUMÉ ǅ ﬁn 12.50 item42 a b qq ٢٠٢٦ 2026 \
        تقرير فاتورة فاتوره مُحَمَّد محمد أحمد احمد إلى الى مرحبا س\u{fefb}م سلام 😀 日本語 日本 ąčę Việt ấm https://example.com/a?b=c";

    fn text(random: &mut Random, words: &[&str], step: usize) -> String {
        let count = match random.below(40) {
            0 => 700 + random.below(1500),
            _ => 1 + random.below(12),
        };
        let mut text = String::new();
        for _ in 0..count {
            text += random.pick(words);
            text += random.pick(&[" ", " ", " ", "\n", "-", "", ", "]);
        }
        if random.below(150) == 0 {
            // More different words than the index keeps of one item.
            (0..5000).for_each(|n| text += &format!("word{:x}n ", n * 7919 + step));
        }
        text += &format!(" own{step}");
        text
    }

    /// A part of something that may be there, often with a mistake.
    fn query(random: &mut Random, words: &[&str]) -> String {
        let count = 1 + random.below(3);
        let mut query = Vec::new();
        if random.below(4) == 0 {
            query.push(random.pick(&["firefox", "chrome", "today", "yesterday", "friday", "الاحد"]).into());
        }
        for _ in 0..count {
            let mut letters: Vec<char> = random.pick(words).chars().collect();
            match random.below(6) {
                0 => letters.truncate(1 + random.below(4)),
                1 => drop(letters.remove(random.below(letters.len()))),
                2 => letters.insert(random.below(letters.len() + 1), 'e'),
                3 if letters.len() > 2 => {
                    let place = random.below(letters.len() - 1);
                    letters.swap(place, place + 1);
                }
                4 => drop(letters.drain(..random.below(letters.len()))),
                _ => {}
            }
            query.push(letters.into_iter().collect::<String>());
        }
        match random.below(30) {
            0 => format!("own{}", random.below(400)),
            1 => format!("word{:x}n", random.below(5000) * 7919 + random.below(400)),
            2 => "word3z8n".into(),
            _ => query.join(random.pick(&[" ", " ", "  "])),
        }
    }

    /// What a search has to find first, by looking at every text.
    fn exact_simply(store: &Store, query: &str, tab: Tab) -> Vec<(String, bool)> {
        let sql = "SELECT id, folded, kind, pinned FROM kept ORDER BY seq DESC";
        let mut items = store.db.prepare(sql).unwrap();
        let items = items.query_map([], |row| {
            Ok((row.get(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?, row.get::<_, bool>(3)?))
        });
        let query = vstack_kind::fold(query.trim().chars());
        let terms: Vec<&str> = query.split_whitespace().collect();
        let mut found = Vec::new();
        for (id, folded, kind, pinned) in items.unwrap().map(Result::unwrap) {
            let is_shown = match tab {
                Tab::All => true,
                Tab::Pinned => pinned,
                tab => tab.kinds().contains(&kind.as_str()),
            };
            let without = |text: &str| plain(text).unwrap_or_else(|| text.into());
            let plain = without(&folded);
            let has = |term: &&str| match term.chars().count() {
                0..MIN_INDEXED_CHARS => folded.contains(*term),
                _ => plain.contains(&without(term)),
            };
            if is_shown && !terms.is_empty() && terms.iter().all(has) {
                found.push((id, terms.len() == 1 || folded.contains(&query)));
            }
        }
        found.sort_by_key(|(_, is_whole)| !is_whole);
        found.truncate(50);
        found
    }

    /// Search with an index that saw every change, look for the same without one, and maybe with a new one.
    fn compare(store: &mut Store, query: &str, tab: Tab, also_new: bool) -> usize {
        let found = store.search_in(query, tab, 50).unwrap();
        let is_exact = |found: &&Match| matches!(found.rank, Rank::Whole | Rank::Words);
        let exact = found.iter().take_while(is_exact);
        let exact: Vec<_> = exact.map(|found| (found.id.clone(), found.rank == Rank::Whole)).collect();
        assert_eq!(exact, exact_simply(store, query, tab), "{query:?} in {tab:?}");
        let (hidden, guessed) = store.secrets().unwrap();
        for other in found.iter().skip(exact.len()) {
            assert!(
                !hidden.contains(&other.id) && !guessed.contains(&other.id) || other.rank == Rank::Origin
            );
        }
        if !also_new {
            return found.len();
        }
        let index = store.index.take();
        assert_eq!(store.search_in(query, tab, 50).unwrap(), found, "{query:?} in {tab:?}, with a new index");
        index.as_ref().unwrap().listen(&mut store.db).unwrap();
        store.index = index;
        found.len()
    }

    fn compare_many(seed: u64, words: &[&str]) -> usize {
        let mut found = 0;
        let random = &mut Random(seed);
        let mut store = Store::open_in_memory().unwrap();
        for step in 0..30 {
            add(&mut store, random, words, step);
        }
        let mut hidden = Vec::new();
        for step in 30..400 {
            let id = random.below(step).to_string();
            match random.below(20) {
                0..8 => add(&mut store, random, words, step),
                8 => store.touch(&id).unwrap(),
                9 => store.pasted(&id, step as i64).unwrap(),
                10 | 11 => store.set_pinned(&id, random.below(2) == 0).unwrap(),
                12 | 13 => {
                    hidden.extend(store.remove(&id).unwrap());
                }
                14 => store.restore(&id).unwrap(),
                15 => store.wipe(hidden.pop()).unwrap(),
                16 if random.below(8) == 0 => {
                    let cleared = store.clear().unwrap();
                    if let Some(cleared) = cleared.filter(|_| random.below(2) == 0) {
                        store.restore_batch(cleared).unwrap();
                    }
                }
                17 => {
                    // Hidden for a while, shown again, or deleted.
                    let marks = [Mark::Guess, Mark::Guess, Mark::Certain, Mark::Yes, Mark::No, Mark::Certain];
                    store.mark(&id, marks[random.below(6)]).unwrap();
                    if random.below(4) == 0 {
                        store.expire_secrets(i64::MAX / 2).unwrap();
                    }
                }
                18 if random.below(8) == 0 => {
                    let limits = Limits { items: 5, seconds: i64::MAX / 4, bytes: i64::MAX };
                    store.expire(&limits, 0).unwrap();
                }
                _ => {}
            }
            let tab = if random.below(3) == 0 { Tab::ALL[random.below(7)] } else { Tab::All };
            let query = query(random, words);
            found += compare(&mut store, &query, tab, step % 8 == 0);
        }
        found
    }

    #[test]
    fn finds_the_same_as_a_simple_search() {
        let words: Vec<&str> = WORDS.split(' ').filter(|word| !word.is_empty()).collect();
        let found: usize = std::thread::scope(|scope| {
            let first: u64 = std::env::var("SEED").map_or(0, |seed| seed.parse().unwrap());
            let seeds = [0, 1, 2].map(|seed| (first + seed, &words));
            let tests = seeds.map(|(seed, words)| scope.spawn(move || compare_many(seed, words)));
            tests.into_iter().map(|test| test.join().unwrap()).sum()
        });
        assert!(found > 3000, "only {found} were found, so this doesn't test much");
    }

    fn add(store: &mut Store, random: &mut Random, words: &[&str], step: usize) {
        // Sometimes the same as before, also if that is removed by now.
        let text = match random.below(8) {
            0 => format!("same {}", random.below(4)),
            _ => text(random, words, step),
        };
        let formats = vec![("text/plain".into(), text.clone().into_bytes())];
        let pinned = random.below(10) == 0;
        let id = step.to_string();
        store.add(&Item { id: id.clone(), text, pinned, formats, large: Vec::new() }).unwrap();
        store.set_app(&id, random.pick(&["", "Firefox", "Google Chrome", "Report"])).unwrap();
        let days_ago = random.below(9);
        store
            .db
            .execute("UPDATE items SET used_at = used_at - ? * 86400 WHERE id = ?", (days_ago as i64, id))
            .unwrap();
    }

    #[test]
    fn treats_the_same_letters_as_equal() {
        let mut store = Store::open_in_memory().unwrap();
        let mut texts = Vec::new();
        for c in ('\u{1}'..='\u{ffff}').filter(|c| !c.is_whitespace()) {
            if crate::accents::may_have_accent(c)
                || (c as u32).is_multiple_of(50)
                || c.to_lowercase().next() != Some(c)
            {
                texts.push(format!("ab{c}cd"));
            }
        }
        // All in a few items: only whether one is found matters.
        for (id, texts) in texts.chunks(500).enumerate() {
            let text = texts.join(" ");
            let formats = vec![("text/plain".into(), text.clone().into_bytes())];
            let item = Item { id: id.to_string(), text, pinned: false, formats, large: Vec::new() };
            store.add(&item).unwrap();
        }
        store.read_words().unwrap();
        // SQLite decides which letters are the same without their accents.
        store
            .db
            .execute_batch(
                "CREATE VIRTUAL TABLE expected USING fts5(folded, tokenize='trigram remove_diacritics 1');
                 INSERT INTO expected (rowid, folded) SELECT n, folded FROM items;",
            )
            .unwrap();
        let compare = |text: &str| {
            let query = vstack_kind::fold(text.chars());
            let found = store.exact(store.index.as_ref().unwrap(), &query, &Only::default(), 50).unwrap();
            let sql = "SELECT rowid, true FROM expected WHERE expected MATCH ? ORDER BY rowid DESC";
            let mut expected = store.db.prepare_cached(sql).unwrap();
            let quoted = format!("\"{}\"", query.replace('"', "\"\""));
            let expected = expected.query_map([quoted], |row| Ok((row.get(0)?, row.get(1)?))).unwrap();
            assert_eq!(found, expected.collect::<rusqlite::Result<Vec<_>>>().unwrap(), "{query:?}");
        };
        texts.iter().step_by(3).for_each(|text| compare(text));
        ('a'..='z').for_each(|c| compare(&format!("ab{c}cd")));
    }

    #[test]
    fn nothing_of_a_wiped_item_stays_in_memory() {
        let mut store = Store::open_in_memory().unwrap();
        store.read_words().unwrap();
        for text in ["keep this", "a confidential word", "and this"] {
            let formats = vec![("text/plain".into(), text.into())];
            let item = Item { id: text.into(), text: text.into(), pinned: false, formats, large: Vec::new() };
            store.add(&item).unwrap();
        }
        assert_eq!(store.search("confidential", 9).unwrap().len(), 1);
        assert!(store.index.as_ref().unwrap().holds("confidential"));
        let removed = store.remove("a confidential word").unwrap();
        store.wipe(removed).unwrap();
        // Without another search in between.
        assert!(!store.index.as_ref().unwrap().holds("confidential"));
        assert!(store.index.as_ref().unwrap().holds("keep this"));
        assert_eq!(store.search("this", 9).unwrap().len(), 2);
    }
}
