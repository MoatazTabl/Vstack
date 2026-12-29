//! The global shortcut. KDE keeps it, and knows those of all other programs.

use std::thread::{self, JoinHandle};
use vstack_app::tr;

use futures_util::StreamExt;
use zbus::{Connection, proxy};

use vstack_app::shortcut::{Answer, META, MODIFIERS, SHIFT, Shortcut, User, is_common};
use vstack_app::{Mailbox, News, Picked};
use vstack_linux::session::notify;
use vstack_linux::stop::Stop;

use crate::state;

/// Meta+V, the way Qt writes it.
const DEFAULT: i32 = META | 'V' as i32;
/// What the first versions used: Meta+Shift+V, and the same keys in Arabic.
const OLD_SHORTCUTS: [i32; 2] = [META | SHIFT | 'V' as i32, META | '{' as i32];
/// Opens KDE's own clipboard history, with Meta+V unless the user changed it.
const KLIPPER: [&str; 4] =
    ["plasmashell", "show-on-mouse-pos", "plasmashell", "Show Clipboard Items at Mouse Position"];
const ACTION: [&str; 4] = ["vstack", "open", "Vstack", "Open clipboard history"];
const SHELF_ACTION: [&str; 4] = ["vstack", "shelf", "Vstack", "Open shelf"];
const IS_DEFAULT: u32 = 8;
const SET_PRESENT: u32 = 2;
/// Use these keys, not the ones that were saved.
const NO_AUTOLOADING: u32 = 4;
/// Only shortcuts with exactly these keys.
const EQUAL: (i32,) = (0,);

/// The keys of a US keyboard, what they give with Shift, and the same two for Arabic. KDE compares what a key
/// gives, so a shortcut has to be set for both or it stops working when the layout is changed.
const LAYOUTS: [[&str; 2]; 2] = [
    ["qwertyuiop[]asdfghjkl;'`zxcvbnm,./", "QWERTYUIOP{}ASDFGHJKL:\"~ZXCVBNM<>?"],
    [
        "ضصثقفغعهخحجدشسيبلاتنمكطذئءؤر\u{fefb}ىةوزظ",
        "\u{64e}\u{64b}\u{64f}\u{64c}\u{fef9}إ`÷×؛<>\u{650}\u{64d}][\u{fef7}أـ،/:\"\u{651}~\u{652}}{\u{fef5}آ',.؟",
    ],
];

type Keys = Vec<(Vec<i32>,)>;
/// The unique and the shown name of the action, the same of its program and of its context, and its keys.
type Known = (String, String, String, String, String, String, Vec<i32>, Vec<i32>);

#[proxy(
    interface = "org.kde.KGlobalAccel",
    default_service = "org.kde.kglobalaccel",
    default_path = "/kglobalaccel"
)]
trait Shortcuts {
    #[zbus(name = "doRegister")]
    fn register(&self, action: &[&str]) -> zbus::Result<()>;
    #[zbus(name = "shortcutKeys")]
    fn keys(&self, action: &[&str]) -> zbus::Result<Keys>;
    /// Everything that these keys do.
    #[zbus(name = "globalShortcutsByKey")]
    fn by_key(&self, key: &(Vec<i32>,), how: (i32,)) -> zbus::Result<Vec<Known>>;
    /// Also tells the program that the action belongs to.
    #[zbus(name = "setForeignShortcutKeys")]
    fn set_foreign_keys(&self, action: &[&str], keys: &Keys) -> zbus::Result<()>;
    /// The keys are free for others, but KDE remembers them.
    #[zbus(name = "setInactive")]
    fn set_inactive(&self, action: &[&str]) -> zbus::Result<()>;
    #[zbus(name = "setShortcutKeys")]
    fn set_keys(&self, action: &[&str], keys: &Keys, flags: u32) -> zbus::Result<Keys>;
}

#[proxy(
    interface = "org.kde.kglobalaccel.Component",
    default_service = "org.kde.kglobalaccel",
    default_path = "/component/vstack"
)]
trait Component {
    #[zbus(signal, name = "globalShortcutPressed")]
    fn pressed(&self, component: &str, action: &str, time: i64) -> zbus::Result<()>;
}

/// Tells about every press, and about the shortcut itself once it is known. Until `stop`, and once the thread from
/// `before` has ended.
pub fn watch(news: Mailbox, stop: Stop, before: Option<JoinHandle<()>>) -> JoinHandle<()> {
    thread::spawn(move || {
        // It would give away the keys that are taken here.
        if let Some(before) = before {
            let _ = before.join();
        }
        match zbus::block_on(stop.unless(run(news))) {
            Some(Ok(())) => {}
            Some(Err(error)) => eprintln!("vstack-kde: no shortcut: {error}"),
            None => {
                let released = zbus::block_on(async {
                    ShortcutsProxy::new(&Connection::session().await?).await?.set_inactive(&ACTION).await
                });
                if let Err(error) = released {
                    eprintln!("vstack-kde: the shortcut is still taken: {error}");
                }
            }
        }
    })
}

/// Tells about every press of the shelf's shortcut, until `stop`. The user can change its keys in System Settings.
pub fn watch_shelf(news: Mailbox, stop: Stop, before: Option<JoinHandle<()>>) -> JoinHandle<()> {
    thread::spawn(move || {
        if let Some(before) = before {
            let _ = before.join();
        }
        let listen = async {
            let bus = Connection::session().await?;
            let shortcuts = ShortcutsProxy::new(&bus).await?;
            let keys = sequences(vstack_app::shortcut::SHELF);
            shortcuts.register(&SHELF_ACTION).await?;
            let mut presses = ComponentProxy::new(&bus).await?.receive_pressed().await?;
            shortcuts.set_keys(&SHELF_ACTION, &keys, IS_DEFAULT).await?;
            shortcuts.set_keys(&SHELF_ACTION, &keys, SET_PRESENT).await?;
            while let Some(press) = presses.next().await {
                if press.args().is_ok_and(|args| args.action == SHELF_ACTION[1]) {
                    news.send(News::Tray(Picked::Shelf, String::new()));
                }
            }
            Ok::<_, zbus::Error>(())
        };
        match zbus::block_on(stop.unless(listen)) {
            Some(Ok(())) => {}
            Some(Err(error)) => eprintln!("vstack-kde: no shortcut for the shelf: {error}"),
            None => {
                let _ = zbus::block_on(async {
                    ShortcutsProxy::new(&Connection::session().await?)
                        .await?
                        .set_inactive(&SHELF_ACTION)
                        .await
                });
            }
        }
    })
}

/// Use these keys from now on. If they do something else already, only with `force`.
pub fn change(key: i32, force: bool, news: Mailbox) {
    thread::spawn(move || {
        let answer = zbus::block_on(async {
            let bus = Connection::session().await?;
            let shortcuts = ShortcutsProxy::new(&bus).await?;
            let (answer, users) = set(&shortcuts, key, force).await?;
            Ok::<_, zbus::Error>(Shortcut { asked: key, answer, users, ..current(&shortcuts).await? })
        });
        news.send(News::Shortcut(answer.unwrap_or_else(|error| {
            eprintln!("vstack-kde: the shortcut can't be changed: {error}");
            Shortcut { key: 0, asked: key, answer: Answer::Failed, users: Vec::new() }
        })));
    });
}

/// Tell which keys it has now. They may have been changed in System Settings.
pub fn ask(news: Mailbox) {
    thread::spawn(move || {
        let shortcut = zbus::block_on(async {
            let bus = Connection::session().await?;
            current(&ShortcutsProxy::new(&bus).await?).await
        });
        match shortcut {
            Ok(shortcut) => news.send(News::Shortcut(shortcut)),
            Err(error) => eprintln!("vstack-kde: the shortcut is not known: {error}"),
        }
    });
}

async fn run(news: Mailbox) -> zbus::Result<()> {
    let bus = Connection::session().await?;
    let shortcuts = ShortcutsProxy::new(&bus).await?;
    let keys = sequences(DEFAULT);
    shortcuts.register(&ACTION).await?;
    let mut presses = ComponentProxy::new(&bus).await?.receive_pressed().await?;
    shortcuts.set_keys(&ACTION, &keys, IS_DEFAULT).await?;
    if let Err(error) = take(&shortcuts, &keys).await {
        eprintln!("vstack-kde: Meta+V could not be taken over: {error}");
    }
    // KDE answers with the keys that count: the user may have picked others.
    let active = shortcuts.set_keys(&ACTION, &keys, SET_PRESENT).await?;
    if used(&active).is_empty() {
        eprintln!("vstack-kde: there is no shortcut. Pick one in Vstack's settings.");
    }
    news.send(News::Shortcut(current(&shortcuts).await?));
    while let Some(press) = presses.next().await {
        if press.args().is_ok_and(|args| args.action == ACTION[1]) {
            vstack_app::pressed(&news);
        }
    }
    Ok(())
}

/// Meta+V belongs to KDE's own clipboard history at first. Take it over, but only once: whoever changes
/// it back in System Settings, or picked another shortcut for Vstack before, keeps that.
async fn take(shortcuts: &ShortcutsProxy<'_>, keys: &Keys) -> zbus::Result<()> {
    if state::file("shortcut-taken").is_none_or(|file| file.exists()) {
        return Ok(());
    }
    let current = used(&shortcuts.keys(&ACTION).await?);
    if current.iter().all(|key| OLD_SHORTCUTS.contains(key)) {
        if release(shortcuts, &KLIPPER, &used(keys)).await? {
            notify(tr!(
                "Meta+V now opens Vstack instead of KDE's own clipboard history. You can change that in Vstack's settings."
            ));
        }
        shortcuts.set_keys(&ACTION, keys, SET_PRESENT | NO_AUTOLOADING).await?;
    }
    remember_choice();
    Ok(())
}

/// Meta+V isn't taken over any more.
fn remember_choice() {
    if let Some(Err(error)) = state::file("shortcut-taken").map(|file| state::write(&file, "1")) {
        eprintln!("vstack-kde: the state can't be saved: {error}");
    }
}

/// Take these keys away from an action, which keeps its others. Returns whether it had one of them.
async fn release(shortcuts: &ShortcutsProxy<'_>, action: &[&str], keys: &[i32]) -> zbus::Result<bool> {
    let before = shortcuts.keys(action).await?;
    let is_other = |(sequence,): &(Vec<i32>,)| !sequence.first().is_some_and(|key| keys.contains(key));
    let others: Keys = before.iter().filter(|sequence| is_other(sequence)).cloned().collect();
    if others.len() == before.len() {
        return Ok(false);
    }
    shortcuts.set_foreign_keys(action, &others).await?;
    Ok(true)
}

/// The shortcut without a wish to change it. If there is none, `users` tells what has Meta+V instead.
async fn current(shortcuts: &ShortcutsProxy<'_>) -> zbus::Result<Shortcut> {
    let keys = used(&shortcuts.keys(&ACTION).await?);
    // Rather what the key gives in a Latin layout.
    let key = keys.iter().copied().find(|key| key & !MODIFIERS < 0x100 && twins(*key).len() > 1);
    let key = key.or(keys.first().copied()).unwrap_or_default();
    let users = if key == 0 { users(&others(shortcuts, DEFAULT).await?) } else { Vec::new() };
    Ok(Shortcut { key, asked: DEFAULT, answer: Answer::None, users })
}

async fn set(shortcuts: &ShortcutsProxy<'_>, key: i32, force: bool) -> zbus::Result<(Answer, Vec<User>)> {
    if let Some(answer) = refusal(key) {
        return Ok((answer, Vec::new()));
    }
    let known = others(shortcuts, key).await?;
    if !force {
        if !known.is_empty() {
            return Ok((Answer::Taken, users(&known)));
        }
        if is_common(key) {
            return Ok((Answer::Common, Vec::new()));
        }
    }
    for (action, action_shown, app, app_shown, ..) in &known {
        release(shortcuts, &[app, action, app_shown, action_shown], &[key]).await?;
    }
    // The same key in the other layout is only a help, so it never takes anything away.
    let mut keys = vec![key];
    for twin in twins(key) {
        if !keys.contains(&twin) && others(shortcuts, twin).await?.is_empty() {
            keys.push(twin);
        }
    }
    let keys = keys.into_iter().map(sequence).collect();
    let active = shortcuts.set_keys(&ACTION, &keys, SET_PRESENT | NO_AUTOLOADING).await?;
    if !used(&active).contains(&key) {
        return Ok((Answer::Failed, Vec::new()));
    }
    remember_choice();
    Ok((Answer::Changed, Vec::new()))
}

/// What else these keys do.
async fn others(shortcuts: &ShortcutsProxy<'_>, key: i32) -> zbus::Result<Vec<Known>> {
    let mut known = shortcuts.by_key(&sequence(key), EQUAL).await?;
    known.retain(|(_, _, app, ..)| app != ACTION[0]);
    Ok(known)
}

fn users(known: &[Known]) -> Vec<User> {
    let users = known.iter().map(|(_, action, _, app, ..)| User { app: app.clone(), action: action.clone() });
    users.collect()
}

/// The key may be one of any layout that we know.
fn refusal(key: i32) -> Option<Answer> {
    let letter = twins(key & !MODIFIERS).first().and_then(|&twin| u8::try_from(twin).ok());
    vstack_app::shortcut::refusal(key, letter.unwrap_or_default())
}

/// What the same keys give in every layout we know, the US one first. Nothing if we don't know them.
fn twins(key: i32) -> Vec<i32> {
    let (modifiers, plain) = (key & MODIFIERS, key & !MODIFIERS);
    let Some(plain) = u32::try_from(plain).ok().and_then(char::from_u32) else { return Vec::new() };
    let place = |row: &str| row.chars().position(|c| c == plain || c.to_ascii_uppercase() == plain);
    let mut rows = LAYOUTS.iter().flat_map(|rows| rows.iter().enumerate());
    let found = rows.find_map(|(row, keys)| Some((row == 1, place(keys)?)));
    let Some((is_shifted, place)) = found else { return Vec::new() };
    let is_shifted = is_shifted || modifiers & SHIFT != 0;
    let twin = |rows: &[&str; 2]| {
        let c = rows[usize::from(is_shifted)].chars().nth(place)?.to_ascii_uppercase();
        // KDE leaves Shift out if it only leads to another sign, but not with letters.
        let is_letter = c.is_alphabetic() && !('\u{64b}'..='\u{652}').contains(&c);
        let shift = if is_shifted && is_letter { SHIFT } else { 0 };
        Some(c as i32 | modifiers & !SHIFT | shift)
    };
    LAYOUTS.iter().filter_map(twin).collect()
}

/// A shortcut in every layout.
fn sequences(key: i32) -> Keys {
    twins(key).into_iter().map(sequence).collect()
}

/// Up to four keys, one after another. We only use one.
fn sequence(key: i32) -> (Vec<i32>,) {
    (vec![key, 0, 0, 0],)
}

/// The first key of each shortcut that is set.
fn used(keys: &Keys) -> Vec<i32> {
    keys.iter().filter_map(|(keys,)| keys.first().copied()).filter(|&key| key != 0).collect()
}

#[cfg(test)]
mod tests {
    use vstack_app::shortcut::{ALT, CTRL};

    use super::*;

    #[test]
    fn a_shortcut_works_in_both_layouts() {
        for rows in LAYOUTS.as_flattened() {
            assert_eq!(rows.chars().count(), 34, "{rows}");
        }
        let meta = |c: char| META | c as i32;
        assert_eq!(twins(DEFAULT), [meta('V'), meta('ر')]);
        assert_eq!(twins(meta('ر')), [meta('V'), meta('ر')], "picked while Arabic is active");
        assert_eq!(twins(meta('V') | SHIFT), OLD_SHORTCUTS);
        assert_eq!(twins(meta('H') | SHIFT), [meta('H') | SHIFT, meta('أ') | SHIFT]);
        assert_eq!(twins(meta('Q') | SHIFT), [meta('Q') | SHIFT, meta('\u{64e}')]);
        assert_eq!(twins(meta('?')), [meta('?'), meta('؟')]);
        assert!(twins(META | 0x0100_0033).is_empty(), "F4 is the same everywhere");
        assert!(twins(meta('1')).is_empty());
    }

    #[test]
    fn keys_that_would_break_something_are_refused() {
        let refused = |key| refusal(key).map(|answer| format!("{answer:?}")).unwrap_or_default();
        assert_eq!(refused(CTRL | 'V' as i32), "Needed");
        assert_eq!(refused(CTRL | SHIFT | 'V' as i32), "Needed");
        assert_eq!(refused(CTRL | 'ر' as i32), "Needed", "Ctrl+V in Arabic");
        assert_eq!(refused(SHIFT | 'V' as i32), "Typed");
        assert_eq!(refused(0x0100_0004), "Typed", "Enter");
        for free in [DEFAULT, CTRL | ALT | 'V' as i32, ALT | 'C' as i32, 0x0100_0033, CTRL | 'B' as i32] {
            assert_eq!(refused(free), "", "{free:x}");
        }
        assert!(is_common(CTRL | 'B' as i32) && !is_common(CTRL | ALT | 'B' as i32) && !is_common(DEFAULT));
    }
}
