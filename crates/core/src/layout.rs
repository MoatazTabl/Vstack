//! Text that was typed while the wrong keyboard layout was active: US instead of Arabic, or the
//! other way round.

// The same keys on both layouts. The B key types lam and alef at once, as one character.
const US: &str = "`qwertyuiop[]asdfghjkl;'zxcvbnm,./";
const ARABIC: &str = "ذضصثقفغعهخحجدشسيبلاتنمكطئءؤر\u{fefb}ىةوزظ";
const US_SHIFTED: &str = "QWERTYUIOPASDFGHJKLZXCVBNM?";
const ARABIC_SHIFTED: &str =
    "\u{64e}\u{64b}\u{64f}\u{64c}\u{fef9}إ`÷×؛\u{650}\u{64d}][\u{fef7}أـ،/~\u{652}}{\u{fef5}آ'؟";
/// Those that type a letter in Arabic too. For the others, Caps Lock is the likely reason.
const LETTERS_WITH_SHIFT: &str = "TYGHBN";

const LAM_ALEF: &str = "لا";
/// Each lam and alef is either the B key or G and H, so there are twice as many readings.
const MAX_LAM_ALEF: usize = 3;

/// What the same keys type in the other layout. More than one if that isn't certain, likely ones
/// first, and none if it would be the same.
pub(crate) fn other_layout(typed: &str) -> Vec<String> {
    if !typed.chars().any(is_arabic) {
        let arabic: String = typed.chars().map(to_arabic).collect();
        return if arabic == typed { Vec::new() } else { vec![arabic] };
    }
    let mut readings = vec![String::new()];
    for (index, part) in typed.split(LAM_ALEF).enumerate() {
        if index > 0 {
            let both = if index <= MAX_LAM_ALEF { &["gh", "b"][..] } else { &["gh"] };
            readings =
                both.iter().flat_map(|keys| readings.iter().map(move |old| old.clone() + keys)).collect();
        }
        let latin: String = part.chars().map(to_us).collect();
        readings.iter_mut().for_each(|reading| *reading += &latin);
    }
    readings
}

fn is_arabic(c: char) -> bool {
    matches!(c, '\u{600}'..='\u{6ff}' | '\u{fef5}'..='\u{fefc}')
}

fn same_key(c: char, from: &str, to: &str) -> Option<char> {
    to.chars().nth(from.chars().position(|key| key == c)?)
}

fn to_arabic(c: char) -> char {
    let shifted = LETTERS_WITH_SHIFT.contains(c) || c == '?';
    let key = if shifted { same_key(c, US_SHIFTED, ARABIC_SHIFTED) } else { None };
    key.or_else(|| same_key(c.to_ascii_lowercase(), US, ARABIC)).unwrap_or(c)
}

fn to_us(c: char) -> char {
    same_key(c, ARABIC, US).or_else(|| same_key(c, ARABIC_SHIFTED, US_SHIFTED)).unwrap_or(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_layouts_have_the_same_keys() {
        assert_eq!(US.chars().count(), ARABIC.chars().count());
        assert_eq!(US_SHIFTED.chars().count(), ARABIC_SHIFTED.chars().count());
    }

    #[test]
    fn types_the_same_keys_in_the_other_layout() {
        assert_eq!(other_layout("lvpfh"), ["مرحبا"]);
        assert_eq!(other_layout("LVPFH"), ["مرحبأ"], "Caps Lock");
        assert_eq!(other_layout("اثممخ"), ["hello"]);
        assert_eq!(other_layout("ٌثحخقف 2026"), ["Report 2026"]);
        assert_eq!(other_layout("sghl"), ["سلام"]);
        assert_eq!(other_layout("sbl"), ["س\u{fefb}م"]);
        assert_eq!(other_layout("قهلاف"), ["right", "ribt"]);
        assert_eq!(other_layout("\u{fefb}قخصس"), ["brows"]);
        assert_eq!(other_layout("2026 - 100%"), [""; 0]);
        assert_eq!(other_layout(&"لا".repeat(100)).len(), 8, "not endless");
    }
}
