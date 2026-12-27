//! The apps that copies come from. The history only has their names, so where they are is remembered here, for
//! their icons.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use serde::Deserialize;
use vstack_app::{App, lock, state};

use crate::qt;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Program {
    pub id: String,
    pub name: String,
    pub file: String,
}

pub struct Programs {
    file: Option<PathBuf>,
    /// By the names of the apps.
    places: Mutex<BTreeMap<String, String>>,
}

pub fn open() -> Vec<Program> {
    serde_json::from_slice(&qt::programs()).unwrap_or_default()
}

impl Programs {
    pub fn read(file: Option<PathBuf>) -> Self {
        let text = file.as_ref().and_then(|file| fs::read_to_string(file).ok()).unwrap_or_default();
        Self { file, places: Mutex::new(serde_json::from_str(&text).unwrap_or_default()) }
    }

    pub fn remember(&self, program: &Program) {
        let mut places = lock(&self.places);
        if program.file.is_empty() || places.get(&program.name) == Some(&program.file) {
            return;
        }
        places.insert(program.name.clone(), program.file.clone());
        let text = serde_json::to_string(&*places).unwrap_or_default();
        if let Some(Err(error)) = self.file.as_ref().map(|file| state::write(file, &text)) {
            eprintln!("vstack: the state can't be saved: {error}");
        }
    }

    pub fn icons(&self, names: &[&str]) -> Vec<String> {
        let places = lock(&self.places);
        names.iter().map(|name| places.get(*name).cloned().unwrap_or_default()).collect()
    }
}

/// Running apps take precedence over shortcuts and bundles with the same id.
pub fn list(running: &[String]) -> Vec<App> {
    let installed = serde_json::from_slice(&qt::installed()).unwrap_or_default();
    pick(open(), installed, running)
}

fn pick(open: Vec<Program>, installed: Vec<Program>, running: &[String]) -> Vec<App> {
    let mut apps = BTreeMap::new();
    for Program { id, name, file } in open.into_iter().chain(installed) {
        if id.is_empty() || apps.contains_key(&id) {
            continue;
        }
        let open = running.contains(&id);
        let name = if name.is_empty() { id.clone() } else { name };
        apps.insert(id.clone(), App { id, name, icon: file, open });
    }
    let mut apps: Vec<_> = apps.into_values().collect();
    apps.sort_by_cached_key(|app| (!app.open, app.name.to_lowercase()));
    apps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn running_apps_come_first_and_replace_duplicate_shortcuts() {
        let program = |id: &str, name: &str| Program { id: id.into(), name: name.into(), file: id.into() };
        let open = vec![program("z", "Zed"), program("portable", "Portable")];
        let installed = vec![program("a", "Alpha"), program("z", "Shortcut"), program("a", "Other")];
        let apps = pick(open, installed, &["z".into(), "portable".into()]);
        let shown: Vec<_> = apps.iter().map(|app| (app.name.as_str(), app.open)).collect();
        assert_eq!(shown, [("Portable", true), ("Zed", true), ("Alpha", false)]);
    }
}
