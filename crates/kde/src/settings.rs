//! What the user picked in the settings window, except for the limits: those are the daemon's.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::state;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Settings {
    pub animations: bool,
    /// Show a drop beside the pointer when something is copied.
    pub drop: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { animations: true, drop: true }
    }
}

pub fn file() -> Option<PathBuf> {
    Some(state::config()?.join("vstack/settings.json"))
}

impl Settings {
    /// The usual ones if there is no file, or if it can't be read.
    pub fn read(file: Option<&Path>) -> Self {
        let Some(Ok(text)) = file.map(fs::read_to_string) else { return Self::default() };
        serde_json::from_str(&text).unwrap_or_else(|error| {
            eprintln!("vstack-kde: the settings can't be read: {error}");
            Self::default()
        })
    }

    pub fn write(&self, file: Option<&Path>) -> std::io::Result<()> {
        let Some(file) = file else { return Ok(()) };
        state::write(file, &serde_json::to_string_pretty(self)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_are_read_back() {
        let folder = std::env::temp_dir().join(format!("vstack-settings-{}", std::process::id()));
        let file = Some(folder.join("settings.json"));
        let file = file.as_deref();
        assert_eq!(Settings::read(file), Settings::default());
        let changed = Settings { drop: false, ..Settings::default() };
        changed.write(file).unwrap();
        assert_eq!(Settings::read(file), changed);
        fs::write(file.unwrap(), r#"{"animations": false, "later": 1}"#).unwrap();
        assert_eq!(Settings::read(file), Settings { animations: false, drop: true });
        fs::write(file.unwrap(), "{").unwrap();
        assert_eq!(Settings::read(file), Settings::default());
        fs::remove_dir_all(folder).unwrap();
    }
}
