//! The global shortcut. The extension has it, and knows those of GNOME itself. Qt and GNOME write keys differently.

use vstack_app::shortcut::{ALT, Answer, CTRL, META, MODIFIERS, SHIFT, Shortcut, User, is_common, refusal};
use vstack_app::{Mailbox, News};
use zbus::block_on;

use crate::shell::{ShellProxy, shell};

/// GNOME's name, the number of X11, and that of Qt for keys that write nothing.
const NAMED: [(&str, u32, i32); 21] = [
    ("Escape", 0xff1b, 0x0100_0000),
    ("Tab", 0xff09, 0x0100_0001),
    ("BackSpace", 0xff08, 0x0100_0003),
    ("Return", 0xff0d, 0x0100_0004),
    ("KP_Enter", 0xff8d, 0x0100_0005),
    ("Insert", 0xff63, 0x0100_0006),
    ("Delete", 0xffff, 0x0100_0007),
    ("Pause", 0xff13, 0x0100_0008),
    ("Print", 0xff61, 0x0100_0009),
    ("Home", 0xff50, 0x0100_0010),
    ("End", 0xff57, 0x0100_0011),
    ("Left", 0xff51, 0x0100_0012),
    ("Up", 0xff52, 0x0100_0013),
    ("Right", 0xff53, 0x0100_0014),
    ("Down", 0xff54, 0x0100_0015),
    ("Page_Up", 0xff55, 0x0100_0016),
    ("Page_Down", 0xff56, 0x0100_0017),
    ("Caps_Lock", 0xffe5, 0x0100_0024),
    ("Num_Lock", 0xff7f, 0x0100_0025),
    ("Scroll_Lock", 0xff14, 0x0100_0026),
    ("Menu", 0xff67, 0x0100_0055),
];
/// F1, and how many come after it.
const F1: (u32, i32, u32) = (0xffbe, 0x0100_0030, 35);
const HELD: [(&str, i32, u32); 4] =
    [("<Super>", META, 1 << 6), ("<Control>", CTRL, 1 << 2), ("<Alt>", ALT, 1 << 3), ("<Shift>", SHIFT, 1)];
/// The keys of a US keyboard, from the first one on that is at each of these places.
const PLACES: [(u32, &str); 5] =
    [(10, "1234567890-="), (24, "qwertyuiop[]"), (38, "asdfghjkl;'`"), (51, "\\"), (52, "zxcvbnm,./")];

/// What the extension recorded, the way Qt writes it. The held keys are given as X11 does that.
pub fn qt_key((key, place, held): (u32, u32, u32)) -> Option<i32> {
    if key == 0 {
        return None;
    }
    let held = HELD.iter().filter(|(.., mask)| held & mask != 0).fold(0, |keys, (_, qt, _)| keys | qt);
    let named = NAMED.iter().find(|(_, number, _)| *number == key).map(|(.., qt)| *qt);
    let named = named.or_else(|| {
        let later = key.checked_sub(F1.0).filter(|later| *later < F1.2)?;
        Some(F1.1 + later as i32)
    });
    let plain = named.or_else(|| match key {
        0x20..0x7f => Some(i32::from((key as u8).to_ascii_uppercase())),
        // Another alphabet. GNOME finds the key by what it writes in the US layout.
        _ => us_key(place).map(|key| i32::from(key.to_ascii_uppercase())),
    });
    Some(held | plain?)
}

fn us_key(place: u32) -> Option<u8> {
    PLACES.iter().find_map(|(first, keys)| keys.as_bytes().get(place.checked_sub(*first)? as usize).copied())
}

/// The way GNOME writes it, or nothing if it doesn't know that key.
fn accelerator(key: i32) -> Option<String> {
    let mut text: String = HELD.iter().filter(|(_, qt, _)| key & qt != 0).map(|(name, ..)| *name).collect();
    let plain = key & !MODIFIERS;
    if let Some((name, ..)) = NAMED.iter().find(|(.., qt)| *qt == plain) {
        text += name;
    } else if (F1.1..F1.1 + F1.2 as i32).contains(&plain) {
        text += &format!("F{}", plain - F1.1 + 1);
    } else {
        let written = u32::try_from(plain).ok().and_then(char::from_u32)?.to_ascii_lowercase();
        match written {
            'a'..='z' | '0'..='9' => text.push(written),
            ' '.. => text += &format!("U{:04X}", u32::from(written)),
            _ => return None,
        }
    }
    Some(text)
}

/// The way Qt writes it, or 0.
fn parse(accelerator: &str) -> i32 {
    let (mut held, mut rest) = (0, accelerator);
    while let Some((name, after)) = rest.strip_prefix('<').and_then(|rest| rest.split_once('>')) {
        held |= match name.to_ascii_lowercase().as_str() {
            "super" | "meta" | "mod4" => META,
            "control" | "ctrl" | "primary" => CTRL,
            "alt" | "mod1" => ALT,
            "shift" => SHIFT,
            _ => return 0,
        };
        rest = after;
    }
    let mut letters = rest.chars();
    let plain = match (letters.next(), letters.next()) {
        (Some(letter), None) => letter.to_ascii_uppercase() as i32,
        _ => {
            let named = NAMED.iter().find(|(name, ..)| name.eq_ignore_ascii_case(rest)).map(|(.., qt)| *qt);
            let number = |start: char| rest.strip_prefix(start);
            let function = number('F').and_then(|number| number.parse::<i32>().ok());
            let written = number('U').and_then(|number| i32::from_str_radix(number, 16).ok());
            let space = rest.eq_ignore_ascii_case("space").then_some(0x20);
            named.or(function.map(|number| F1.1 + number - 1)).or(written).or(space).unwrap_or(0)
        }
    };
    if plain == 0 { 0 } else { held | plain }
}

/// The shortcut without a wish to change it.
pub async fn current(shell: &ShellProxy<'_>) -> Shortcut {
    let key = shell.shortcut().await.map_or(0, |keys| parse(&keys));
    Shortcut { key, asked: META | i32::from(b'V'), answer: Answer::None, users: Vec::new() }
}

pub fn ask(news: Mailbox) {
    std::thread::spawn(move || {
        if let Ok(shell) = block_on(shell()) {
            news.send(News::Shortcut(block_on(current(&shell))));
        }
    });
}

/// Use these keys from now on. If they do something else already, only with `force`.
pub fn change(key: i32, force: bool, news: Mailbox) {
    std::thread::spawn(move || {
        let answer = block_on(async {
            let shell = shell().await?;
            let (answer, users) = set(&shell, key, force).await?;
            Ok::<_, zbus::Error>(Shortcut { asked: key, answer, users, ..current(&shell).await })
        });
        news.send(News::Shortcut(answer.unwrap_or_else(|error| {
            eprintln!("vstack: the shortcut can't be changed: {error}");
            Shortcut { key: 0, asked: key, answer: Answer::Failed, users: Vec::new() }
        })));
    });
}

async fn set(shell: &ShellProxy<'_>, key: i32, force: bool) -> zbus::Result<(Answer, Vec<User>)> {
    let letter = u8::try_from(key & !MODIFIERS).unwrap_or_default();
    if let Some(answer) = refusal(key, letter) {
        return Ok((answer, Vec::new()));
    }
    if !force && is_common(key) {
        return Ok((Answer::Common, Vec::new()));
    }
    let Some(keys) = accelerator(key) else { return Ok((Answer::Failed, Vec::new())) };
    let (answer, users) = shell.set_shortcut(&keys, force).await?;
    let answer = match answer.as_str() {
        "changed" => Answer::Changed,
        "taken" => Answer::Taken,
        _ => Answer::Failed,
    };
    Ok((answer, users.into_iter().map(|(app, action)| User { app, action }).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_the_same_after_both_ways() {
        let keys = [
            (META | 'V' as i32, "<Super>v"),
            (META | SHIFT | 'V' as i32, "<Super><Shift>v"),
            (CTRL | ALT | '1' as i32, "<Control><Alt>1"),
            (META | ',' as i32, "<Super>U002C"),
            (META | ' ' as i32, "<Super>U0020"),
            (ALT | 0x0100_0033, "<Alt>F4"),
            (META | 0x0100_0006, "<Super>Insert"),
        ];
        for (key, text) in keys {
            assert_eq!((accelerator(key).as_deref(), parse(text)), (Some(text), key));
        }
        assert_eq!(parse("<Super>space"), META | ' ' as i32);
        assert_eq!((parse(""), parse("<Hyper>v"), parse("<Super>Hangul")), (0, 0, 0));
    }

    #[test]
    fn recorded_keys_are_those_of_qt() {
        assert_eq!(qt_key((0, 0, 0)), None);
        assert_eq!(qt_key((u32::from(b'v'), 55, 1 << 6)), Some(META | 'V' as i32));
        assert_eq!(qt_key((0x05d1, 55, 1 << 6 | 1)), Some(META | SHIFT | 'V' as i32), "in Arabic");
        assert_eq!(qt_key((0xffbe + 3, 70, 1 << 3)), Some(ALT | 0x0100_0033));
        assert_eq!(qt_key((0xff63, 118, 1 << 2)), Some(CTRL | 0x0100_0006));
        assert_eq!(qt_key((0x05d1, 200, 0)), None, "nobody knows that key");
    }
}
