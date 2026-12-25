//! Clipboard history: storage, dedupe and search. No OS, UI or D-Bus code.

mod accents;
mod damage;
mod days;
mod excerpt;
mod large;
mod layout;
mod memory;
mod search;
mod secret;
mod store;
mod words;

pub use damage::{is_damage, set_aside};
pub use rusqlite::Error;
pub use secret::{holds_key, is_like_password, is_password_app};
pub use store::{Added, CODE_SECONDS, Limits, Mark, Origin, SECRET_SECONDS, Store, VERSION, is_newer};
pub use vstack_kind::{Kind, Rank, Tab, fold, is_code};

pub type Result<T> = std::result::Result<T, Error>;

/// One copy. `formats` holds the original bytes of each MIME type, never changed.
/// `text` is for display and search only.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: String,
    pub text: String,
    pub pinned: bool,
    pub formats: Vec<(String, Vec<u8>)>,
    /// The MIME type and size of what is too large for that. See [`Store::open_large`].
    pub large: Vec<(String, u64)>,
}

/// A search result, without the copied bytes. Fetch those with [`Store::get`].
#[derive(Clone, Debug, PartialEq)]
pub struct Match {
    pub id: String,
    /// The start of the text, or the lines from the match on if that is further down.
    pub preview: String,
    /// What matched in the preview: the first character and the one after the last, in order.
    pub marks: Vec<(u32, u32)>,
    pub pinned: bool,
    pub mimes: Vec<String>,
    /// The name of its [`Kind`].
    pub kind: String,
    pub rank: Rank,
}
