//! What the daemon and its clients say to each other.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use zbus::Type;

/// Also the D-Bus name.
pub const APP_ID: &str = "io.github.MoatazTabl.Vstack";
pub const OBJECT_PATH: &str = "/io/github/MoatazTabl/Vstack";

/// How long a client offers to undo a delete.
pub const UNDO: Duration = Duration::from_secs(10);

/// `(ssba(say))`
#[derive(Clone, Debug, Deserialize, Serialize, Type)]
pub struct Item {
    pub id: String,
    pub text: String,
    pub pinned: bool,
    /// MIME type and original bytes.
    pub formats: Vec<(String, Vec<u8>)>,
}

/// `(ssa(uu)bas)`
#[derive(Debug, Deserialize, Serialize, Type)]
pub struct Match {
    pub id: String,
    /// The start of the text, or the lines from the match on if that is further down.
    pub preview: String,
    /// What matched in the preview: the first character and the one after the last, in order.
    pub marks: Vec<(u32, u32)>,
    pub pinned: bool,
    pub mimes: Vec<String>,
}
