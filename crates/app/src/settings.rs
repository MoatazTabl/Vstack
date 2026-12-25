//! What the user picked in the settings window, except for the limits: those are the daemon's.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::modules::Modules;
use crate::{App, state};

/// The colours of all windows.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// Light or dark, whichever the system has.
    #[default]
    System,
    Light,
    Dark,
}

/// What to do about new versions, where Vstack updates itself.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Updates {
    #[default]
    Install,
    Tell,
    Off,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    pub animations: bool,
    /// Show a drop beside the pointer when something is copied.
    pub drop: bool,
    pub updates: Updates,
    /// Copies from these apps are never saved.
    pub excluded: Vec<App>,
    pub modules: Modules,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            animations: true,
            drop: true,
            updates: Updates::Install,
            excluded: Vec::new(),
            modules: Modules::default(),
        }
    }
}

impl Settings {
    /// The usual ones if there is no file, or if it can't be read.
    pub fn read(file: Option<&Path>) -> Self {
        let Some(Ok(text)) = file.map(fs::read_to_string) else { return Self::default() };
        serde_json::from_str(&text).unwrap_or_else(|error| {
            eprintln!("vstack: the settings can't be read: {error}");
            Self::default()
        })
    }

    /// Start or stop ignoring what is copied in an app.
    pub fn exclude(&mut self, app: App, exclude: bool) {
        self.excluded.retain(|other| other.id != app.id);
        if exclude {
            self.excluded.push(app);
            self.excluded.sort_by_cached_key(|app| app.name.to_lowercase());
        }
    }

    pub fn excluded_ids(&self) -> Vec<String> {
        self.excluded.iter().map(|app| app.id.clone()).collect()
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
        let mut changed =
            Settings { theme: Theme::Light, drop: false, updates: Updates::Tell, ..Settings::default() };
        let app = |id: &str, name: &str| App { id: id.into(), name: name.into(), ..App::default() };
        changed.exclude(app("no.such.B", "b"), true);
        changed.exclude(app("no.such.A", "A"), true);
        changed.exclude(app("no.such.B", "b"), true);
        assert_eq!(changed.excluded, [app("no.such.A", "A"), app("no.such.B", "b")]);
        assert_eq!(changed.excluded_ids(), ["no.such.A", "no.such.B"]);
        changed.write(file).unwrap();
        assert_eq!(Settings::read(file), changed);
        fs::write(file.unwrap(), r#"{"animations": false, "later": 1}"#).unwrap();
        assert_eq!(Settings::read(file), Settings { animations: false, ..Settings::default() });
        assert!(Settings::read(file).modules.clipboard, "it was always on before there were modules");
        fs::write(file.unwrap(), r#"{"modules": {"clipboard": false}}"#).unwrap();
        assert!(!Settings::read(file).modules.clipboard);
        fs::write(file.unwrap(), "{").unwrap();
        assert_eq!(Settings::read(file), Settings::default());
        fs::remove_dir_all(folder).unwrap();
    }
}
