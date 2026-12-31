//! Where the shelf is saved. What it holds and how it looks is in `vstack_logic::shelf`.

use std::fs::{self, DirBuilder, File};
use std::io;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use vstack_logic::shelf::{Held, Kind, Shelf};

use crate::settings::Settings;
use crate::{state, system};

pub struct Saved {
    pub shelf: Shelf,
}

impl Saved {
    /// What was on it last time. Images that were taken off it then are deleted now.
    pub fn open() -> Self {
        let text = system().folders().state("shelf.json").and_then(|file| fs::read_to_string(file).ok());
        let text = text.unwrap_or_default();
        let mut shelf = Shelf::read(&text);
        // With a file that can't be read, its images have to stay.
        if !text.is_empty() && shelf.write().is_empty() {
            return Self { shelf };
        }
        shelf.expire(now().as_secs());
        let held: Vec<PathBuf> = shelf.paths().map(PathBuf::from).collect();
        for entry in images().and_then(|folder| fs::read_dir(folder).ok()).into_iter().flatten().flatten() {
            if !held.contains(&entry.path()) {
                let _ = fs::remove_file(entry.path());
            }
        }
        Self { shelf }
    }

    pub fn save(&self) {
        let Some(file) = system().folders().state("shelf.json") else { return };
        if let Err(error) = state::write(&file, &self.shelf.write()) {
            eprintln!("vstack: the shelf can't be saved: {error}");
        }
    }

    /// Another app took these, so they leave the shelf. Tells whether it is empty then.
    pub fn leave(&mut self, ids: &[u64]) -> bool {
        let own = images().map(|folder| folder.to_string_lossy().replace('\\', "/") + "/");
        let is_own = |path: &str| own.as_ref().is_some_and(|folder| path.starts_with(folder));
        let held = ids.iter().filter_map(|&id| self.shelf.get(id)).filter(|held| held.kind == Kind::File);
        let files: Vec<String> = held.map(|held| held.value.clone()).filter(|path| is_own(path)).collect();
        // Those that were moved away have left already.
        if self.shelf.leave(ids) {
            files.iter().for_each(|path| self.shelf.keep(path, now().as_secs()));
        }
        self.shelf.shown().is_empty()
    }

    /// The paths of the files among these, and the texts.
    pub fn taken(&self, ids: &[u64]) -> (Vec<String>, Vec<String>) {
        let (files, texts): (Vec<_>, Vec<_>) =
            ids.iter().filter_map(|&id| self.shelf.get(id)).partition(|held| held.kind == Kind::File);
        let values = |held: Vec<&Held>| held.iter().map(|held| held.value.clone()).collect();
        (values(files), values(texts))
    }

    /// For the window. `open` shows it, otherwise it only changes if it is open.
    pub fn shown(&self, open: bool, can_copy: bool, settings: &Settings) -> Value {
        let tabs: Vec<Value> =
            self.shelf.tabs().into_iter().map(|(id, count)| json!({"id": id, "count": count})).collect();
        json!({"items": self.shelf.shown(), "tabs": tabs, "tab": self.shelf.current(), "open": open,
            "canCopy": can_copy, "canUndo": self.shelf.can_undo(), "edge": settings.shelf_edge, "tidy": settings.shelf_tidy,
            "keys": settings.shelf_keys,
            "shortcut": crate::shortcut::SHELF, "folder": folder().map(|folder| folder.to_string_lossy().replace('\\', "/"))})
    }

    /// An image has no file of its own, so it gets one here.
    pub fn keep_image(&mut self, mime: &str, mut image: File) -> io::Result<()> {
        let folder = folder().ok_or(io::ErrorKind::NotFound)?;
        let path = folder.join(image_name(mime));
        io::copy(&mut image, &mut File::create(&path)?)?;
        self.shelf.add_file(&path.to_string_lossy().replace('\\', "/"));
        Ok(())
    }
}

/// A new one for a file with an image of this type.
pub fn image_name(mime: &str) -> String {
    let extension = match mime.strip_prefix("image/") {
        Some("svg+xml") => "svg",
        Some(name) => name,
        None => "png",
    };
    format!("Image {}.{extension}", now().as_millis())
}

fn now() -> Duration {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default()
}

fn images() -> Option<PathBuf> {
    system().folders().state("shelf")
}

/// Where the shelf keeps what it made itself: images, and what was zipped or changed. Only for the user.
fn folder() -> Option<PathBuf> {
    let folder = images()?;
    let mut builder = DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.recursive(true).create(&folder).ok()?;
    Some(folder)
}
