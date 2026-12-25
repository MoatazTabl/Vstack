//! Puts a new version in the place of the old one, or everything back if that fails.

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use std::{fs, io, thread};

use crate::{PROGRAM, Version, Waiting, remove};

/// Both are in the folder of the program, because only a move within one disk happens at once.
const NEW: &str = ".vstack-new";
const OLD: &str = ".vstack-old";
/// How long to wait for a file that the old version or a virus scanner still uses.
const PATIENCE: Duration = Duration::from_secs(10);
/// A new version that crashes in this time is taken back.
const TRIAL: Duration = Duration::from_secs(8);

/// What was moved, to undo it.
pub struct Swapped {
    folder: PathBuf,
    /// Each name, and whether there was something with it before.
    names: Vec<(OsString, bool)>,
}

/// With links as they are, which the frameworks of macOS need.
fn copy(from: &Path, to: &Path) -> io::Result<()> {
    let kind = fs::symlink_metadata(from)?.file_type();
    if kind.is_dir() {
        fs::create_dir(to)?;
        for entry in fs::read_dir(from)? {
            let name = entry?.file_name();
            copy(&from.join(&name), &to.join(&name))?;
        }
        return Ok(());
    }
    #[cfg(unix)]
    if kind.is_symlink() {
        return std::os::unix::fs::symlink(fs::read_link(from)?, to);
    }
    fs::copy(from, to).map(drop)
}

fn rename(from: &Path, to: &Path, until: Instant) -> io::Result<()> {
    loop {
        match fs::rename(from, to) {
            Err(error) if error.kind() != io::ErrorKind::NotFound && Instant::now() < until => {
                thread::sleep(Duration::from_millis(100));
            }
            result => return result,
        }
    }
}

/// Put everything from `contents` into `folder`. Only what has the same name is replaced: the user may have more there.
// shortcut: files that a new version doesn't have any more stay, list them in the release once that matters
pub fn swap(contents: &Path, folder: &Path) -> io::Result<Swapped> {
    let (new, old) = (folder.join(NEW), folder.join(OLD));
    remove(&new)?;
    remove(&old)?;
    let mut swapped = Swapped { folder: folder.into(), names: Vec::new() };
    let result = copy(contents, &new).and_then(|()| fs::create_dir(&old)).and_then(|()| {
        let until = Instant::now() + PATIENCE;
        let names = fs::read_dir(&new)?.map(|entry| Ok(entry?.file_name()));
        for name in names.collect::<io::Result<Vec<_>>>()? {
            let place = folder.join(&name);
            let is_there = fs::symlink_metadata(&place).is_ok();
            if is_there {
                rename(&place, &old.join(&name), until)?;
            }
            swapped.names.push((name.clone(), is_there));
            rename(&new.join(&name), &place, until)?;
        }
        remove(&new)
    });
    match result {
        Ok(()) => Ok(swapped),
        Err(error) => {
            let undone = swapped.undo();
            let _ = remove(&new);
            undone.and(Err(error))
        }
    }
}

impl Swapped {
    pub fn undo(self) -> io::Result<()> {
        let old = self.folder.join(OLD);
        let until = Instant::now() + PATIENCE;
        let mut result = Ok(());
        // As much as possible, even if one of them fails.
        for (name, was_there) in self.names.iter().rev() {
            let place = self.folder.join(name);
            let undone = loop {
                match remove(&place) {
                    Err(_) if Instant::now() < until => thread::sleep(Duration::from_millis(100)),
                    result => break result,
                }
            };
            let undone = undone
                .and_then(|()| if *was_there { rename(&old.join(name), &place, until) } else { Ok(()) });
            result = result.and(undone);
        }
        if result.is_ok() {
            let _ = remove(&old);
        }
        result
    }
}

/// Returns whether it still runs after a while, or ended well.
fn start(folder: &Path) -> io::Result<bool> {
    let program = folder.join(PROGRAM);
    if cfg!(target_os = "macos") {
        // As if the user opened it, or macOS would ask for permissions for us instead of Vstack.
        return Ok(Command::new("/usr/bin/open").arg("-n").arg(program).status()?.success());
    }
    let mut child = Command::new(program).current_dir(folder).spawn()?;
    let since = Instant::now();
    while since.elapsed() < TRIAL {
        if let Some(status) = child.try_wait()? {
            return Ok(status.success());
        }
        thread::sleep(Duration::from_millis(50));
    }
    Ok(true)
}

/// Install what waits, and start Vstack. `running` ends when the old one has.
pub fn install(
    waiting: &Waiting,
    version: Version,
    folder: &Path,
    mut running: impl Read,
) -> Result<(), String> {
    let _ = io::copy(&mut running, &mut io::sink());
    let reason = match swap(&waiting.contents(), folder) {
        Ok(swapped) => match start(folder) {
            Ok(true) => return Ok(()),
            result => {
                let why = result.err().map_or_else(|| "it crashed".into(), |error| error.to_string());
                let undone =
                    swapped.undo().err().map(|error| format!(", and the old one is damaged: {error}"));
                format!("the new version can't start: {why}{}", undone.unwrap_or_default())
            }
        },
        Err(error) => format!("its files can't be replaced in {}: {error}", folder.display()),
    };
    // Before the old one starts, because it reads that.
    let _ = waiting.set_failed(version, &reason);
    let _ = start(folder);
    Err(reason)
}

/// Delete what the last update left in the folder of the program.
pub(crate) fn tidy(folder: &Path) -> io::Result<()> {
    remove(&folder.join(OLD)).and(remove(&folder.join(NEW)))
}
