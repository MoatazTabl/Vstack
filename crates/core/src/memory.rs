//! A prototype: the search index in memory instead of in the file. It finds the same as the one in the file,
//! which a test compares. See `Store::search_in_memory`.
//!
//! The text of the items lies in chunks, in their order, and is simply looked through from the newest on. Of a
//! long text only the start is there. What else it contains is known roughly, and then checked in the file.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, RandomState};
use std::hint::black_box;
use std::mem::take;
use std::sync::{Arc, Mutex, PoisonError};

use memchr::memmem::Finder;
use rusqlite::{Connection, OptionalExtension};

use crate::excerpt::words;
use crate::search::{MAX_WORD_CHARS, MIN_INDEXED_CHARS, Typed, letters, pairs};
use crate::{Result, Tab};

/// Of each item, and the same again if it has accents.
const TEXT_BYTES: usize = 4096;
/// Different ones, of each item. In what comes after that, typos are looked for in the file.
const MAX_WORDS: usize = 4096;
const CHUNK_BYTES: usize = 1 << 16;
/// Between texts. It is never a part of one.
const END: u8 = 0xff;
/// Of what is remembered about a long text.
const MAX_GRAM_WORDS: usize = 1024;

/// What the index in the file treats as the same letter, after `fold`.
const PLAIN: [(char, &str); 36] = [
    ('a', "àáâãäåāăąǎǟǻȁȃȧḁạảấầẩẫậắằẳẵặ"),
    ('b', "ḃḅḇ"),
    ('c', "çćĉċčḉ"),
    ('d', "ďḋḍḏḑḓ"),
    ('e', "èéêëēĕėęěȅȇȩḕḗḙḛḝẹẻẽếềểễệ"),
    ('f', "ḟ"),
    ('g', "ĝğġģǧǵḡ"),
    ('h', "ĥȟḣḥḧḩḫẖ"),
    ('i', "ìíîïĩīĭįǐȉȋḭḯỉị"),
    ('j', "ĵǰ"),
    ('k', "ķǩḱḳḵ"),
    ('l', "ĺļľḷḹḻḽ"),
    ('m', "ḿṁṃ"),
    ('n', "ñńņňǹṅṇṉṋ"),
    ('o', "òóôõöōŏőơǒǫǭȍȏȫȭȯȱṍṏṑṓọỏốồổỗộớờởỡợ"),
    ('p', "ṕṗ"),
    ('r', "ŕŗřȑȓṙṛṝṟ"),
    ('s', "śŝşšſșṡṣṥṧṩẛ"),
    ('t', "ţťțṫṭṯṱẗ"),
    ('u', "ùúûüũūŭůűųưǔǖǘǚǜȕȗṳṵṷṹṻụủứừửữự"),
    ('v', "ṽṿ"),
    ('w', "ŵẁẃẅẇẉẘ"),
    ('x', "ẋẍ"),
    ('y', "ýÿŷȳẏẙỳỵỷỹ"),
    ('z', "źżžẑẓẕ"),
    ('β', "ϐ"),
    ('ε', "ϵ"),
    ('θ', "ϑ"),
    ('ι', "\u{345}\u{1fbe}"),
    ('κ', "ϰ"),
    ('μ', "µ"),
    ('π', "ϖ"),
    ('ρ', "ϱ"),
    ('σ', "ς"),
    ('φ', "ϕ"),
    // Accents that are characters of their own are left out.
    (
        '\0',
        "\0\u{300}\u{301}\u{302}\u{303}\u{304}\u{306}\u{307}\u{308}\u{309}\u{30a}\u{30b}\u{30c}\u{30f}\u{311}\u{31b}\u{323}\u{324}\u{325}\u{326}\u{327}\u{328}\u{32d}\u{32e}\u{330}\u{331}",
    ),
];

/// Those of them that it doesn't treat as the same in whole words: they have two accents.
const DOUBLE: &str = "ǖǘǚǜǟǭǻȫȭȱḉḕḗḝḯḹṍṏṑṓṝṥṧṩṹṻấầẩẫậắằẳẵặếềểễệốồổỗộớờởỡợứừửữự";

/// Everything in the table is below this, and most text has nothing of it but ASCII and Arabic.
fn may_have_accent(c: char) -> bool {
    matches!(c, '\0' | '\u{b5}'..='\u{3ff}' | '\u{1e00}'..='\u{1fff}')
}

/// A folded text without accents. None if it has none.
fn plain(accents: &HashMap<char, char>, folded: &str) -> Option<String> {
    let has_accent = |c: char| may_have_accent(c) && accents.contains_key(&c);
    folded.chars().any(has_accent).then(|| {
        let plain = |c: char| if may_have_accent(c) { *accents.get(&c).unwrap_or(&c) } else { c };
        folded.chars().map(plain).filter(|&c| c != '\0').collect()
    })
}

/// So that nothing of a deleted copy stays in memory that is free again.
fn overwrite(bytes: &mut [u8]) {
    bytes.fill(END);
    black_box(bytes);
}

/// What the lists show of an item, and whether it is removed.
#[derive(Clone, Copy)]
struct State {
    seq: i64,
    /// One bit for each of `Tab::ALL`.
    tabs: u8,
    hidden: bool,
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
#[derive(Clone)]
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
        self.text.capacity() - self.text.len() >= bytes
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

/// Every distinct word, for typos.
#[derive(Default)]
struct Words {
    hasher: RandomState,
    /// By their hash, or the next number that is free.
    ids: HashMap<u64, u32>,
    all: Vec<Box<str>>,
    letters: Vec<u64>,
    pairs: Vec<u64>,
    /// How many items have it.
    uses: Vec<u32>,
    free: Vec<u32>,
}

impl Words {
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
    accents: HashMap<char, char>,
    /// Without `DOUBLE`.
    simple: HashMap<char, char>,
    /// Oldest first, like the entries in each.
    chunks: Vec<Chunk>,
    /// The `seq` of each item.
    places: HashMap<i64, i64>,
    words: Words,
}

/// A term of the query. Short ones are looked for with their accents, as in the file.
struct Term {
    finder: Finder<'static>,
    is_short: bool,
    grams: Vec<u64>,
}

impl Index {
    pub(crate) fn load(db: &mut Connection) -> Result<Self> {
        let changed = Changed::default();
        let told = changed.clone();
        db.update_hook(Some(move |action, _: &str, table: &str, n: i64| {
            // A removed item only changes its state, a deleted one may leave its number to another.
            let other = table == "items" && action != rusqlite::hooks::Action::SQLITE_UPDATE;
            if other || table == "items" || table == "removed" {
                *told.lock().unwrap_or_else(PoisonError::into_inner).entry(n).or_default() |= other;
            }
        }))?;
        let accents = PLAIN.iter().flat_map(|&(plain, all)| all.chars().map(move |c| (c, plain)));
        let accents: HashMap<char, char> = accents.collect();
        let mut simple = accents.clone();
        simple.retain(|&c, _| !DOUBLE.contains(c));
        let (chunks, places, words) = (Vec::new(), HashMap::new(), Words::default());
        let mut index = Self { changed, accents, simple, chunks, places, words };
        let mut items = db.prepare(
            "SELECT n, seq, pinned, kind, n IN (SELECT n FROM removed), folded FROM items ORDER BY seq",
        )?;
        let mut rows = items.query([])?;
        while let Some(row) = rows.next()? {
            let state = state(row.get(1)?, row.get(2)?, row.get_ref(3)?.as_str()?, row.get(4)?);
            index.add(row.get(0)?, state, row.get_ref(5)?.as_str()?);
        }
        Ok(index)
    }

    /// Learn what changed. Until then, what was deleted is still here.
    pub(crate) fn refresh(&mut self, db: &Connection) -> Result<()> {
        let changed = take(&mut *self.changed.lock().unwrap_or_else(PoisonError::into_inner));
        let mut query = db.prepare_cached(
            "SELECT seq, pinned, kind, n IN (SELECT n FROM removed) FROM items WHERE n = ?",
        )?;
        let mut found = Vec::new();
        for (n, other) in changed {
            let state = query.query_row([n], |row| {
                Ok(state(row.get(0)?, row.get(1)?, row.get_ref(2)?.as_str()?, row.get(3)?))
            });
            let state = state.optional()?;
            if other || state.is_none() {
                self.remove(n);
            }
            found.extend(state.map(|state| (n, state)));
        }
        // Most are the newest now, so that they are added at the end.
        found.sort_unstable_by_key(|(_, state)| state.seq);
        let mut folded = db.prepare_cached("SELECT folded FROM items WHERE n = ?")?;
        for (n, state) in found {
            match self.places.get(&n) {
                None => folded.query_row([n], |row| {
                    self.add(n, state, row.get_ref(0)?.as_str()?);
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

    fn add(&mut self, n: i64, state: State, folded: &str) {
        let plain = plain(&self.accents, folded);
        let plain = plain.as_deref();
        let is_long = folded.len() > TEXT_BYTES || plain.is_some_and(|plain| plain.len() > TEXT_BYTES);
        let start = |text: &str| {
            let end = text.len().min(TEXT_BYTES);
            (0..=end).rev().find(|&end| text.is_char_boundary(end)).unwrap_or(0)
        };
        let mut text = Vec::with_capacity(2 * (TEXT_BYTES + 1));
        text.extend_from_slice(&folded.as_bytes()[..start(folded)]);
        text.push(END);
        let length = text.len();
        if let Some(plain) = plain {
            text.extend_from_slice(&plain.as_bytes()[..start(plain)]);
            text.push(END);
        }
        let mut more_words = false;
        let mut ids = Vec::new();
        let spoken = &*self.spoken(folded);
        let mut seen = HashSet::new();
        for (start, end) in words(spoken) {
            let word = &spoken[start..end];
            if word.chars().nth(MAX_WORD_CHARS).is_some() || !seen.insert(word) {
                continue;
            }
            if ids.len() == MAX_WORDS {
                more_words = true;
                break;
            }
            ids.push(self.words.add(word));
        }
        let grams = || all_grams(folded, plain.unwrap_or(folded));
        let rest = is_long.then(|| Box::new(Rest { grams: grams(), more_words }));
        self.insert(Loose { n, state, text, folded: length, words: ids, rest });
    }

    /// A folded text as the words of it are compared.
    fn spoken<'a>(&self, folded: &'a str) -> Cow<'a, str> {
        plain(&self.simple, folded).map_or(folded.into(), Into::into)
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
            item.words.iter().for_each(|&word| self.words.remove(word));
        }
    }

    /// The items with every term of a folded query, in the order to show them. `read` gets the whole folded
    /// text of one.
    pub(crate) fn exact(
        &self,
        query: &str,
        tab: Tab,
        limit: usize,
        read: impl Fn(i64) -> Result<String>,
    ) -> Result<Vec<i64>> {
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
                if (!is_here && entry.rest.is_none()) || !entry.state.is_in(tab) {
                    continue;
                }
                let is_whole = contains(chunk, entry, &terms, phrase.as_ref(), &self.accents, &read)?;
                found.extend(is_whole.map(|is_whole| (entry.n, is_whole)));
            }
            for (n, is_whole) in found.into_iter().rev() {
                if is_whole { &mut whole } else { &mut apart }.push(n);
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
        let plain = if is_short { None } else { plain(&self.accents, folded) };
        let text = plain.as_deref().unwrap_or(folded);
        Term { finder: Finder::new(text).into_owned(), is_short, grams: grams(text, is_short).collect() }
    }

    /// The whole query, with its accents and spaces.
    fn phrase(&self, folded: &str) -> Term {
        let plain = plain(&self.accents, folded);
        let grams = grams(plain.as_deref().unwrap_or(folded), false).collect();
        Term { finder: Finder::new(folded).into_owned(), is_short: true, grams }
    }

    /// Adds the words that are like this one, with the number of typos.
    pub(crate) fn find_similar<'a>(&'a self, word: &Typed, found: &mut Vec<(usize, &'a str)>) {
        const BLOCK: usize = 64;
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
                    let term = &*all[block * BLOCK + index];
                    found.extend(word.typos(term).map(|typos| (typos, term)));
                }
            }
        }
    }

    /// The items with words that `find_similar` doesn't know. Their text has to be read.
    pub(crate) fn has_more_words(&self) -> impl Iterator<Item = i64> {
        let entries = self.chunks.iter().flat_map(|chunk| &chunk.entries);
        entries.filter(|entry| entry.rest.as_ref().is_some_and(|rest| rest.more_words)).map(|entry| entry.n)
    }

    /// The words of a folded text, as `find_similar` compares them.
    pub(crate) fn words_of(&self, folded: &str) -> Vec<String> {
        let text = &*self.spoken(folded);
        let words = words(text).map(|(start, end)| &text[start..end]);
        words.filter(|word| word.chars().nth(MAX_WORD_CHARS).is_none()).map(String::from).collect()
    }

    /// The newest items with one word of each group. `also` are items that have more words than are here, with
    /// the groups that those are in.
    pub(crate) fn with_words(
        &self,
        groups: &[Vec<&str>],
        also: &HashMap<i64, Vec<usize>>,
        tab: Tab,
        limit: usize,
    ) -> Vec<i64> {
        let id = |word: &str| {
            let mut hash = self.words.hasher.hash_one(word);
            loop {
                let id = *self.words.ids.get(&hash)?;
                if *self.words.all[id as usize] == *word {
                    return Some(id);
                }
                hash = hash.wrapping_add(1);
            }
        };
        let groups: Vec<Vec<u32>> =
            groups.iter().map(|words| words.iter().filter_map(|word| id(word)).collect()).collect();
        // A bit for each word that is wanted, so that all others are skipped at once.
        let mut wanted = vec![0u64; self.words.all.len().div_ceil(64)];
        for id in groups.iter().flatten() {
            wanted[*id as usize / 64] |= 1 << (id % 64);
        }
        // Rare words often came together, so whole chunks can be skipped by their numbers.
        let first = groups.iter().flatten().copied().min().unwrap_or(0);
        let count = groups.iter().flatten().copied().max().unwrap_or(0) - first;
        let mut found = Vec::new();
        for chunk in self.chunks.iter().rev() {
            let near = |sum: u32, id: &u32| sum + u32::from(id.wrapping_sub(first) <= count);
            if chunk.long == 0 && chunk.words.iter().fold(0, near) == 0 {
                continue;
            }
            for (index, entry) in chunk.entries.iter().enumerate().rev() {
                let words = chunk.words(index).iter().copied();
                let has: Vec<u32> =
                    words.filter(|id| wanted[*id as usize / 64] >> (id % 64) & 1 == 1).collect();
                let more = if entry.rest.is_some() { also.get(&entry.n) } else { None };
                if (has.is_empty() && more.is_none()) || !entry.state.is_in(tab) {
                    continue;
                }
                let mut groups = groups.iter().enumerate();
                if groups.all(|(group, words)| {
                    words.iter().any(|id| has.contains(id)) || more.is_some_and(|more| more.contains(&group))
                }) {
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
    accents: &HashMap<char, char>,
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
    let plain = self::plain(accents, &folded);
    let (folded, plain) = (folded.as_bytes(), plain.as_deref().unwrap_or(&folded).as_bytes());
    let is_in = |term: &Term| is_in(term, folded, plain);
    Ok(terms.iter().all(is_in).then(|| phrase.is_none_or(is_in)))
}

fn state(seq: i64, pinned: bool, kind: &str, hidden: bool) -> State {
    let shows = |tab: &Tab| match tab {
        Tab::All => true,
        Tab::Pinned => pinned,
        tab => tab.kinds().contains(&kind),
    };
    let tabs = Tab::ALL.iter().rev().fold(0, |bits, tab| bits << 1 | u8::from(shows(tab)));
    State { seq, tabs, hidden }
}

impl State {
    fn is_in(self, tab: Tab) -> bool {
        !self.hidden && self.tabs >> (tab as u8) & 1 == 1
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
    use crate::{Item, Limits, Mark, Store, Tab};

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

    /// The same search with both.
    fn compare(store: &mut Store, query: &str, tab: Tab) -> usize {
        let index = store.index.take();
        let expected = store.search_in(query, tab, 50).unwrap();
        store.index = index;
        let found = store.search_in(query, tab, 50).unwrap();
        assert_eq!(found, expected, "{query:?} in {tab:?}");
        found.len()
    }

    #[test]
    fn finds_the_same_as_the_index_in_the_file() {
        let words: Vec<&str> = WORDS.split(' ').filter(|word| !word.is_empty()).collect();
        let mut found = 0;
        for seed in 0..3 {
            let random = &mut Random(seed);
            let mut store = Store::open_in_memory().unwrap();
            for step in 0..30 {
                add(&mut store, random, &words, step);
            }
            store.search_in_memory().unwrap();
            let mut hidden = Vec::new();
            for step in 30..400 {
                let id = random.below(step).to_string();
                match random.below(20) {
                    0..8 => add(&mut store, random, &words, step),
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
                        store.mark(&id, Mark::Certain).unwrap();
                        store.expire_secrets(i64::MAX / 2).unwrap();
                    }
                    18 if random.below(8) == 0 => {
                        let limits = Limits { items: 5, seconds: i64::MAX / 4, bytes: i64::MAX };
                        store.expire(&limits, 0).unwrap();
                    }
                    _ => {}
                }
                let tab = if random.below(3) == 0 { Tab::ALL[random.below(7)] } else { Tab::All };
                let query = query(random, &words);
                // Too short for the index in the file once the accent is gone, so only the other one finds it.
                let accents =
                    |term: &str| term.chars().filter(|c| ('\u{300}'..'\u{370}').contains(c)).count();
                let is_short = |term: &str| accents(term) > 0 && term.chars().count() - accents(term) < 3;
                if !crate::search::fold(query.chars()).split_whitespace().any(is_short) {
                    found += compare(&mut store, &query, tab);
                }
            }
        }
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
        store.add(&Item { id: step.to_string(), text, pinned, formats, large: Vec::new() }).unwrap();
    }

    #[test]
    fn treats_the_same_letters_as_equal() {
        let mut store = Store::open_in_memory().unwrap();
        let mut texts = Vec::new();
        for c in ('\u{1}'..='\u{ffff}').filter(|c| !c.is_whitespace()) {
            if super::may_have_accent(c)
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
        store.search_in_memory().unwrap();
        for text in texts.iter().step_by(3) {
            compare(&mut store, text, Tab::All);
        }
        for c in 'a'..='z' {
            compare(&mut store, &format!("ab{c}cd"), Tab::All);
        }
    }

    #[test]
    fn nothing_of_a_wiped_item_stays_in_memory() {
        let mut store = Store::open_in_memory().unwrap();
        store.search_in_memory().unwrap();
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
