use rusqlite::{Row, ToSql, params_from_iter};

use crate::{Match, Result, Store};

const PREVIEW_CHARS: u32 = 400;
/// The trigram index can't find anything shorter.
const MIN_INDEXED_CHARS: usize = 3;
const MAX_SPELLINGS: usize = 50;
/// Longer "words" are encoded data. Nobody mistypes those.
const MAX_WORD_CHARS: usize = 40;

/// Lower case, and Arabic without the marks and letter variants people leave out when typing.
pub(crate) fn fold(text: impl Iterator<Item = char>) -> String {
    text.filter(|c| !matches!(c, '\u{640}' | '\u{64b}'..='\u{65f}' | '\u{670}'))
        .map(|c| match c {
            'أ' | 'إ' | 'آ' | 'ٱ' => 'ا',
            'ى' => 'ي',
            'ة' => 'ه',
            _ => c,
        })
        .flat_map(char::to_lowercase)
        .collect()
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
fn letters(word: impl Iterator<Item = char>) -> u64 {
    word.fold(0, |bits, c| bits | 1 << (c as u32 % 64))
}

fn quote(term: &str) -> String {
    format!("\"{}\"", term.replace('"', "\"\""))
}

impl Store {
    /// Items that contain every term of the query, whole phrase first, then newest first.
    /// If there are none, items with similar words, so typos still find something.
    pub fn search(&mut self, query: &str, limit: u32) -> Result<Vec<Match>> {
        let query = fold(query.trim().chars());
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let exact = self.search_exact(&query, limit)?;
        if exact.is_empty() { self.search_similar(&query, limit) } else { Ok(exact) }
    }

    fn search_exact(&self, query: &str, limit: u32) -> Result<Vec<Match>> {
        let (long, short): (Vec<_>, Vec<_>) =
            query.split_whitespace().partition(|term| term.chars().count() >= MIN_INDEXED_CHARS);
        let mut filters = String::new();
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
        self.matches(&filters, order, &values, limit)
    }

    fn search_similar(&mut self, query: &str, limit: u32) -> Result<Vec<Match>> {
        let words: Vec<(Vec<char>, u64)> = query
            .split(|c: char| !c.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(|word| word.chars().take(MAX_WORD_CHARS))
            .map(|word| (word.clone().collect(), letters(word)))
            .collect();
        // Words too short for typos: the exact search already covered them.
        if words.iter().all(|(word, _)| allowed_typos(word.len()) == 0) {
            return Ok(Vec::new());
        }

        if self.vocabulary.is_none() {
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
        }
        let mut spellings: Vec<Vec<(usize, &str)>> = vec![Vec::new(); words.len()];
        let mut candidate = Vec::new();
        for term in self.vocabulary.as_deref().unwrap_or_default().lines() {
            let term_letters = letters(term.chars());
            for ((word, word_letters), found) in words.iter().zip(&mut spellings) {
                let allowed = allowed_typos(word.len());
                if (word_letters & !term_letters).count_ones() as usize > allowed {
                    continue;
                }
                candidate.clear();
                candidate.extend(term.chars());
                if let Some(typos) = typos(word, &candidate, allowed) {
                    found.push((typos, term));
                }
            }
        }

        let groups: Vec<String> = spellings
            .into_iter()
            .map(|mut found| {
                found.sort();
                found.truncate(MAX_SPELLINGS);
                let terms: Vec<_> = found.iter().map(|(_, term)| quote(term)).collect();
                format!("({})", terms.join(" OR "))
            })
            .collect();
        if groups.iter().any(|group| group == "()") {
            return Ok(Vec::new());
        }
        let filter = " AND n IN (SELECT rowid FROM words WHERE words MATCH ?)";
        self.matches(filter, "", &[groups.join(" AND ")], limit)
    }

    /// `filters` and `order` are fixed SQL. Everything the user typed goes through `values`.
    fn matches(&self, filters: &str, order: &str, values: &[String], limit: u32) -> Result<Vec<Match>> {
        let sql = format!(
            "SELECT id, substr(text, 1, {PREVIEW_CHARS}), pinned, n FROM items
             WHERE true{filters} ORDER BY {order} seq DESC LIMIT ?"
        );
        let mut mimes =
            self.db.prepare_cached("SELECT mime FROM formats WHERE item = ? ORDER BY position")?;
        let to_match = |row: &Row| {
            Ok(Match {
                id: row.get(0)?,
                preview: row.get(1)?,
                pinned: row.get(2)?,
                mimes: mimes.query_map([row.get::<_, i64>(3)?], |row| row.get(0))?.collect::<Result<_>>()?,
            })
        };
        let values = values.iter().map(|value| value as &dyn ToSql).chain([&limit as &dyn ToSql]);
        self.db.prepare_cached(&sql)?.query_map(params_from_iter(values), to_match)?.collect()
    }
}

fn allowed_typos(word_chars: usize) -> usize {
    match word_chars {
        0..=3 => 0,
        4..=7 => 1,
        _ => 2,
    }
}

/// Typos needed to turn `word` into `term` or into its start (so it works while typing).
/// A wrong, missing, extra or swapped letter counts as one. None if more than `allowed`.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_typos() {
        let check = |word: &str, term: &str, allowed| {
            typos(&word.chars().collect::<Vec<_>>(), &term.chars().collect::<Vec<_>>(), allowed)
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

    #[test]
    fn folds_case_and_arabic() {
        assert_eq!(fold("ÉCOLE Straße".chars()), "école straße");
        assert_eq!(fold("مُحَمَّد إلى الـقاهرة".chars()), "محمد الي القاهره");
    }
}
