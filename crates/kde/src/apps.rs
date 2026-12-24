//! The icons of apps, found by the names that the history keeps.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

/// The desktop file of an app, if it has one.
pub fn entry(app: &str) -> Option<String> {
    folders().find_map(|folder| fs::read_to_string(folder.join(format!("{app}.desktop"))).ok())
}

/// A value of the app itself. Its actions come later in the file, with names of their own.
pub fn value<'a>(entry: &'a str, key: &str) -> Option<&'a str> {
    entry.lines().find_map(|line| line.strip_prefix(key)?.strip_prefix('=')).map(str::trim)
}

/// The user's own desktop files come first, as in the menu.
fn folders() -> impl Iterator<Item = PathBuf> {
    let data = std::env::var("XDG_DATA_DIRS").ok().filter(|folders| !folders.is_empty());
    let data = data.unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let own = std::env::home_dir().map(|home| home.join(".local/share"));
    let all: Vec<PathBuf> = own.into_iter().chain(data.split(':').map(PathBuf::from)).collect();
    all.into_iter().map(|folder| folder.join("applications"))
}

#[derive(Default)]
pub struct Icons(HashMap<String, String>);

impl Icons {
    /// Look up the apps that are new. All desktop files are read for that, but only once per app.
    pub fn learn<'a>(&mut self, apps: impl Iterator<Item = &'a str>) {
        let new: Vec<&str> = apps.filter(|app| !app.is_empty() && !self.0.contains_key(*app)).collect();
        if new.is_empty() {
            return;
        }
        let files = folders().filter_map(|folder| fs::read_dir(folder).ok()).flatten().flatten();
        let files =
            files.map(|file| file.path()).filter(|path| path.extension().is_some_and(|end| end == "desktop"));
        let entries = files.filter_map(|path| fs::read_to_string(path).ok());
        self.add(entries);
        for app in new {
            self.0.entry(app.to_string()).or_default(); // it has none, so don't look again
        }
    }

    /// The first of several with the same name counts, but one that is in the menu goes first.
    fn add(&mut self, entries: impl Iterator<Item = String>) {
        let mut hidden = Vec::new();
        for entry in entries {
            let (Some(name), Some(icon)) = (value(&entry, "Name"), value(&entry, "Icon")) else { continue };
            let known = (name.to_string(), icon.to_string());
            if value(&entry, "NoDisplay") == Some("true") {
                hidden.push(known);
            } else {
                self.0.entry(known.0).or_insert(known.1);
            }
        }
        for (name, icon) in hidden {
            self.0.entry(name).or_insert(icon);
        }
    }

    /// The name of an icon or the path of a picture. Empty if the app has none.
    pub fn get(&self, app: &str) -> &str {
        self.0.get(app).map_or("", String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_icon_is_found_by_the_name_of_the_app() {
        let mut icons = Icons::default();
        let entries = [
            "[Desktop Entry]\nName=Files\nIcon=helper\nNoDisplay=true\n",
            "[Desktop Entry]\nName=Files\nName[ar]=ملفات\nIcon=files\n\n[Desktop Action new]\nName=New\nIcon=new\n",
            "[Desktop Entry]\nName=Files\nIcon=other\n",
            "[Desktop Entry]\nName=Bare\n",
        ];
        icons.add(entries.map(String::from).into_iter());
        assert_eq!((icons.get("Files"), icons.get("New"), icons.get("Bare")), ("files", "", ""));
    }
}
