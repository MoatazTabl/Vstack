use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use rusqlite::{ToSql, params_from_iter};
use vstack_kind::{Rank, fold};

use crate::accents::plain;
use crate::days::day;
use crate::excerpt::{Wanted, excerpt, excerpt_at_start};
use crate::layout::other_layout;
use crate::memory::{Index, Only, Origins};
use crate::store::now;
use crate::words::{INITIALS, MAX_WORD_CHARS, searchable, words};
use crate::{Match, Result, Store, Tab};

/// The trigram index can't find anything shorter.
pub(crate) const MIN_INDEXED_CHARS: usize = 3;
/// With this many items that contain the query, nobody needs similar ones.
const ENOUGH: usize = 10;
const MAX_SPELLINGS: usize = 200;
/// Words of a query that can stand for an app or a day. Each more doubles the ways to look for them.
const MAX_ORIGINS: usize = 4;

/// Something that was found, and what to show of it.
struct Hit {
    n: i64,
    rank: Rank,
    shown: Rc<Shown>,
}

struct Shown {
    /// The whole query.
    phrase: String,
    wanted: Wanted,
}

impl Shown {
    /// The words of a query, wherever they are.
    fn parts(phrase: &str) -> Rc<Self> {
        let parts = phrase.split_whitespace().map(String::from).collect();
        Rc::new(Self { phrase: phrase.into(), wanted: Wanted::Parts(parts) })
    }
}

/// Each item only once, the best first.
struct Hits {
    all: Vec<Hit>,
    known: HashSet<i64>,
    limit: usize,
}

impl Hits {
    fn is_full(&self) -> bool {
        self.all.len() >= self.limit
    }

    fn add(&mut self, n: i64, rank: Rank, shown: &Rc<Shown>) {
        if !self.is_full() && self.known.insert(n) {
            self.all.push(Hit { n, rank, shown: shown.clone() });
        }
    }
}

/// A GLOB pattern for "contains this". GLOB is several times faster than instr() on Arabic.
fn contains(term: &str) -> String {
    let mut pattern = String::from("*");
    for c in term.chars() {
        match c {
            '*' | '?' | '[' => pattern.extend(['[', c, ']']),
            _ => pattern.push(c),
        }
    }
    pattern + "*"
}

/// One bit per letter, more or less. Each typo changes at most one letter of the query, so a term
/// that lacks more of its letters than that can be skipped without counting typos.
pub(crate) fn letters(word: impl Iterator<Item = char>) -> u64 {
    word.fold(0, |bits, c| bits | 1 << (c as u32 % 64))
}

/// The same for each two letters that follow each other. A typo changes at most three of those: two letters
/// that are swapped, with the ones beside them.
pub(crate) fn pairs(word: &str) -> u64 {
    let pairs = word.chars().zip(word.chars().skip(1));
    pairs.fold(0, |bits, (one, two)| {
        let both = (one as u32).wrapping_mul(31).wrapping_add(two as u32);
        bits | 1 << (both.wrapping_mul(0x9e37_79b1) >> 26)
    })
}

fn quote(term: &str) -> String {
    format!("\"{}\"", term.replace('"', "\"\""))
}

impl Store {
    /// Items that contain every term of the query, whole phrase first, then newest first. Below them come, in
    /// this order and the newest first within each:
    /// - what these keys type in the other layout, US or Arabic, if there are only a few exact ones
    /// - items from an app or a day that is in the query, with its other terms
    /// - items with similar words, the fewest typos first, if there are only a few exact ones
    /// - items with words that begin with these letters, in the same case
    pub fn search(&mut self, query: &str, limit: u32) -> Result<Vec<Match>> {
        self.search_in(query, Tab::All, limit)
    }

    /// The same, but only for what this tab shows.
    pub fn search_in(&mut self, query: &str, tab: Tab, limit: u32) -> Result<Vec<Match>> {
        // SQLite would take that for the end.
        let query = query.replace('\0', "");
        let typed = query.trim();
        let folded = fold(typed.chars());
        // What is left of vowel marks alone is nothing.
        let mut readings: Vec<String> = [folded.clone()]
            .into_iter()
            .chain(other_layout(typed).iter().map(|reading| fold(reading.chars())))
            .filter(|reading| !reading.trim().is_empty())
            .collect();
        readings.dedup();
        self.read_words()?;
        let Some(index) = &self.index else { return Ok(Vec::new()) };

        let limit = limit as usize;
        let mut hits = Hits { all: Vec::new(), known: HashSet::new(), limit };
        let mut only = Only { tab, ..Only::default() };
        if !folded.trim().is_empty() {
            let shown = Shown::parts(&folded);
            for (n, is_whole) in self.exact(index, &folded, &only, limit)? {
                hits.add(n, if is_whole { Rank::Whole } else { Rank::Words }, &shown);
            }
        }
        // Everything that isn't what was typed must not lead to passwords.
        only.no_secrets = true;
        let is_enough = hits.all.len() >= ENOUGH;
        if !is_enough {
            let mut found = Vec::new();
            for reading in readings.iter().filter(|reading| **reading != folded) {
                let shown = Shown::parts(reading);
                let exact = self.exact(index, reading, &only, limit)?;
                found.extend(exact.into_iter().map(|(n, _)| (n, shown.clone())));
            }
            found.sort_by_key(|(n, _)| std::cmp::Reverse(index.seq(*n)));
            found.iter().for_each(|(n, shown)| hits.add(*n, Rank::Layout, shown));
        }
        self.add_origins(index, &folded, tab, &mut hits)?;
        if !is_enough && !hits.is_full() {
            self.add_similar(index, &readings, &only, &mut hits)?;
            if INITIALS.contains(&folded.chars().count()) && folded.chars().all(char::is_alphanumeric) {
                let query = plain(&folded).unwrap_or(folded);
                let found = index.with_initials(&query, &only, limit);
                let shown = Rc::new(Shown { phrase: String::new(), wanted: Wanted::Initials(query) });
                found.into_iter().for_each(|n| hits.add(n, Rank::Initials, &shown));
            }
        }
        self.describe(&hits.all)
    }

    /// The items with every term of a folded query, in the order to show them, and whether each contains the
    /// whole query.
    pub(crate) fn exact(
        &self,
        index: &Index,
        query: &str,
        only: &Only,
        limit: usize,
    ) -> Result<Vec<(i64, bool)>> {
        if self.is_in_memory {
            return index.exact(query, only, limit, |n| self.column(n, "folded"));
        }
        let (long, short) = terms(query);
        let mut values: Vec<String> = Vec::new();
        let mut filters = only_in(only.tab);
        if only.no_secrets {
            // The first part is what its index knows.
            filters += " AND n NOT IN (SELECT n FROM items WHERE expires != 0 AND expires != -2)";
        }
        let mut whole = "true";
        if long.len() + short.len() > 1 {
            whole = "folded GLOB ?";
            values.push(contains(query));
        }
        if !long.is_empty() {
            filters += " AND n IN (SELECT rowid FROM substrings WHERE substrings MATCH ?)";
            values.push(all_of(&long));
        }
        for term in &short {
            filters += " AND folded GLOB ?";
            values.push(contains(term));
        }
        let sql = format!(
            "SELECT n, {whole} AS whole FROM kept WHERE true{filters} ORDER BY whole DESC, seq DESC LIMIT ?"
        );
        let limit = limit as i64;
        let values = values.iter().map(|value| value as &dyn ToSql).chain([&limit as &dyn ToSql]);
        let mut query = self.db.prepare_cached(&sql)?;
        query.query_map(params_from_iter(values), |row| Ok((row.get(0)?, row.get(1)?)))?.collect()
    }

    /// Items from an app or a day that the query names, if they contain its other terms.
    fn add_origins(&self, index: &Index, query: &str, tab: Tab, hits: &mut Hits) -> Result<()> {
        let terms: Vec<&str> = query.split_whitespace().collect();
        let mut named: Vec<(usize, Origins)> = Vec::new();
        for (place, term) in terms.iter().enumerate() {
            let mut origins = index.origins(term);
            origins.time = day(&self.db, term, now())?.unwrap_or(0..0);
            if !origins.is_empty() && named.len() < MAX_ORIGINS {
                named.push((place, origins));
            }
        }
        // Each of them can also be a word of the text. Those with more of the text show more.
        let mut ways: Vec<u32> = (1..1 << named.len()).collect();
        ways.sort_by_key(|way| way.count_ones());
        let mut found = Vec::new();
        for way in ways {
            let names: Vec<&(usize, Origins)> =
                (0..).zip(&named).filter(|(bit, _)| way >> bit & 1 == 1).map(|(_, name)| name).collect();
            let is_name = |place: &usize| names.iter().any(|(name, _)| name == place);
            let text = (0..).zip(&terms).filter(|(place, _)| !is_name(place)).map(|(_, term)| *term);
            let text = text.collect::<Vec<_>>().join(" ");
            let origins = names.iter().map(|(_, origins)| origins.clone()).collect();
            let shown = Shown::parts(&text);
            let only = Only { tab, no_secrets: false, origins };
            found.extend(self.from(index, &text, &only, hits)?.into_iter().map(|n| (n, shown.clone())));
        }
        found.sort_by_key(|(n, _)| std::cmp::Reverse(index.seq(*n)));
        found.iter().for_each(|(n, shown)| hits.add(*n, Rank::Origin, shown));
        Ok(())
    }

    /// The newest items from some place with these terms in their text, but none that is known.
    fn from(&self, index: &Index, text: &str, only: &Only, hits: &Hits) -> Result<Vec<i64>> {
        let is_new = |n: &i64| !hits.known.contains(n);
        if text.is_empty() {
            return Ok(index.items(only).filter(is_new).take(hits.limit).collect());
        }
        if self.is_in_memory {
            let found = self.exact(index, text, only, hits.limit + hits.known.len())?;
            return Ok(found.into_iter().map(|(n, _)| n).filter(is_new).collect());
        }
        let (long, short) = terms(text);
        let mut query = self.db.prepare_cached("SELECT rowid FROM substrings WHERE substrings MATCH ?")?;
        let with_long: Option<HashSet<i64>> = match long.as_slice() {
            [] => None,
            long => Some(query.query_map([all_of(long)], |row| row.get(0))?.collect::<Result<_>>()?),
        };
        let mut has = self.db.prepare_cached("SELECT folded GLOB ? FROM items WHERE n = ?")?;
        let short: Vec<String> = short.iter().map(|term| contains(term)).collect();
        let mut found = Vec::new();
        for n in index.items(only).filter(is_new) {
            if with_long.as_ref().is_some_and(|with_long| !with_long.contains(&n)) {
                continue;
            }
            let mut has_all = true;
            for term in &short {
                has_all = has_all && has.query_row((term, n), |row| row.get(0))?;
            }
            if has_all {
                found.push(n);
                if found.len() == hits.limit {
                    break;
                }
            }
        }
        Ok(found)
    }

    /// Items with words like those of one of these folded queries.
    fn add_similar(&self, index: &Index, readings: &[String], only: &Only, hits: &mut Hits) -> Result<()> {
        let mut found = Vec::new();
        for reading in readings {
            let reading = plain(reading).unwrap_or_else(|| reading.clone());
            let typed = reading.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty());
            let typed: Vec<Typed> = typed.map(Typed::new).collect();
            // Words too short for typos: the exact search already covered them.
            if typed.iter().all(|word| word.allowed == 0) {
                continue;
            }
            let mut spellings: Vec<Vec<(usize, u32)>> =
                typed.iter().map(|word| index.find_similar(word)).collect();
            spellings.iter_mut().for_each(keep_best);
            let mut sets: Vec<HashSet<String>> = spellings
                .iter()
                .map(|found| found.iter().map(|(_, id)| index.word(*id).into()).collect())
                .collect();
            let mut here = Vec::new();
            if spellings.iter().all(|found| !found.is_empty()) {
                here = index.with_words(&spellings, only, hits.limit + hits.known.len());
            }
            // The few that have more words than the index have to be read.
            for n in index.with_more_words(only) {
                if let Some((typos, words)) = similar_in(&self.column(n, "text")?, &typed) {
                    here.retain(|(_, other)| *other != n);
                    here.push((typos, n));
                    sets.iter_mut().zip(words).for_each(|(set, words)| set.extend(words));
                }
            }
            let shown = Rc::new(Shown { phrase: String::new(), wanted: Wanted::Words(sets) });
            found.extend(here.into_iter().map(|(typos, n)| (typos, n, shown.clone())));
        }
        found.sort_by_key(|(typos, n, _)| (*typos, std::cmp::Reverse(index.seq(*n))));
        found.iter().for_each(|(_, n, shown)| hits.add(*n, Rank::Typos, shown));
        Ok(())
    }

    /// The first search needs every word there is, and later ones what changed. Do this ahead of it.
    pub fn read_words(&mut self) -> Result<()> {
        match &mut self.index {
            Some(index) => index.refresh(&self.db),
            None => {
                self.index = Some(Index::load(&mut self.db, self.is_in_memory)?);
                Ok(())
            }
        }
    }

    /// The whole text of an item. `name` is one of ours.
    fn column(&self, n: i64, name: &str) -> Result<String> {
        let sql = format!("SELECT {name} FROM items WHERE n = ?");
        self.db.prepare_cached(&sql)?.query_row([n], |row| row.get(0))
    }

    /// None of them may be a removed one.
    fn describe(&self, hits: &[Hit]) -> Result<Vec<Match>> {
        // The second is `EXCERPT_CHARS` of the text.
        let mut item = self.db.prepare_cached(
            "SELECT id, substr(text, 1, 400), pinned, kind, expires NOT IN (0, -2) FROM items WHERE n = ?",
        )?;
        let mut whole = self.db.prepare_cached("SELECT text, folded FROM items WHERE n = ?")?;
        let mut mimes =
            self.db.prepare_cached("SELECT mime FROM formats WHERE item = ? ORDER BY position")?;
        let mut large = self.db.prepare_cached("SELECT mime FROM large WHERE item = ? ORDER BY file")?;
        let mut matches = Vec::with_capacity(hits.len());
        for &Hit { n, rank, ref shown } in hits {
            let Shown { phrase, wanted } = &**shown;
            let mut types: Vec<String> = mimes.query_map([n], |row| row.get(0))?.collect::<Result<_>>()?;
            for mime in large.query_map([n], |row| row.get(0))? {
                types.push(mime?);
            }
            matches.push(item.query_row([n], |row| {
                let (preview, marks) = match excerpt_at_start(row.get_ref(1)?.as_str()?, phrase, wanted) {
                    // Not even which part of it was found.
                    _ if row.get(4)? => Default::default(),
                    Some(excerpt) => excerpt,
                    None => whole.query_row([n], |row| {
                        Ok(excerpt(row.get_ref(0)?.as_str()?, row.get_ref(1)?.as_str()?, phrase, wanted))
                    })?,
                };
                Ok(Match {
                    id: row.get(0)?,
                    preview,
                    marks,
                    pinned: row.get(2)?,
                    mimes: types,
                    kind: row.get(3)?,
                    rank,
                })
            })?);
        }
        Ok(matches)
    }
}

/// The terms of a query that the index in the file knows, and those that are too short for it.
fn terms(query: &str) -> (Vec<&str>, Vec<&str>) {
    query.split_whitespace().partition(|term| term.chars().count() >= MIN_INDEXED_CHARS)
}

/// What to ask that index for.
fn all_of(terms: &[&str]) -> String {
    terms.iter().map(|term| quote(term)).collect::<Vec<_>>().join(" AND ")
}

/// Whether a text has words like all of these: with how many typos, and the words like each.
fn similar_in(text: &str, typed: &[Typed]) -> Option<(usize, Vec<HashSet<String>>)> {
    let mut found: Vec<HashMap<String, usize>> = vec![HashMap::new(); typed.len()];
    words(searchable(text), |word, _| {
        let letters = letters(word.chars());
        for (typed, found) in typed.iter().zip(&mut found) {
            if !typed.lacks_too_many(letters)
                && !found.contains_key(word)
                && let Some(typos) = typed.typos(word)
            {
                found.insert(word.into(), typos);
            }
        }
    });
    let typos = found.iter().map(|words| words.values().min()).sum::<Option<usize>>()?;
    Some((typos, found.into_iter().map(|words| words.into_keys().collect()).collect()))
}

/// Those with the fewest typos.
fn keep_best(found: &mut Vec<(usize, u32)>) {
    if found.len() > MAX_SPELLINGS {
        found.select_nth_unstable(MAX_SPELLINGS);
        found.truncate(MAX_SPELLINGS);
    }
}

/// SQL for what a tab shows.
fn only_in(tab: Tab) -> String {
    match tab.kinds() {
        _ if tab == Tab::Pinned => " AND pinned".into(),
        [] => String::new(),
        // They are names of ours, without quotes.
        kinds => format!(" AND kind IN ('{}')", kinds.join("', '")),
    }
}

/// Letters of a word in which only a swap is a typo.
const SWAPPED_ONLY: usize = 3;

fn allowed_typos(word_chars: usize) -> usize {
    match word_chars {
        0..=2 => 0,
        // Only two that are swapped, see `Typed::typos`. Most other words are one letter away.
        3..=7 => 1,
        _ => 2,
    }
}

/// A word of the query, ready to be compared with many others.
pub(crate) struct Typed {
    chars: usize,
    allowed: usize,
    /// How many of its letters a term may lack.
    missing: usize,
    letters: u64,
    /// How often each of the letters in `letters` is in it, by the number of its bit.
    counts: [u8; 64],
    pairs: u64,
    /// For each different letter a bit for each place where it is, for ASCII and for others.
    ascii: [u64; 128],
    others: Vec<(char, u64)>,
}

impl Typed {
    fn new(word: &str) -> Self {
        let word: String = word.chars().take(MAX_WORD_CHARS).collect();
        let pairs = pairs(&word);
        let chars = word.chars().count();
        let allowed = allowed_typos(chars);
        let missing = if chars == SWAPPED_ONLY { 0 } else { allowed };
        let mut typed = Self {
            chars,
            allowed,
            missing,
            letters: 0,
            counts: [0; 64],
            pairs,
            ascii: [0; 128],
            others: Vec::new(),
        };
        for (index, c) in word.chars().enumerate() {
            typed.letters |= letters([c].into_iter());
            typed.counts[c as usize % 64] += 1;
            if c.is_ascii() {
                typed.ascii[c as usize] |= 1 << index;
            } else if let Some((_, places)) = typed.others.iter_mut().find(|(other, _)| *other == c) {
                *places |= 1 << index;
            } else {
                typed.others.push((c, 1 << index));
            }
        }
        typed
    }

    /// Whether so many letters are missing in a term, which has these, that it can be skipped.
    pub(crate) fn lacks_too_many(&self, term_letters: u64) -> bool {
        let mut missing = self.letters & !term_letters;
        let mut count = 0;
        while missing != 0 {
            count += usize::from(self.counts[missing.trailing_zeros() as usize]);
            if count > self.missing {
                return true;
            }
            missing &= missing - 1;
        }
        false
    }

    /// Whether a term with these letters and pairs can surely be skipped. Not as exact as `lacks_too_many`, but
    /// without a branch, so that many are checked at once.
    pub(crate) fn is_unlike(&self, letters: u64, pairs: u64) -> bool {
        ((self.letters & !letters).count_ones() > self.missing as u32)
            | ((self.pairs & !pairs).count_ones() > 3 * self.allowed as u32)
    }

    fn places(&self, c: char) -> u64 {
        match self.ascii.get(c as usize) {
            Some(places) => *places,
            None => self.others.iter().find(|(other, _)| *other == c).map_or(0, |(_, places)| *places),
        }
    }

    /// Typos needed to turn this into `term` or into its start (so it works while typing).
    /// A wrong, missing, extra or swapped letter counts as one. None if there are more than allowed.
    ///
    /// This is the usual table with a column for each letter of the term, but a whole column at once: each
    /// number differs from its neighbours by one at most, so two bits for each are enough. See Hyyro, "A
    /// Bit-Vector Algorithm for Computing Levenshtein and Damerau Edit Distances", 2003.
    ///
    /// With only three letters, only swapped ones count, and only if there are no others in the term.
    pub(crate) fn typos(&self, term: &str) -> Option<usize> {
        let last = 1u64 << (self.chars - 1);
        let (mut more, mut less) = (u64::MAX, 0u64); // than the number above
        let (mut same, mut places_before) = (0u64, 0u64);
        let mut typos = self.chars;
        let mut best = typos;
        for c in term.chars().take(self.chars + self.allowed) {
            let places = self.places(c);
            let swapped = ((!same & places) << 1) & places_before;
            same = ((places & more).wrapping_add(more) ^ more) | places | less | swapped;
            let right_more = less | !(same | more); // than the number to the left
            let right_less = same & more;
            typos = typos + usize::from(right_more & last != 0) - usize::from(right_less & last != 0);
            best = best.min(typos);
            let right_more = right_more << 1 | 1;
            more = right_less << 1 | !(same | right_more);
            less = right_more & same;
            places_before = places;
        }
        if self.chars == SWAPPED_ONLY && best > 0 {
            // The places in this word that the letters of the term must have.
            let is_like = |order: [u64; SWAPPED_ONLY]| {
                let mut term = term.chars();
                order.iter().all(|place| term.next().is_some_and(|c| self.places(c) & place != 0))
                    && term.next().is_none()
            };
            return (is_like([2, 1, 4]) || is_like([1, 4, 2])).then_some(1);
        }
        Some(best).filter(|&best| best <= self.allowed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_typos() {
        let check = |word: &str, term: &str, allowed| {
            assert_eq!(allowed, allowed_typos(word.chars().count()), "{word}");
            Typed::new(word).typos(term)
        };
        assert_eq!(check("hello", "hello", 1), Some(0));
        assert_eq!(check("hexlo", "hello", 1), Some(1));
        assert_eq!(check("ehllo", "hello", 1), Some(1), "swapped letters");
        assert_eq!(check("wrld", "world", 1), Some(1), "missing letter");
        assert_eq!(check("progrm", "programming", 1), Some(1), "still typing");
        assert_eq!(check("hello", "help", 1), None);
        assert_eq!(check("hello", "he", 1), None);
        assert_eq!(check("gti", "git", 1), Some(1));
        assert_eq!(check("gti", "tgi", 1), Some(1));
        assert_eq!(check("git", "gitlab", 1), Some(0), "still typing");
        for other in ["gitlab", "tig", "gut", "gt", "gtti", "tti", "gii", "ggt"] {
            assert_eq!(check("gti", other, 1), None, "{other}");
        }
        assert_eq!(check("aab", "aba", 1), Some(1));
        assert_eq!(check("aab", "abb", 1), None);
        assert_eq!(check("gi", "ig", 0), None);
        let long: String = "a".repeat(MAX_WORD_CHARS);
        assert_eq!(check(&long, &long, 2), Some(0));
    }

    /// The same as `Typed::typos`, with the usual table.
    fn typos(word: &[char], term: &[char], allowed: usize) -> Option<usize> {
        if term.len() + allowed < word.len() {
            return None;
        }
        let term = &term[..term.len().min(word.len() + allowed)];
        let mut before = [0; MAX_WORD_CHARS + 1];
        let mut previous: [usize; MAX_WORD_CHARS + 1] = std::array::from_fn(|i| i);
        let mut current = [0; MAX_WORD_CHARS + 1];
        for i in 1..=word.len() {
            current[0] = i;
            let mut best = i;
            for j in 1..=term.len() {
                let wrong = usize::from(word[i - 1] != term[j - 1]);
                let mut cost = (previous[j - 1] + wrong).min(previous[j] + 1).min(current[j - 1] + 1);
                if i > 1 && j > 1 && word[i - 1] == term[j - 2] && word[i - 2] == term[j - 1] {
                    cost = cost.min(before[j - 2] + 1);
                }
                current[j] = cost;
                best = best.min(cost);
            }
            if best > allowed {
                return None;
            }
            (before, previous, current) = (previous, current, before);
        }
        previous[..=term.len()].iter().min().copied().filter(|&typos| typos <= allowed)
    }

    #[test]
    fn counts_typos_like_the_usual_table() {
        let letters: Vec<char> = "abcdبت".chars().collect();
        let mut random = 1u32;
        let mut next = |max: usize| {
            random ^= random << 13;
            random ^= random >> 17;
            random ^= random << 5;
            random as usize % max
        };
        let mut similar = 0;
        for _ in 0..50_000 {
            let mut word: Vec<char> = (0..4 + next(8)).map(|_| letters[next(6)]).collect();
            let mut term = word.clone();
            for _ in 0..next(4) {
                let place = next(term.len());
                match next(4) {
                    0 => term[place] = letters[next(6)],
                    1 => term.insert(place, letters[next(6)]),
                    2 if term.len() > 1 => drop(term.remove(place)),
                    _ if place > 0 => term.swap(place, place - 1),
                    _ => {}
                }
            }
            term.extend((0..next(4)).map(|_| letters[next(6)]));
            if next(20) == 0 {
                word = word.repeat(5);
                word.truncate(MAX_WORD_CHARS);
                term = word.clone();
                term.swap(3, 19);
            }
            let expected = typos(&word, &term, allowed_typos(word.len()));
            let typed = Typed::new(&word.iter().collect::<String>());
            assert_eq!(typed.typos(&term.iter().collect::<String>()), expected, "{word:?} {term:?}");
            if expected.is_some() {
                similar += 1;
                assert!(!typed.lacks_too_many(super::letters(term.iter().copied())), "{word:?} {term:?}");
                let pairs = pairs(&term.iter().collect::<String>());
                assert!(!typed.is_unlike(super::letters(term.iter().copied()), pairs), "{word:?} {term:?}");
            }
        }
        assert!(similar > 10_000, "only {similar}");
    }
}
