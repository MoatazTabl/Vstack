use std::collections::HashMap;

use rusqlite::{Row, Statement, ToSql, params_from_iter};

use crate::excerpt::{Wanted, excerpt, excerpt_at_start};
use crate::layout::other_layout;
use crate::{Match, Result, Store, Tab};

/// The trigram index can't find anything shorter.
pub(crate) const MIN_INDEXED_CHARS: usize = 3;
/// Of a match. The second is `EXCERPT_CHARS` of the text.
const COLUMNS: &str = "id, substr(text, 1, 400), pinned, n, kind";
const MAX_SPELLINGS: usize = 50;
/// Longer "words" are encoded data. Nobody mistypes those.
pub(crate) const MAX_WORD_CHARS: usize = 40;

/// Lower case, and Arabic without the marks and letter variants people leave out when typing.
pub(crate) fn fold(text: impl Iterator<Item = char>) -> String {
    let mut folded = String::with_capacity(text.size_hint().0);
    for c in text {
        // By far the most, and much quicker.
        if c.is_ascii() {
            folded.push(c.to_ascii_lowercase());
        } else if is_plain_arabic(c) {
            folded.push(c);
        } else {
            folded.extend(fold_char(c));
        }
    }
    folded
}

/// The usual Arabic letters that `fold` leaves as they are.
pub(crate) fn is_plain_arabic(c: char) -> bool {
    matches!(c, 'ا' | 'ب' | 'ت'..='غ' | 'ف'..='و' | 'ي')
}

pub(crate) fn fold_char(c: char) -> impl Iterator<Item = char> {
    let (first, second) = match c {
        '\u{640}' | '\u{64b}'..='\u{65f}' | '\u{670}' => (None, None),
        'أ' | 'إ' | 'آ' | 'ٱ' => (Some('ا'), None),
        'ى' => (Some('ي'), None),
        'ة' => (Some('ه'), None),
        // Lam and alef as one character, which is what the B key types with some layouts.
        '\u{fef5}'..='\u{fefc}' => (Some('ل'), Some('ا')),
        _ => (Some(c), None),
    };
    first.into_iter().chain(second).flat_map(char::to_lowercase)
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
    /// Items that contain every term of the query, whole phrase first, then newest first.
    /// If there are none, the same for what these keys type in the other layout, US or Arabic.
    /// If there are still none, items with similar words, so typos find something.
    pub fn search(&mut self, query: &str, limit: u32) -> Result<Vec<Match>> {
        self.search_in(query, Tab::All, limit)
    }

    /// The same, but only for what this tab shows.
    pub fn search_in(&mut self, query: &str, tab: Tab, limit: u32) -> Result<Vec<Match>> {
        // SQLite would take that for the end.
        let query = query.replace('\0', "");
        let typed = query.trim();
        if let Some(index) = &mut self.index {
            index.refresh(&self.db)?;
        }
        for query in std::iter::once(typed.to_string()).chain(other_layout(typed)) {
            let query = fold(query.chars());
            // What is left of vowel marks alone is nothing.
            if query.trim().is_empty() {
                continue;
            }
            let found = self.search_exact(&query, tab, limit)?;
            if !found.is_empty() {
                return Ok(found);
            }
        }
        self.search_similar(&fold(typed.chars()), tab, limit)
    }

    fn search_exact(&self, query: &str, tab: Tab, limit: u32) -> Result<Vec<Match>> {
        let (long, short): (Vec<_>, Vec<_>) =
            query.split_whitespace().partition(|term| term.chars().count() >= MIN_INDEXED_CHARS);
        let wanted = Wanted::Parts(query.split_whitespace().map(String::from).collect());
        if let Some(index) = &self.index {
            let found = index.exact(query, tab, limit as usize, |n| self.folded(n))?;
            return self.describe(&found, query, &wanted);
        }
        let mut filters = only(tab);
        let mut values: Vec<String> = Vec::new();
        if !long.is_empty() {
            filters += " AND n IN (SELECT rowid FROM substrings WHERE substrings MATCH ?)";
            values.push(long.iter().map(|term| quote(term)).collect::<Vec<_>>().join(" AND "));
        }
        for term in &short {
            filters += " AND folded GLOB ?";
            values.push(contains(term));
        }
        let mut order = "";
        if long.len() + short.len() > 1 {
            order = "folded GLOB ? DESC,";
            values.push(contains(query));
        }
        self.matches(&filters, order, &values, limit, query, &wanted)
    }

    fn search_similar(&mut self, query: &str, tab: Tab, limit: u32) -> Result<Vec<Match>> {
        let words = query.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty());
        let words: Vec<Typed> = words.map(Typed::new).collect();
        // Words too short for typos: the exact search already covered them.
        if words.iter().all(|word| word.allowed() == 0) {
            return Ok(Vec::new());
        }

        self.read_words()?;
        // Of the few items that have more words than the index in memory, if that is used.
        let mut more: HashMap<String, Vec<i64>> = HashMap::new();
        if let Some(index) = &self.index {
            for n in index.has_more_words() {
                for word in index.words_of(&self.folded(n)?) {
                    more.entry(word).or_default().push(n);
                }
            }
        }
        let mut spellings = vec![Vec::new(); words.len()];
        let read = self.vocabulary.as_deref().filter(|_| self.index.is_none()).unwrap_or_default();
        for term in read.lines().chain(more.keys().map(String::as_str)) {
            let letters = letters(term.chars());
            for (word, found) in words.iter().zip(&mut spellings) {
                if !word.lacks_too_many(letters) {
                    found.extend(word.typos(term).map(|typos| (typos, term)));
                }
            }
        }
        if let Some(index) = &self.index {
            for (word, found) in words.iter().zip(&mut spellings) {
                index.find_similar(word, found);
            }
        }
        spellings.iter_mut().for_each(keep_best);
        if spellings.iter().any(Vec::is_empty) {
            return Ok(Vec::new());
        }
        let terms = |found: &Vec<(usize, &str)>| found.iter().map(|(_, term)| term.to_string()).collect();
        let wanted = Wanted::Words(spellings.iter().map(terms).collect());
        if let Some(index) = &self.index {
            let mut also: HashMap<i64, Vec<usize>> = HashMap::new();
            for (group, found) in spellings.iter().enumerate() {
                for n in found.iter().filter_map(|(_, word)| more.get(*word)).flatten() {
                    also.entry(*n).or_default().push(group);
                }
            }
            let groups: Vec<Vec<&str>> =
                spellings.iter().map(|found| found.iter().map(|(_, word)| *word).collect()).collect();
            return self.describe(&index.with_words(&groups, &also, tab, limit as usize), query, &wanted);
        }
        let either = |found: &Vec<(usize, &str)>| {
            let terms: Vec<_> = found.iter().map(|(_, term)| quote(term)).collect();
            format!("({})", terms.join(" OR "))
        };
        let groups: Vec<String> = spellings.iter().map(either).collect();
        let filters = only(tab) + " AND n IN (SELECT rowid FROM words WHERE words MATCH ?)";
        self.matches(&filters, "", &[groups.join(" AND ")], limit, query, &wanted)
    }

    /// The first search with a typo after a change needs every word there is. Do this ahead of it.
    pub fn read_words(&mut self) -> Result<()> {
        if let Some(index) = &mut self.index {
            return index.refresh(&self.db);
        }
        if self.vocabulary.is_some() {
            return Ok(());
        }
        let mut all = String::new();
        let mut query = self.db.prepare_cached("SELECT term FROM vocabulary")?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            let term = row.get_ref(0)?.as_str()?;
            if term.chars().nth(MAX_WORD_CHARS).is_none() {
                all += term;
                all.push('\n');
            }
        }
        self.vocabulary = Some(all);
        Ok(())
    }

    /// `filters` and `order` are fixed SQL. Everything the user typed goes through `values`.
    /// `phrase` and `wanted` are what to show of each item.
    fn matches(
        &self,
        filters: &str,
        order: &str,
        values: &[String],
        limit: u32,
        phrase: &str,
        wanted: &Wanted,
    ) -> Result<Vec<Match>> {
        let sql = format!(
            "SELECT {COLUMNS} FROM kept
             WHERE true{filters} ORDER BY {order} seq DESC LIMIT ?"
        );
        let values = values.iter().map(|value| value as &dyn ToSql).chain([&limit as &dyn ToSql]);
        let mut query = self.db.prepare_cached(&sql)?;
        self.show(&mut query, params_from_iter(values), phrase, wanted)
    }

    /// What `matches` returns, for these items in this order. None of them may be a removed one.
    fn describe(&self, items: &[i64], phrase: &str, wanted: &Wanted) -> Result<Vec<Match>> {
        let one = format!("SELECT {COLUMNS} FROM items WHERE n = ?");
        let mut query = self.db.prepare_cached(&one)?;
        let mut found = Vec::new();
        for n in items {
            found.extend(self.show(&mut query, [n], phrase, wanted)?);
        }
        Ok(found)
    }

    /// The whole folded text of an item.
    fn folded(&self, n: i64) -> Result<String> {
        self.db.prepare_cached("SELECT folded FROM items WHERE n = ?")?.query_row([n], |row| row.get(0))
    }

    /// `query` returns the columns of `matches`.
    fn show(
        &self,
        query: &mut Statement,
        values: impl rusqlite::Params,
        phrase: &str,
        wanted: &Wanted,
    ) -> Result<Vec<Match>> {
        let mut mimes =
            self.db.prepare_cached("SELECT mime FROM formats WHERE item = ? ORDER BY position")?;
        let mut large = self.db.prepare_cached("SELECT mime FROM large WHERE item = ? ORDER BY file")?;
        let mut whole = self.db.prepare_cached("SELECT text, folded FROM items WHERE n = ?")?;
        let to_match = |row: &Row| {
            let n: i64 = row.get(3)?;
            let (preview, marks) = match excerpt_at_start(row.get_ref(1)?.as_str()?, phrase, wanted) {
                Some(excerpt) => excerpt,
                None => whole.query_row([n], |row| {
                    Ok(excerpt(row.get_ref(0)?.as_str()?, row.get_ref(1)?.as_str()?, phrase, wanted))
                })?,
            };
            let mut types: Vec<String> = mimes.query_map([n], |row| row.get(0))?.collect::<Result<_>>()?;
            for mime in large.query_map([n], |row| row.get(0))? {
                types.push(mime?);
            }
            Ok(Match {
                id: row.get(0)?,
                preview,
                marks,
                pinned: row.get(2)?,
                mimes: types,
                kind: row.get(4)?,
            })
        };
        query.query_map(values, to_match)?.collect()
    }
}

/// Those with the fewest typos.
fn keep_best(found: &mut Vec<(usize, &str)>) {
    // There may be very many, and each up to twice.
    if found.len() > 2 * MAX_SPELLINGS {
        found.select_nth_unstable(2 * MAX_SPELLINGS);
        found.truncate(2 * MAX_SPELLINGS);
    }
    found.sort_unstable();
    found.dedup();
    found.truncate(MAX_SPELLINGS);
}

/// SQL for what a tab shows.
fn only(tab: Tab) -> String {
    match tab.kinds() {
        _ if tab == Tab::Pinned => " AND pinned".into(),
        [] => String::new(),
        // They are names of ours, without quotes.
        kinds => format!(" AND kind IN ('{}')", kinds.join("', '")),
    }
}

fn allowed_typos(word_chars: usize) -> usize {
    match word_chars {
        0..=3 => 0,
        4..=7 => 1,
        _ => 2,
    }
}

/// A word of the query, ready to be compared with many others.
pub(crate) struct Typed {
    chars: usize,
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
        let mut typed =
            Self { chars: 0, letters: 0, counts: [0; 64], pairs, ascii: [0; 128], others: Vec::new() };
        for (index, c) in word.chars().enumerate() {
            typed.chars += 1;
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

    fn allowed(&self) -> usize {
        allowed_typos(self.chars)
    }

    /// Whether so many letters are missing in a term, which has these, that it can be skipped.
    pub(crate) fn lacks_too_many(&self, term_letters: u64) -> bool {
        let mut missing = self.letters & !term_letters;
        let mut count = 0;
        while missing != 0 {
            count += usize::from(self.counts[missing.trailing_zeros() as usize]);
            if count > self.allowed() {
                return true;
            }
            missing &= missing - 1;
        }
        false
    }

    /// Whether a term with these letters and pairs can surely be skipped. Not as exact as `lacks_too_many`, but
    /// without a branch, so that many are checked at once.
    pub(crate) fn is_unlike(&self, letters: u64, pairs: u64) -> bool {
        let allowed = self.allowed() as u32;
        ((self.letters & !letters).count_ones() > allowed)
            | ((self.pairs & !pairs).count_ones() > 3 * allowed)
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
    pub(crate) fn typos(&self, term: &str) -> Option<usize> {
        let last = 1u64 << (self.chars - 1);
        let (mut more, mut less) = (u64::MAX, 0u64); // than the number above
        let (mut same, mut places_before) = (0u64, 0u64);
        let mut typos = self.chars;
        let mut best = typos;
        for c in term.chars().take(self.chars + self.allowed()) {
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
        Some(best).filter(|&best| best <= self.allowed())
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

    #[test]
    fn folds_case_and_arabic() {
        for c in ('\0'..='\u{ffff}').filter(|&c| c.is_ascii() || is_plain_arabic(c)) {
            assert!(fold([c].into_iter()).chars().eq(fold_char(c)), "{c}");
            assert!(c.is_ascii() || c.is_alphanumeric(), "{c}");
        }
        assert_eq!(fold("ÉCOLE Straße".chars()), "école straße");
        assert_eq!(fold("مُحَمَّد إلى الـقاهرة".chars()), "محمد الي القاهره");
    }
}
