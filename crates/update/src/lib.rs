//! Updates for Windows and macOS. On Linux the package manager does that.
//!
//! Releases are files at one address: `latest.json` tells the newest version, and both that and the programs are
//! signed. Nothing is used that wasn't signed with the key in `release.pub`. Only `vstack-update` uses the network,
//! through the curl of the system. It knows nothing about the history.

mod fetch;
mod install;
mod release;

use std::path::{Path, PathBuf};
use std::{fs, io};

pub use fetch::{Source, fetch, look};
pub use install::{install, swap};
pub use release::{Program, Release, Version, check};

/// Where releases are. Another place can only be set while building, to try it.
const FROM: &str = match option_env!("VSTACK_UPDATE_FROM") {
    Some(from) => from,
    None => "https://github.com/MoatazTabl/Vstack/releases/latest/download",
};
/// Without a key there are no updates.
const KEY: &str = match option_env!("VSTACK_UPDATE_KEY") {
    Some(key) => key,
    None => include_str!("../release.pub"),
};

/// The system, as it is called in `latest.json`.
const SYSTEM: &str = if cfg!(windows) {
    "windows"
} else if cfg!(target_os = "macos") {
    "macos"
} else {
    "linux" // only for the tests
};
/// What the user opens.
const PROGRAM: &str = if cfg!(windows) {
    "Vstack.exe"
} else if cfg!(target_os = "macos") {
    "Toolbelt.app"
} else {
    "Vstack"
};

/// Whether this Vstack can update itself.
pub fn is_on() -> bool {
    !key().is_empty()
}

fn key() -> &'static str {
    // The file has a comment on its first line.
    KEY.trim().lines().last().unwrap_or_default()
}

/// Where the parts of an update wait, in the folder of the history.
#[derive(Clone, Debug)]
pub struct Waiting(PathBuf);

impl Waiting {
    pub fn new(folder: &Path) -> Self {
        Self(folder.join("update"))
    }

    fn unpacked(&self) -> PathBuf {
        self.0.join("new")
    }

    /// The folder with what goes into the folder of the program.
    pub fn contents(&self) -> PathBuf {
        if cfg!(target_os = "macos") { self.unpacked() } else { self.unpacked().join("Vstack") }
    }

    /// The new version has a `vstack-update` too. That one installs it, because no file of the old version may be in
    /// use then.
    pub fn installer(&self) -> PathBuf {
        let folder = self.contents();
        let folder =
            if cfg!(target_os = "macos") { folder.join("Toolbelt.app/Contents/MacOS") } else { folder };
        folder.join(format!("vstack-update{}", std::env::consts::EXE_SUFFIX))
    }

    /// The version that can be installed, if that is newer than this one.
    pub fn ready(&self, current: Version) -> Option<Version> {
        let version: Version = fs::read_to_string(self.0.join("ready")).ok()?.trim().parse().ok()?;
        (version > current && self.installer().is_file()).then_some(version)
    }

    fn set_ready(&self, version: Version) -> io::Result<()> {
        fs::write(self.0.join("ready"), version.to_string())
    }

    /// Why this version could not be installed.
    pub fn failed(&self, version: Version) -> Option<String> {
        let text = fs::read_to_string(self.0.join("failed")).ok()?;
        let (failed, reason) = text.split_once('\n')?;
        (failed.parse() == Ok(version)).then(|| reason.into())
    }

    fn set_failed(&self, version: Version, reason: &str) -> io::Result<()> {
        fs::write(self.0.join("failed"), format!("{version}\n{reason}"))
    }

    /// After an update: delete what isn't needed any more, here and in the folder of the program.
    pub fn tidy(&self, folder: &Path) -> io::Result<()> {
        self.clear().and(install::tidy(folder))
    }

    /// Delete everything, if there is something.
    pub fn clear(&self) -> io::Result<()> {
        remove(&self.0)
    }
}

/// Delete a file or a folder, if it is there. A link is deleted, not what it leads to.
fn remove(path: &Path) -> io::Result<()> {
    let result = match fs::symlink_metadata(path) {
        Ok(found) if found.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(error) => Err(error),
    };
    match result {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_key_of_releases_is_a_whole_one() {
        assert!(super::is_on());
        minisign_verify::PublicKey::from_base64(super::key()).unwrap();
    }
}
