//! The global shortcut. The system only tells whether one is free, so we keep it ourselves.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI32, Ordering};

use vstack_app::shortcut::{Answer, CTRL, META, MODIFIERS, Shortcut, User, is_common, refusal};
use vstack_app::state;

use crate::qt::{self, Wish};

/// Win+V. On macOS Control+Command+V, because Command+V pastes, and apps use it with Shift too.
const DEFAULT: i32 = if cfg!(windows) { META | 'V' as i32 } else { META | CTRL | 'V' as i32 };

pub struct Keys {
    /// 0 if there is none.
    current: AtomicI32,
    file: Option<PathBuf>,
}

impl Keys {
    pub fn new(file: Option<PathBuf>) -> Self {
        Self { current: AtomicI32::new(0), file }
    }

    /// Returns whether they were taken from the clipboard history of Windows just now.
    pub fn start(&self) -> bool {
        let saved = self.file.as_ref().and_then(|file| fs::read_to_string(file).ok());
        let saved = saved.and_then(|text| text.trim().parse().ok());
        let keys = saved.unwrap_or(DEFAULT);
        let is_free = qt::shortcut(keys, false) == Wish::Set;
        let is_set = is_free || qt::shortcut(keys, true) == Wish::Set;
        if !is_set {
            eprintln!("vstack: there is no shortcut. Pick one in Vstack's settings.");
        }
        self.current.store(if is_set { keys } else { 0 }, Ordering::Relaxed);
        let is_new = saved.is_none() && is_set;
        if is_new {
            self.save(keys);
        }
        is_new && !is_free
    }

    /// Other programs can have them until the next start.
    pub fn stop(&self) {
        qt::release_shortcut();
        self.current.store(0, Ordering::Relaxed);
    }

    fn save(&self, keys: i32) {
        if let Some(Err(error)) = self.file.as_ref().map(|file| state::write(file, &keys.to_string())) {
            eprintln!("vstack: the shortcut can't be saved: {error}");
        }
    }

    pub fn tell(&self) -> Shortcut {
        let key = self.current.load(Ordering::Relaxed);
        Shortcut { key, asked: DEFAULT, answer: Answer::None, users: Vec::new() }
    }

    pub fn change(&self, keys: i32, force: bool) -> Shortcut {
        let answer = self.set(keys, force);
        let users = if answer == Answer::Taken { users(keys) } else { Vec::new() };
        Shortcut { key: self.current.load(Ordering::Relaxed), asked: keys, answer, users }
    }

    fn set(&self, keys: i32, force: bool) -> Answer {
        // The interface gives the letters of a US layout.
        if let Some(answer) = refusal(keys, u8::try_from(keys & !MODIFIERS).unwrap_or_default()) {
            return answer;
        }
        if !force && is_common(keys) {
            return Answer::Common;
        }
        match qt::shortcut(keys, force) {
            Wish::Set => {
                self.current.store(keys, Ordering::Relaxed);
                self.save(keys);
                Answer::Changed
            }
            // The user was asked already.
            Wish::Taken if force => Answer::Failed,
            Wish::Taken => Answer::Taken,
            Wish::Failed => Answer::Failed,
        }
    }
}

/// Windows doesn't tell who has a shortcut, but this one is known.
fn users(keys: i32) -> Vec<User> {
    let is_history = cfg!(windows) && keys == DEFAULT;
    let user = || User { app: "Windows".into(), action: "Clipboard history".into() };
    is_history.then(user).into_iter().collect()
}
