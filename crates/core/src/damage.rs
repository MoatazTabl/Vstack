use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::{fs, io};

use rusqlite::ErrorCode;

use crate::{Error, large};

/// Whether the file itself is broken, so that trying again can't help. SQLite may only notice when
/// it reads the broken part, long after opening.
pub fn is_damage(error: &Error) -> bool {
    matches!(error.sqlite_error_code(), Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase))
}

/// Rename a damaged database, so a new one can start in its place. Nothing in it is changed.
/// Close its [`Store`](crate::Store) first. Returns the new path.
pub fn set_aside(path: &Path) -> io::Result<PathBuf> {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let kept = (1..)
        .map(|n| path.with_file_name(format!("{name}-damaged-{n}.db")))
        .find(|kept| !kept.exists() && !journal(kept).exists() && !large::folder(kept).exists())
        .expect("there is always a next number");
    // The journal goes first: SQLite would apply one that is left behind to the new database.
    rename_if_there(&journal(path), &journal(&kept))?;
    // Then the large contents. If we were stopped after the database, a new one would start next time,
    // and delete the files that it doesn't know.
    rename_if_there(&large::folder(path), &large::folder(&kept))?;
    fs::rename(path, &kept)?;
    Ok(kept)
}

fn rename_if_there(from: &Path, to: &Path) -> io::Result<()> {
    match fs::rename(from, to) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

fn journal(path: &Path) -> PathBuf {
    let mut name = OsString::from(path);
    name.push("-journal");
    name.into()
}
