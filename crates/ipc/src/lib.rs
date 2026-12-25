//! What the daemon and its clients say to each other.

use std::time::Duration;

use serde::{Deserialize, Serialize};
#[cfg(feature = "dbus")]
use zbus::Type;

/// Also the D-Bus name.
pub const APP_ID: &str = "io.github.MoatazTabl.Vstack";
pub const OBJECT_PATH: &str = "/io/github/MoatazTabl/Vstack";

/// Which build this is. The daemon and its clients come from the same one, unless one of them is still running
/// from before an update.
pub const BUILD: &str = match option_env!("VSTACK_BUILD") {
    Some(build) => build,
    None => env!("CARGO_PKG_VERSION"),
};

/// What the user hears if a later version made the history. The daemon answers everything with it then.
pub const NEWER: &str = "This history was made by a newer Vstack. Update Vstack to open it.";

/// How long a client offers to undo a delete.
pub const UNDO: Duration = Duration::from_secs(10);

/// Contents over this are passed as files, and not kept in memory.
pub const LARGE: usize = 64 * 1024;
/// Per item, everything together.
pub const MAX_BYTES: u64 = 50_000_000;

/// `(ssba(say)a(st))`
#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "dbus", derive(Type))]
pub struct Item {
    pub id: String,
    pub text: String,
    pub pinned: bool,
    /// MIME type and original bytes.
    pub formats: Vec<(String, Vec<u8>)>,
    /// MIME type and size of the contents over `LARGE`. `OpenLarge` returns them.
    pub large: Vec<(String, u64)>,
}

/// `(ssa(uu)bas)`
#[derive(Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "dbus", derive(Type))]
pub struct Match {
    pub id: String,
    /// The start of the text, or the lines from the match on if that is further down.
    pub preview: String,
    /// What matched in the preview: the first character and the one after the last, in order.
    pub marks: Vec<(u32, u32)>,
    pub pinned: bool,
    pub mimes: Vec<String>,
}
