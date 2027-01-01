//! What the user picked in the settings window, except for the limits: those are the daemon's.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use vstack_logic::usage::Limits;
use vstack_logic::words;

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

/// The language of all texts.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    /// The one of the system, or English if there are no texts in that.
    #[default]
    System,
    English,
    Arabic,
}

impl Language {
    /// Use it from now on.
    pub fn speak(self) {
        words::use_arabic(match self {
            Self::System => crate::ui::system_is_arabic(),
            Self::English => false,
            Self::Arabic => true,
        });
    }
}

/// How much of what is behind the panels can be seen, where the system can blur that.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Glass {
    Clear,
    #[default]
    Normal,
    Solid,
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
    pub language: Language,
    pub theme: Theme,
    /// The colours: the name of a pack in `ui/packs.mjs`, or `own:` and the name of a file of the user.
    pub pack: String,
    pub glass: Glass,
    /// The look of all windows: the name of one in `ui/designs.mjs`.
    pub design: String,
    /// The name of the screen for the popup. Empty for the one with the mouse, which is also used if it isn't there.
    pub screen: String,
    pub animations: bool,
    /// Show a drop beside the pointer when something is copied.
    pub drop: bool,
    /// But not while a game or a video fills the screen.
    pub quiet: bool,
    pub updates: Updates,
    /// Copies from these apps are never saved.
    pub excluded: Vec<App>,
    pub modules: Modules,
    /// How the shelf can be opened: by its shortcut and by a drag to the edge of the screen.
    pub shelf_keys: bool,
    pub shelf_edge: bool,
    /// Whether what was dragged out leaves the shelf.
    pub shelf_tidy: bool,
    /// Whether other devices can always ask to send something, and how this computer is called there. Its own name
    /// if that is empty.
    pub share_always: bool,
    pub share_name: String,
    /// Where files go that come from others. Into the downloads if this is empty.
    pub share_folder: String,
    /// The device that got something last.
    pub share_last: String,
    pub resource_history: bool,
    /// When to warn about the use of the network.
    pub limits: Limits,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: Language::System,
            theme: Theme::System,
            pack: "vstack".into(),
            glass: Glass::Normal,
            design: "vstack".into(),
            screen: String::new(),
            animations: true,
            drop: true,
            quiet: true,
            updates: Updates::Install,
            excluded: Vec::new(),
            modules: Modules::default(),
            shelf_keys: true,
            shelf_edge: true,
            shelf_tidy: true,
            share_always: true,
            share_name: String::new(),
            share_folder: String::new(),
            share_last: String::new(),
            resource_history: false,
            limits: Limits::default(),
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

/// The packs of colours that the user made: every `themes/*.json` beside the settings, by name.
/// The interface checks what is in them.
pub fn own_packs(settings: Option<&Path>) -> Vec<Value> {
    const MOST: usize = 50;
    let folder = settings.and_then(Path::parent).map(|folder| folder.join("themes"));
    let Some(Ok(files)) = folder.map(fs::read_dir) else { return Vec::new() };
    let mut files: Vec<_> = files.flatten().map(|file| file.path()).collect();
    files.retain(|file| file.extension().is_some_and(|end| end == "json"));
    files.sort();
    let read = |file: &Path| {
        let name = file.file_stem()?.to_str()?;
        // One is less than a kilobyte. Anything large, or that isn't a file, is something else.
        if !fs::metadata(file).is_ok_and(|about| about.is_file() && about.len() < 100_000) {
            return None;
        }
        let pack: Value = serde_json::from_str(&fs::read_to_string(file).ok()?)
            .inspect_err(|error| eprintln!("vstack: the theme {name} can't be read: {error}"))
            .ok()?;
        Some(json!({"id": format!("own:{name}"), "pack": pack}))
    };
    files.iter().take(MOST).filter_map(|file| read(file)).collect()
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
        let mut changed = Settings {
            theme: Theme::Light,
            pack: "nord".into(),
            language: Language::Arabic,
            glass: Glass::Clear,
            design: "retro".into(),
            screen: "HDMI-A-1".into(),
            quiet: false,
            drop: false,
            updates: Updates::Tell,
            ..Settings::default()
        };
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
        assert!(own_packs(file).is_empty());
        let themes = folder.join("themes");
        fs::create_dir(&themes).unwrap();
        fs::write(themes.join("b.json"), r##"{"name": "B", "dark": {"glass": "#000000"}}"##).unwrap();
        fs::write(themes.join("a.json"), "{}").unwrap();
        fs::write(themes.join("broken.json"), "{").unwrap();
        fs::write(themes.join("notes.txt"), "{}").unwrap();
        fs::create_dir(themes.join("folder.json")).unwrap();
        let ids: Vec<_> = own_packs(file).iter().map(|pack| pack["id"].clone()).collect();
        assert_eq!(ids, ["own:a", "own:b"]);
        fs::remove_dir_all(folder).unwrap();
    }
}
