//! How text is compared when it is searched. The history and the popup have to agree on it.

/// Lower case, Arabic without the marks and letter variants people leave out when typing, and Arabic digits
/// like the others.
pub fn fold(text: impl Iterator<Item = char>) -> String {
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
pub fn is_plain_arabic(c: char) -> bool {
    matches!(c, 'ا' | 'ب' | 'ت'..='غ' | 'ف'..='و' | 'ي')
}

pub fn is_arabic_digit(c: char) -> bool {
    matches!(c, '٠'..='٩' | '۰'..='۹')
}

pub fn fold_char(c: char) -> impl Iterator<Item = char> {
    let (first, second) = match c {
        '\u{640}' | '\u{64b}'..='\u{65f}' | '\u{670}' => (None, None),
        'أ' | 'إ' | 'آ' | 'ٱ' => (Some('ا'), None),
        'ى' => (Some('ي'), None),
        'ة' => (Some('ه'), None),
        // Lam and alef as one character, which is what the B key types with some layouts.
        '\u{fef5}'..='\u{fefc}' => (Some('ل'), Some('ا')),
        // The last four bits of both kinds are the number.
        _ if is_arabic_digit(c) => (char::from_digit(c as u32 & 15, 10), None),
        _ => (Some(c), None),
    };
    first.into_iter().chain(second).flat_map(char::to_lowercase)
}

/// How well something matches a search, best first. Newer ones come first within each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rank {
    /// It contains the whole query as it was typed.
    Whole,
    /// It contains every word of it.
    Words,
    /// The same for what these keys type in the other keyboard layout.
    Layout,
    /// It comes from an app or a day in the query, and contains the other words.
    Origin,
    /// It contains similar words.
    Typos,
    /// It contains words that begin with these letters.
    Initials,
}

impl Rank {
    const ALL: [Self; 6] =
        [Self::Whole, Self::Words, Self::Layout, Self::Origin, Self::Typos, Self::Initials];

    /// For who can't have this type.
    pub fn number(self) -> u8 {
        self as u8
    }

    pub fn from_number(number: u8) -> Option<Self> {
        Self::ALL.get(usize::from(number)).copied()
    }

    /// Of a folded text, if it contains every word of a folded query. None if it doesn't.
    pub fn of(text: &str, query: &str) -> Option<Self> {
        let all = query.split_whitespace().all(|word| text.contains(word));
        all.then(|| if text.contains(query.trim()) { Self::Whole } else { Self::Words })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_case_and_arabic() {
        for c in ('\0'..='\u{ffff}').filter(|&c| c.is_ascii() || is_plain_arabic(c)) {
            assert!(fold([c].into_iter()).chars().eq(fold_char(c)), "{c}");
            assert!(c.is_ascii() || c.is_alphanumeric(), "{c}");
        }
        assert_eq!(fold("ÉCOLE Straße".chars()), "école straße");
        assert_eq!(fold("مُحَمَّد إلى الـقاهرة".chars()), "محمد الي القاهره");
        assert_eq!(fold("٠١٢٣٤٥٦٧٨٩ ۰۱۲۳۴۵۶۷۸۹".chars()), "0123456789 0123456789");
    }

    #[test]
    fn ranks_keep_their_numbers() {
        for (number, rank) in (0..).zip(Rank::ALL) {
            assert_eq!((rank.number(), Rank::from_number(number)), (number, Some(rank)));
        }
        assert_eq!(Rank::from_number(9), None);
        assert_eq!(Rank::of("git push", "git push "), Some(Rank::Whole));
        assert_eq!(Rank::of("git push", "push git"), Some(Rank::Words));
        assert_eq!(Rank::of("git push", "git pull"), None);
    }
}
