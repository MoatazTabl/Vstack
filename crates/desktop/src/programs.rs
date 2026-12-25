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

/// Those with a window. Others can be excluded once they run.
pub fn list(running: &[String]) -> Vec<App> {
    let mut programs = open();
    programs.retain(|program| running.contains(&program.id));
    programs.sort_by_key(|program| program.name.to_lowercase());
    let app = |Program { id, name, file }| App { id, name, icon: file, open: true };
    programs.into_iter().map(app).collect()
}
