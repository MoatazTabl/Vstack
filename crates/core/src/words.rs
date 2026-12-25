//! The words of a text as typos and first letters are looked for in them. A name in code has several, such as
//! `getUserProfile`, `user_profile` and `user-profile`.

use std::collections::HashSet;

use vstack_kind::{fold_char, is_plain_arabic};

use crate::accents::plain_char;

/// Longer "words" are encoded data. Nobody mistypes those.
pub(crate) const MAX_WORD_CHARS: usize = 40;
const SEARCHABLE_CHARS: usize = 100_000;
/// A name with more than this is no name.
const MAX_PARTS: usize = 8;
/// How long a query for first letters can be.
pub(crate) const INITIALS: std::ops::RangeInclusive<usize> = 3..=5;

/// Where a word is in a text, in bytes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Word {
    pub start: usize,
    pub end: usize,
    /// Whether it is one of the parts of a name, or no name at all. Otherwise it is several parts of a name up
    /// to its end, joined.
    pub is_part: bool,
}

fn is_letter(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || is_plain_arabic(c)
        || (!c.is_ascii() && (c.is_alphanumeric() || matches!(c, '\u{300}'..='\u{36f}' | '\u{640}')))
}

/// Calls `tell` with each word, folded and without accents, the parts of a name before what they are joined.
pub(crate) fn words(text: &str, mut tell: impl FnMut(&str, Word)) {
    let mut folded = String::new();
    let mut parts: Vec<(usize, usize)> = Vec::new();
    let mut letters = text.char_indices().peekable();
    let mut start = None;
    // Lower case, upper case, or neither.
    let (mut before, mut two_before) = (None, None);
    loop {
        let next = letters.next();
        let letter = next.filter(|&(_, c)| is_letter(c));
        let place = next.map_or(text.len(), |(place, _)| place);
        let case = letter.and_then(|(_, c)| case(c));
        match (letter, start) {
            (Some(_), None) => start = Some(place),
            // aB
            (Some(_), Some(from)) if before == Some(false) && case == Some(true) => {
                parts.push((from, place));
                start = Some(place);
            }
            // ABc: a new one begins with the B
            (Some(_), Some(from))
                if two_before == Some(true) && before == Some(true) && case == Some(false) =>
            {
                let previous = text[..place].char_indices().next_back().map_or(place, |(place, _)| place);
                parts.push((from, previous));
                start = Some(previous);
            }
            (Some(_), Some(_)) => {}
            (None, _) => {
                parts.extend(start.take().map(|from| (from, place)));
                let goes_on = matches!(next, Some((_, '_' | '-')))
                    && !parts.is_empty()
                    && letters.peek().is_some_and(|&(_, c)| is_letter(c));
                if !goes_on {
                    tell_name(text, &parts, &mut folded, &mut tell);
                    parts.clear();
                }
            }
        }
        (two_before, before) = (before, case);
        if next.is_none() {
            return;
        }
    }
}

fn case(c: char) -> Option<bool> {
    match c {
        _ if c.is_lowercase() => Some(false),
        _ if c.is_uppercase() => Some(true),
        _ => None,
    }
}

fn tell_name(text: &str, parts: &[(usize, usize)], folded: &mut String, tell: &mut impl FnMut(&str, Word)) {
    let mut one = |start: usize, end: usize, is_part: bool| {
        fold_word(&text[start..end], folded);
        // Most are short, which their bytes tell sooner.
        let end_of_word = match folded.len() {
            0..=MAX_WORD_CHARS => None,
            _ => folded.char_indices().nth(MAX_WORD_CHARS).map(|(end, _)| end),
        };
        // Of a long name the start is enough to compare it.
        if is_part && end_of_word.is_some() || folded.is_empty() {
            return;
        }
        tell(&folded[..end_of_word.unwrap_or(folded.len())], Word { start, end, is_part });
    };
    if parts.len() > MAX_PARTS {
        // Encoded data has upper and lower case anywhere, so only the signs between words count.
        let mut from = parts[0].0;
        for (index, &(_, end)) in parts.iter().enumerate() {
            if parts.get(index + 1).is_none_or(|next| next.0 > end) {
                one(from, end, true);
                from = parts.get(index + 1).map_or(end, |next| next.0);
            }
        }
        return;
    }
    parts.iter().for_each(|&(start, end)| one(start, end, true));
    if let Some((&(_, end), others)) = parts.split_last() {
        others.iter().for_each(|&(start, _)| one(start, end, false));
    }
}

/// Folded, without accents and what isn't a letter.
fn fold_word(word: &str, folded: &mut String) {
    folded.clear();
    for c in word.chars() {
        if c.is_ascii() {
            if c.is_ascii_alphanumeric() {
                folded.push(c.to_ascii_lowercase());
            }
        } else if is_plain_arabic(c) {
            folded.push(c);
        } else {
            folded.extend(fold_char(c).filter_map(plain_char));
        }
    }
}

/// The start of a text, as much of it as is searched.
/// shortcut: only the start of a very long text is searchable, raise it if someone misses a match
pub(crate) fn searchable(text: &str) -> &str {
    let end = (text.len() > SEARCHABLE_CHARS).then(|| text.char_indices().nth(SEARCHABLE_CHARS)).flatten();
    end.map_or(text, |(end, _)| &text[..end])
}

/// The places of the words that are in these sets: the first of each set, or all of them.
pub(crate) fn places(text: &str, sets: &[HashSet<String>], all: bool) -> Vec<(usize, usize)> {
    let mut places = Vec::new();
    // Where the last one of each set was.
    let mut last: Vec<Option<usize>> = vec![None; sets.len()];
    words(text, |word, place| {
        for (set, last) in sets.iter().zip(&mut last) {
            // One part of a name is closer than all of the rest from there on.
            let is_new = last.is_none_or(|start| all && (place.is_part || start != place.start));
            if is_new && set.contains(word) {
                places.push((place.start, place.end));
                *last = Some(place.start);
            }
        }
    });
    places
}

/// How many letters of a query, from each of its letters on, a word has: that one as its first letter, and
/// the others later on in the same order.
pub(crate) fn steps(query: &[char], word: &str) -> [u8; *INITIALS.end()] {
    let mut steps = [0; *INITIALS.end()];
    let first = word.chars().next();
    for (from, step) in steps.iter_mut().enumerate().take(query.len()) {
        if Some(query[from]) == first {
            let mut wanted = query[from..].iter().peekable();
            *step = word.chars().filter(|c| wanted.next_if(|wanted| *wanted == c).is_some()).count() as u8;
        }
    }
    steps
}

/// Goes from word to word with how many letters of the query those before had, as one bit for each number.
/// Returns whether these words are all of it.
pub(crate) fn follow(reached: &mut u8, steps: [u8; *INITIALS.end()], length: usize) -> bool {
    let mut next = 0;
    for (from, &step) in steps.iter().enumerate().take(length) {
        // It can begin at any word, but one word alone is not enough.
        if from == 0 || *reached >> from & 1 == 1 {
            let most = if from == 0 { usize::from(step).min(length - 1) } else { step.into() };
            next |= (1..=most).fold(0, |bits, count| bits | 1 << (from + count));
        }
    }
    *reached = next;
    next >> length & 1 == 1
}

/// The letters of the first words that begin with these letters. Empty if there are none.
pub(crate) fn initials(text: &str, query: &str) -> Vec<(usize, usize)> {
    let query: Vec<char> = query.chars().collect();
    let mut parts: Vec<(Word, [u8; *INITIALS.end()])> = Vec::new();
    words(text, |word, place| {
        if place.is_part {
            parts.push((place, steps(&query, word)));
        }
    });
    let found = (0..parts.len()).find_map(|first| split(&parts[first..], 0, query.len()));
    let mut places = Vec::new();
    let mut from = 0;
    for ((word, _), count) in parts
        .iter()
        .skip(found.as_ref().map_or(0, |(first, _)| parts.len() - first))
        .zip(found.as_ref().map(|(_, counts)| counts.as_slice()).unwrap_or_default())
    {
        let mut wanted = query[from..from + count].iter().peekable();
        for (place, c) in text[word.start..word.end].char_indices() {
            let is_wanted = fold_char(c).filter_map(plain_char).any(|c| wanted.peek() == Some(&&c));
            if is_wanted {
                wanted.next();
                places.push((word.start + place, word.start + place + c.len_utf8()));
            }
        }
        from += count;
    }
    places
}

/// How many letters each of the first words has, with as many words as possible. Also returns how many words
/// there were from the first on.
fn split(parts: &[(Word, [u8; *INITIALS.end()])], from: usize, length: usize) -> Option<(usize, Vec<usize>)> {
    let (_, steps) = parts.first()?;
    let most = usize::from(steps[from]);
    (1..=most).find_map(|count| {
        if from + count == length {
            return (from > 0).then(|| (parts.len(), vec![count]));
        }
        let (_, mut counts) = split(&parts[1..], from + count, length)?;
        counts.insert(0, count);
        Some((parts.len(), counts))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(text: &str) -> Vec<String> {
        let mut all = Vec::new();
        words(text, |word, place| all.push(format!("{word}{}", if place.is_part { "" } else { "+" })));
        all
    }

    #[test]
    fn splits_names() {
        assert_eq!(all("getUserProfile"), ["get", "user", "profile", "getuserprofile+", "userprofile+"]);
        assert_eq!(all("a user_profile, x"), ["a", "user", "profile", "userprofile+", "x"]);
        assert_eq!(all("--well-known--"), ["well", "known", "wellknown+"]);
        assert_eq!(all("HTTPServer2 iPhone"), ["http", "server2", "httpserver2+", "i", "phone", "iphone+"]);
        assert_eq!(all("École مُحَمَّد ٢٠٢٦"), ["ecole", "محمد", "2026"]);
        assert_eq!(all("a - b_ _c"), ["a", "b", "c"]);
        assert_eq!(all("aBcDeFgHiJkLmNoPqRsT-x"), ["abcdefghijklmnopqrst", "x"]);
        assert_eq!(all(&"x".repeat(41)), [""; 0]);
        assert_eq!(all(""), [""; 0]);
    }

    #[test]
    fn follows_first_letters() {
        let matches = |text: &str, query: &str| {
            let letters: Vec<char> = query.chars().collect();
            let mut reached = 0;
            let mut found = false;
            words(text, |word, place| {
                if place.is_part {
                    found |= follow(&mut reached, steps(&letters, word), letters.len());
                }
            });
            assert_eq!(found, !initials(text, query).is_empty(), "{query} in {text}");
            found
        };
        assert!(matches("git checkout", "gco"));
        assert!(matches("a git checkout", "gch"));
        assert!(matches("npm run build", "nrb"));
        assert!(matches("getUserProfile", "gup"));
        assert!(matches("go go get it", "ggi"), "a later start");
        assert!(!matches("gco", "gco"), "one word");
        assert!(!matches("git a checkout", "gco"));
        assert!(!matches("git", "gco"));
    }
}
