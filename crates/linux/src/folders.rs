//! Where the files of the user are.

use std::fs;
use std::path::{Path, PathBuf};

use vstack_app::Folders;

/// The path of a file in Vstack's state folder.
pub fn file(name: &str) -> Option<PathBuf> {
    let state = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from).filter(|folder| folder.is_absolute());
    let state = state.or_else(|| Some(std::env::home_dir()?.join(".local/state")))?;
    Some(state.join("vstack").join(name))
}

/// The folder with the settings of all programs.
pub fn config() -> Option<PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|folder| folder.is_absolute());
    config.or_else(|| Some(std::env::home_dir()?.join(".config")))
}

/// Where everything goes. The last one is in memory, and emptied by the system at logout.
pub fn folders() -> Folders {
    let session =
        std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|folder| folder.is_absolute());
    let chosen = config().and_then(|folder| fs::read_to_string(folder.join("user-dirs.dirs")).ok());
    let chosen = chosen.unwrap_or_default();
    Folders {
        state: file(""),
        settings: config().map(|folder| folder.join("vstack/settings.json")),
        pictures: std::env::home_dir().map(|home| folder(&home, &chosen, "PICTURES", "Pictures")),
        downloads: std::env::home_dir().map(|home| folder(&home, &chosen, "DOWNLOAD", "Downloads")),
        session: session.map(|folder| folder.join("vstack")),
    }
}

/// The folder that the user chose, from the text of `user-dirs.dirs`.
fn folder(home: &Path, known: &str, key: &str, usual: &str) -> PathBuf {
    let key = format!("XDG_{key}_DIR=");
    let chosen = known.lines().find_map(|line| line.trim().strip_prefix(&key));
    let chosen =
        chosen.map(|path| path.trim().trim_matches('"')).and_then(|path| match path.strip_prefix("$HOME") {
            Some(rest) => Some(home.join(rest.trim_start_matches('/'))),
            None => Some(PathBuf::from(path)).filter(|path| path.is_absolute()),
        });
    chosen.unwrap_or_else(|| home.join(usual))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_for_pictures_is_the_one_of_the_user() {
        let folder = |known: &str| super::folder(Path::new("/home/a"), known, "PICTURES", "Pictures");
        assert_eq!(folder(""), Path::new("/home/a/Pictures"));
        assert_eq!(
            folder("#XDG_PICTURES_DIR=\"/no\"\nXDG_PICTURES_DIR=\"$HOME/صور\"\n"),
            Path::new("/home/a/صور")
        );
        assert_eq!(folder("XDG_PICTURES_DIR=\"/data/Pictures\""), Path::new("/data/Pictures"));
        assert_eq!(folder("XDG_PICTURES_DIR=\"broken\""), Path::new("/home/a/Pictures"));
    }
}
