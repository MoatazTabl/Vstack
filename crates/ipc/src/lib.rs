//! What the daemon and its clients say to each other.

use serde::{Deserialize, Serialize};
use zbus::Type;

/// Also the D-Bus name.
pub const APP_ID: &str = "io.github.MoatazTabl.Vstack";
pub const OBJECT_PATH: &str = "/io/github/MoatazTabl/Vstack";

/// `(ssba(say))`
#[derive(Clone, Debug, Deserialize, Serialize, Type)]
pub struct Item {
    pub id: String,
    pub text: String,
    pub pinned: bool,
    /// MIME type and original bytes.
    pub formats: Vec<(String, Vec<u8>)>,
}

/// `(ssbas)`
#[derive(Debug, Deserialize, Serialize, Type)]
pub struct Match {
    pub id: String,
    pub preview: String,
    pub pinned: bool,
    pub mimes: Vec<String>,
}
