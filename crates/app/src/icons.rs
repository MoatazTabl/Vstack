//! The icons of apps, looked up once.

use std::collections::HashMap;

use crate::system;

/// By the name of the app.
#[derive(Default)]
pub struct Icons(HashMap<String, String>);

impl Icons {
    /// Look up those that are new.
    pub fn learn(&mut self, apps: Vec<String>) {
        let mut new: Vec<&str> = apps.iter().map(String::as_str).collect();
        new.retain(|app| !app.is_empty() && !self.0.contains_key(*app));
        new.sort_unstable();
        new.dedup();
        if !new.is_empty() {
            let icons = system().icons(&new);
            self.0.extend(new.into_iter().map(String::from).zip(icons));
        }
    }

    /// Empty if there is none.
    pub fn get(&self, app: &str) -> &str {
        self.0.get(app).map_or("", String::as_str)
    }
}
