//! The installed apps, and their icons.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;

use vstack_app::App;
use vstack_ipc::APP_ID;

/// What the windows of these apps may say that they belong to, in small letters.
pub fn windows_of(apps: &[String]) -> HashSet<String> {
    apps.iter().flat_map(|id| ids_of(id, entry(id).as_deref().unwrap_or_default())).collect()
}

fn ids_of(id: &str, entry: &str) -> Vec<String> {
    let class = value(entry, "StartupWMClass").filter(|class| !class.is_empty());
    [Some(id), class].into_iter().flatten().map(str::to_lowercase).collect()
}

/// All apps in the menu, and those that have a window: they come first.
pub fn list(running: &[String]) -> Vec<App> {
    let files = folders().filter_map(|folder| fs::read_dir(folder).ok()).flatten().flatten();
    let files = files.filter_map(|file| {
        let path = file.path();
        let id = path.file_name()?.to_str()?.strip_suffix(".desktop")?.to_string();
        Some((id, fs::read_to_string(path).ok()?))
    });
    pick(files, running)
}

fn pick(entries: impl Iterator<Item = (String, String)>, running: &[String]) -> Vec<App> {
    let (mut seen, mut apps) = (HashSet::new(), Vec::new());
    let mut left: Vec<&String> = running.iter().filter(|id| !id.is_empty() && *id != APP_ID).collect();
    for (id, entry) in entries {
        if !seen.insert(id.clone()) {
            continue; // the user's own file replaces that of the system
        }
        let ids = ids_of(&id, &entry);
        let open = left.iter().any(|window| ids.contains(&window.to_lowercase()));
        let is = |key| value(&entry, key) == Some("true");
        if value(&entry, "Type") != Some("Application") || is("Hidden") || is("NoDisplay") && !open {
            continue;
        }
        left.retain(|window| !ids.contains(&window.to_lowercase()));
        let get = |key| value(&entry, key).unwrap_or_default().to_string();
        let name = Some(get("Name")).filter(|name| !name.is_empty()).unwrap_or_else(|| id.clone());
        apps.push(App { icon: get("Icon"), id, name, open });
    }
    let unknown: HashSet<&String> = left.into_iter().collect();
    apps.extend(unknown.into_iter().map(|id| App {
        id: id.clone(),
        name: id.clone(),
        icon: String::new(),
        open: true,
    }));
    apps.sort_by_cached_key(|app| (!app.open, app.name.to_lowercase(), app.id.clone()));
    apps
}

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

/// The name of an icon or the path of a picture for each app, by the names of the apps. Empty if one has none.
/// Reads all desktop files.
pub fn icons(names: &[&str]) -> Vec<String> {
    let files = folders().filter_map(|folder| fs::read_dir(folder).ok()).flatten().flatten();
    let files =
        files.map(|file| file.path()).filter(|path| path.extension().is_some_and(|end| end == "desktop"));
    let known = icons_in(files.filter_map(|path| fs::read_to_string(path).ok()));
    names.iter().map(|name| known.get(*name).cloned().unwrap_or_default()).collect()
}

/// The first of several with the same name counts, but one that is in the menu goes first.
fn icons_in(entries: impl Iterator<Item = String>) -> HashMap<String, String> {
    let (mut icons, mut hidden) = (HashMap::new(), Vec::new());
    for entry in entries {
        let (Some(name), Some(icon)) = (value(&entry, "Name"), value(&entry, "Icon")) else { continue };
        let known = (name.to_string(), icon.to_string());
        if value(&entry, "NoDisplay") == Some("true") {
            hidden.push(known);
        } else {
            icons.entry(known.0).or_insert(known.1);
        }
    }
    for (name, icon) in hidden {
        icons.entry(name).or_insert(icon);
    }
    icons
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_apps_come_first() {
        let entries = [
            ("b", "[Desktop Entry]\nType=Application\nName=Beta\nIcon=beta\n"),
            ("a", "[Desktop Entry]\nType=Application\nName=alpha\n"),
            ("a", "[Desktop Entry]\nType=Application\nName=Replaced\n"),
            ("code", "[Desktop Entry]\nType=Application\nName=Code\nStartupWMClass=Code - OSS\n"),
            ("helper", "[Desktop Entry]\nType=Application\nName=Helper\nNoDisplay=true\n"),
            ("page", "[Desktop Entry]\nType=Link\nName=Page\n"),
        ];
        let entries = entries.map(|(id, entry)| (id.to_string(), entry.to_string()));
        let running = ["code - oss", "unknown", "unknown", "", APP_ID].map(String::from);
        let apps = pick(entries.into_iter(), &running);
        let shown: Vec<_> = apps.iter().map(|app| (app.id.as_str(), app.name.as_str(), app.open)).collect();
        let expected = [
            ("code", "Code", true),
            ("unknown", "unknown", true),
            ("a", "alpha", false),
            ("b", "Beta", false),
        ];
        assert_eq!(shown, expected);
        assert_eq!(ids_of("code", "StartupWMClass=Code - OSS"), ["code", "code - oss"]);
    }

    #[test]
    fn an_icon_is_found_by_the_name_of_the_app() {
        let entries = [
            "[Desktop Entry]\nName=Files\nIcon=helper\nNoDisplay=true\n",
            "[Desktop Entry]\nName=Files\nName[ar]=ملفات\nIcon=files\n\n[Desktop Action new]\nName=New\nIcon=new\n",
            "[Desktop Entry]\nName=Files\nIcon=other\n",
            "[Desktop Entry]\nName=Bare\n",
        ];
        let icons = icons_in(entries.map(String::from).into_iter());
        assert_eq!(icons, HashMap::from([("Files".into(), "files".into())]));
    }
}
