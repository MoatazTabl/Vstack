//! The part of a text that shows where a search matched.

use std::collections::HashSet;

use vstack_kind::{fold, fold_char, is_plain_arabic};

use crate::words::{initials, places};

pub(crate) const EXCERPT_CHARS: usize = 400;
/// A list shows about this much of the first line. A match in there doesn't need an excerpt.
const VISIBLE_CHARS: usize = 30;
/// What is left of the line before the match, at most.
const CHARS_BEFORE: usize = 16;

/// What matched, as folded text.
pub(crate) enum Wanted {
    /// Each word of the query, anywhere, also inside words.
    Parts(Vec<String>),
    /// Whole words, one of each set for each word of the query.
    Words(Vec<HashSet<String>>),
    /// The first letters of words that follow each other.
    Initials(String),
}

impl Wanted {
    /// Where to look at a text first, in bytes. None if something isn't in it. `phrase` is the whole query,
    /// which is a better place than any of its words.
    fn place(&self, text: &str, folded: &str, phrase: &str) -> Option<usize> {
        match self {
            Self::Parts(_) => folded.find(phrase).map(|place| unfolded(text, place)),
            Self::Words(sets) => {
                let places = places(text, sets, false);
                places.iter().map(|&(start, _)| start).max().filter(|_| places.len() == sets.len())
            }
            Self::Initials(query) => initials(text, query).first().map(|&(start, _)| start),
        }
    }

    /// The first and the last character of each match, in order.
    fn characters(&self, text: &str, folded: &str) -> Vec<(u32, u32)> {
        let (mut places, folds) = match self {
            Self::Parts(parts) => {
                let mut places = Vec::new();
                for part in parts {
                    let found = folded.match_indices(part.as_str());
                    places.extend(found.map(|(start, part)| (start, start + part.len())));
                }
                (places, true)
            }
            Self::Words(sets) => (places(text, sets, true), false),
            Self::Initials(query) => (initials(text, query), false),
        };
        if places.is_empty() {
            return Vec::new();
        }
        places.sort_unstable();
        // Which character each byte came from.
        let mut sources: Vec<u32> = Vec::with_capacity(folded.len());
        for (c, index) in text.chars().zip(0..) {
            let bytes = match c {
                '\0'..='\x7f' => 1,
                _ if !folds => c.len_utf8(),
                _ if is_plain_arabic(c) => 2,
                _ => fold_char(c).map(char::len_utf8).sum(),
            };
            sources.extend(std::iter::repeat_n(index, bytes));
        }
        places.into_iter().map(|(start, end)| (sources[start], sources[end - 1])).collect()
    }
}

/// A part of a text with the places of all matches in it, as the first character and the one after the
/// last.
pub(crate) type Excerpt = (String, Vec<(u32, u32)>);

/// The start of a text, if a match is visible there. `start` is as much of it as an excerpt has.
pub(crate) fn excerpt_at_start(start: &str, phrase: &str, wanted: &Wanted) -> Option<Excerpt> {
    let folded = fold(start.chars());
    let place = wanted.place(start, &folded, phrase)?;
    (start_of_excerpt(start, place) == 0).then(|| (start.into(), marks(start, &folded, wanted)))
}

/// The start of the text, or the lines from the match on if it wouldn't be visible there.
// shortcut: "ecole" finds "école" but isn't marked in it, fold accents too if someone minds
pub(crate) fn excerpt(text: &str, folded: &str, phrase: &str, wanted: &Wanted) -> Excerpt {
    let place = wanted.place(text, folded, phrase).or_else(|| match wanted {
        // Without the whole phrase: the word that takes longest to show up is the one to look for.
        Wanted::Parts(parts) => {
            let last = parts.iter().filter_map(|part| folded.find(part.as_str())).max();
            last.map(|place| unfolded(text, place))
        }
        Wanted::Words(sets) => places(text, sets, false).into_iter().map(|(start, _)| start).max(),
        Wanted::Initials(_) => None,
    });
    let start = place.map_or(0, |place| start_of_excerpt(text, place));
    let mut excerpt: String = if start > 0 { "…".into() } else { String::new() };
    excerpt.extend(text[start..].chars().take(EXCERPT_CHARS));
    let marks = marks(&excerpt, &fold(excerpt.chars()), wanted);
    (excerpt, marks)
}

/// The place in the text of a place in its folded form.
fn unfolded(text: &str, place: usize) -> usize {
    // Usually most of it has the same length in both, so that is skipped at once.
    let same = text.bytes().position(|byte| !byte.is_ascii()).unwrap_or(text.len());
    if place < same {
        return place;
    }
    let mut folded = same;
    let after = text[same..].char_indices().find(|&(_, c)| {
        folded += match c {
            '\0'..='\x7f' => 1,
            // Plain Arabic letters
            'ا'..='غ' | 'ف'..='ي' => 2,
            _ => fold_char(c).map(char::len_utf8).sum(),
        };
        folded > place
    });
    after.map_or(0, |(index, _)| same + index)
}

fn start_of_excerpt(text: &str, place: usize) -> usize {
    let before = &text[..place];
    let mut visible = 0;
    let is_far = before.split_whitespace().any(|word| {
        visible += word.chars().take(VISIBLE_CHARS).count() + 1;
        visible >= VISIBLE_CHARS
    });
    if !is_far {
        return 0;
    }
    let line = before.rfind('\n').map_or(0, |end| end + 1);
    let line = place - before[line..].trim_start().len();
    let Some((near, _)) = text[line..place].char_indices().rev().nth(CHARS_BEFORE) else { return line };
    // From a whole word on, unless the match is deep inside a long one.
    let near = line + near;
    text[near..place]
        .find(char::is_whitespace)
        .map_or(near, |space| place - text[near + space..place].trim_start().len())
}

/// In characters, in order and without overlaps.
fn marks(text: &str, folded: &str, wanted: &Wanted) -> Vec<(u32, u32)> {
    let mut marks: Vec<(u32, u32)> = Vec::new();
    for (start, last) in wanted.characters(text, folded) {
        match marks.last_mut() {
            Some(mark) if start <= mark.1 => mark.1 = mark.1.max(last + 1),
            _ => marks.push((start, last + 1)),
        }
    }
    marks
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With the matches in brackets.
    fn shown(text: &str, query: &str) -> String {
        let query = fold(query.chars());
        let wanted = Wanted::Parts(query.split_whitespace().map(String::from).collect());
        let result = excerpt(text, &fold(text.chars()), &query, &wanted);
        let start: String = text.chars().take(EXCERPT_CHARS).collect();
        if let Some(quick) = excerpt_at_start(&start, &query, &wanted) {
            assert_eq!(quick, result, "the same without reading all of it");
        }
        show(result)
    }

    fn show((excerpt, marks): Excerpt) -> String {
        let mut shown = String::new();
        for (c, index) in excerpt.chars().zip(0..) {
            shown.extend(marks.iter().filter(|mark| mark.1 == index).map(|_| ']'));
            shown.extend(marks.iter().filter(|mark| mark.0 == index).map(|_| '['));
            shown.push(c);
        }
        shown.extend(marks.iter().filter(|mark| mark.1 as usize == excerpt.chars().count()).map(|_| ']'));
        shown
    }

    #[test]
    fn a_match_at_the_start_keeps_the_start() {
        assert_eq!(shown("  Hello big World\nmore", "world hel"), "  [Hel]lo big [World]\nmore");
        assert_eq!(shown("no match", "x"), "no match");
        assert_eq!(shown("", "x"), "");
        assert_eq!(shown("aXbx", "x a"), "[aX]b[x]", "neighbours are one mark");
    }

    #[test]
    fn a_later_match_shows_its_line_and_the_next() {
        let text = "The first line is about something else\n\n\tkey = zebra\nafter\n";
        assert_eq!(shown(text, "zebra"), "…key = [zebra]\nafter\n");
        let long = format!("{} the quick brown fox jumps over", "word ".repeat(100));
        assert_eq!(shown(&long, "fox"), "…the quick brown [fox] jumps over");
        let one_word = format!("{}zebra{}", "x".repeat(100), "y".repeat(1000));
        let shown = shown(&one_word, "zebra");
        assert!(shown.starts_with(&format!("…{}[zebra]yy", "x".repeat(17))), "{shown}");
        assert_eq!(shown.chars().count(), EXCERPT_CHARS + 3);
    }

    #[test]
    fn the_phrase_counts_more_than_its_words() {
        let filler = "nothing to see here at all ".repeat(5);
        let text = format!("git {filler}\ngit push\n{filler}\npush");
        assert!(shown(&text, "git push").starts_with("…[git] [push]\n"));
        assert!(
            shown(&text, "push git").starts_with("…[push]\n") || shown(&text, "push git").contains("[push]")
        );
        assert!(shown(&format!("a {filler}\nrare thing"), "a rare").starts_with("…[ra"));
    }

    #[test]
    fn marks_the_original_arabic_letters() {
        assert_eq!(shown("ذهبَ أحمد إلى المدرسة", "احمد"), "ذهبَ [أحمد] إلى المدرسة");
        let text = format!("{}\nهذا مُحَمَّد هنا", "كلام طويل قبل السطر ".repeat(5));
        assert_eq!(shown(&text, "محمد"), "…هذا [مُحَمَّد] هنا");
        assert_eq!(shown("س\u{fefb}م عليكم", "سلام"), "[س\u{fefb}م] عليكم");
        // Every character that is folded in a special way, or counted in a quick one, before the match.
        let odd: String = ('\u{80}'..='\u{7ff}').chain('\u{fef0}'..='\u{ff40}').collect();
        assert_eq!(shown(&format!("{odd} zebra"), "zebra"), "…[zebra]");
    }

    #[test]
    fn similar_words_are_marked_whole() {
        let wanted = Wanted::Words(vec![HashSet::from(["report".into(), "reports".into()])]);
        let text = "Reports, reporting, REPORT";
        let shown = show(excerpt(text, &fold(text.chars()), "reprot", &wanted));
        assert_eq!(shown, "[Reports], reporting, [REPORT]");
    }
}
