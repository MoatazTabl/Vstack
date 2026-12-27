//! What the user sees in Arabic. On its own, because the language is the same for the whole program.

use vstack_logic::tr;
use vstack_logic::words::{count, is_arabic, list, use_arabic};

/// Without what only decides about the order.
fn plain(text: &str) -> String {
    text.chars().filter(|sign| !matches!(sign, '\u{200f}' | '\u{2066}'..='\u{2069}')).collect()
}

#[test]
fn arabic_has_its_own_words_and_forms() {
    use_arabic(true);
    assert!(is_arabic());
    assert_eq!(tr!("Settings…"), "الإعدادات…");
    let files = [1, 2, 3, 11, 100, 1234].map(|number| count("%n files", number));
    assert_eq!(files, ["ملف واحد", "ملفان", "3 ملفات", "11 ملفًا", "100 ملف", "1,234 ملفًا"]);
    // A value stays in one piece, and the line starts at the right, also after a name in Latin letters.
    assert_eq!(tr!("%1 of %2", "1.9 GB", "16 GB"), "\u{2068}1.9 GB\u{2069} من \u{2068}16 GB\u{2069}");
    assert!(
        tr!(
            "Vstack %1 is ready. It is installed when Vstack starts again, or now in the menu of this icon.",
            2
        )
        .starts_with('\u{200f}')
    );
    assert_eq!(plain(&list(&["Firefox", "", tr!("just now")])), "Firefox، الآن");
    assert!(list(&["Firefox", tr!("just now")]).starts_with('\u{200f}'));
    use_arabic(false);
    assert_eq!(tr!("Settings…"), "Settings…");
}
