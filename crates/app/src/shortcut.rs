//! What the interface is told about the global shortcut.

use serde::Serialize;

pub const SHIFT: i32 = 0x0200_0000;
/// The command key on macOS.
pub const CTRL: i32 = 0x0400_0000;
pub const ALT: i32 = 0x0800_0000;
/// The Windows key, and on macOS the control key.
pub const META: i32 = 0x1000_0000;
pub const MODIFIERS: i32 = SHIFT | CTRL | ALT | META;

/// Opens the shelf: Meta+Shift+X, and on macOS Control+Command+X.
pub const SHELF: i32 = META | if cfg!(target_os = "macos") { CTRL } else { SHIFT } | 'X' as i32;

/// Keys that would break something can't be used at all. `letter` is what the key gives in a US layout.
pub fn refusal(key: i32, letter: u8) -> Option<Answer> {
    let (modifiers, plain) = (key & MODIFIERS, key & !MODIFIERS);
    if modifiers & !SHIFT == CTRL && matches!(letter, b'V' | b'C' | b'X') {
        return Some(Answer::Needed);
    }
    // Qt's numbers for keys without a character are above this.
    (modifiers & !SHIFT == 0 && plain < 0x0100_0030).then_some(Answer::Typed)
}

/// Ctrl with one more key is what apps use themselves.
pub fn is_common(key: i32) -> bool {
    key & MODIFIERS & !SHIFT == CTRL && key & !MODIFIERS < 0x0100_0000
}

#[derive(Debug, Serialize)]
pub struct Shortcut {
    /// The keys that open Vstack, the way Qt writes them, or 0 if there are none.
    pub key: i32,
    /// The keys that the answer is about.
    pub asked: i32,
    pub answer: Answer,
    /// What they do already.
    pub users: Vec<User>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Answer {
    /// Nothing was asked.
    None,
    Changed,
    /// They do something else. The user can still decide to have them.
    Taken,
    /// Apps use them for something of their own, which would stop working.
    Common,
    /// Vstack needs them to paste.
    Needed,
    /// They are typed in texts.
    Typed,
    /// The system said no.
    Failed,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct User {
    pub app: String,
    pub action: String,
}
