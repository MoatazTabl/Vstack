//! Letters without their accents, so that "ecole" finds "école".

use std::collections::HashMap;
use std::sync::LazyLock;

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

static ACCENTS: LazyLock<HashMap<char, char>> =
    LazyLock::new(|| PLAIN.iter().flat_map(|&(plain, all)| all.chars().map(move |c| (c, plain))).collect());

/// Everything in the table is one of these, and most text has nothing of it but ASCII and Arabic.
pub(crate) fn may_have_accent(c: char) -> bool {
    matches!(c, '\0' | '\u{b5}'..='\u{3ff}' | '\u{1e00}'..='\u{1fff}')
}

/// A folded letter without its accent. None if it is only an accent.
pub(crate) fn plain_char(c: char) -> Option<char> {
    let plain = if may_have_accent(c) { *ACCENTS.get(&c).unwrap_or(&c) } else { c };
    (plain != '\0').then_some(plain)
}

/// The same for a text. None if it has none.
pub(crate) fn plain(folded: &str) -> Option<String> {
    // The first bytes of everything that may have one. Many at once, because that is quicker than stopping early.
    let is_first = |byte: u8| matches!(byte, 0 | 0xc2..=0xcf | 0xe1);
    let may_have = |bytes: &[u8]| bytes.iter().fold(false, |any, &byte| any | is_first(byte));
    if !folded.as_bytes().chunks(256).any(may_have) {
        return None;
    }
    let has_accent = folded.chars().any(|c| plain_char(c) != Some(c));
    has_accent.then(|| folded.chars().filter_map(plain_char).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_every_letter_of_the_table() {
        assert!(ACCENTS.keys().all(|&c| may_have_accent(c)));
        assert_eq!(plain("école việt"), Some("ecole viet".into()));
        assert_eq!(plain("ecole مرحبا"), None);
        for c in ('\0'..=char::MAX).filter(|&c| plain_char(c) != Some(c)) {
            assert!(plain(&format!("{}{c}", "a".repeat(300))).is_some(), "{c:?} is not overlooked");
        }
    }
}
