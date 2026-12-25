//! Images as files for other programs: in the user's folder for pictures, or only for this session, for
//! programs that want a path.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use crate::{large, state};

/// Save an image in the folder for pictures. `time` becomes a part of its name. Returns where it is.
pub fn save(image: &File, mime: &str, time: &str) -> io::Result<PathBuf> {
    let home = std::env::home_dir().ok_or(io::ErrorKind::NotFound)?;
    let known = state::config().and_then(|folder| fs::read_to_string(folder.join("user-dirs.dirs")).ok());
    save_in(&pictures(&home, &known.unwrap_or_default()), image, mime, time)
}

/// Write an image where only this user can read it, until the end of the session. Returns where it is.
pub fn lend(id: &str, image: &File, mime: &str) -> io::Result<PathBuf> {
    lend_in(&lent().ok_or(io::ErrorKind::NotFound)?, id, image, mime)
}

/// Delete the files of these items that were lent, or all of them.
pub fn take_back(ids: Option<&[String]>) {
    if let Some(folder) = lent() {
        take_back_in(&folder, ids);
    }
}

/// In memory, and emptied by the system at logout. Nothing else is in there: see `take_back`.
fn lent() -> Option<PathBuf> {
    let folder = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    folder.is_absolute().then(|| folder.join("vstack/images"))
}

/// The folder that the user chose, from the text of `user-dirs.dirs`.
fn pictures(home: &Path, known: &str) -> PathBuf {
    let chosen = known.lines().find_map(|line| line.trim().strip_prefix("XDG_PICTURES_DIR="));
    let chosen =
        chosen.map(|path| path.trim().trim_matches('"')).and_then(|path| match path.strip_prefix("$HOME") {
            Some(rest) => Some(home.join(rest.trim_start_matches('/'))),
            None => Some(PathBuf::from(path)).filter(|path| path.is_absolute()),
        });
    chosen.unwrap_or_else(|| home.join("Pictures"))
}

fn save_in(folder: &Path, image: &File, mime: &str, time: &str) -> io::Result<PathBuf> {
    fs::create_dir_all(folder)?;
    for number in 1.. {
        let more = if number == 1 { String::new() } else { format!(" ({number})") };
        let path = folder.join(format!("Vstack {time}{more}.{}", ending(mime)));
        // Never replaces a file.
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            file => return fill(file?, image, path),
        }
    }
    unreachable!("there is always another number")
}

fn lend_in(folder: &Path, id: &str, image: &File, mime: &str) -> io::Result<PathBuf> {
    DirBuilder::new().recursive(true).mode(0o700).create(folder)?;
    let path = folder.join(format!("{}.{}", name(id), ending(mime)));
    let new = path.with_extension("new");
    let mut options = OpenOptions::new();
    let file = options.write(true).create(true).truncate(true).mode(0o600).open(&new)?;
    // In one step, because a program may still be reading the one from before.
    fs::rename(fill(file, image, new)?, &path)?;
    Ok(path)
}

fn take_back_in(folder: &Path, ids: Option<&[String]>) {
    let names: Option<Vec<String>> = ids.map(|ids| ids.iter().map(|id| name(id)).collect());
    for file in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = file.path();
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        if names.as_ref().is_none_or(|names| names.iter().any(|name| *name == stem))
            && let Err(error) = fs::remove_file(&path)
        {
            eprintln!("vstack-kde: the file of an image can't be deleted: {error}");
        }
    }
}

/// Copy the image into the file. Nothing stays behind if that fails, such as on a full disk.
fn fill(mut file: File, image: &File, path: PathBuf) -> io::Result<PathBuf> {
    if let Err(error) = large::reopen(image).and_then(|mut image| io::copy(&mut image, &mut file)) {
        let _ = fs::remove_file(&path);
        return Err(error);
    }
    Ok(path)
}

/// An id as the name of a file.
fn name(id: &str) -> String {
    id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect()
}

/// How the names of files of this type end.
fn ending(mime: &str) -> String {
    let format = mime.trim_start_matches("image/").trim_start_matches("x-");
    let format: String = format.chars().take_while(char::is_ascii_alphanumeric).collect();
    match format.as_str() {
        "jpeg" => "jpg".into(),
        "" => "image".into(),
        _ => format.to_lowercase(),
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    /// Deleted at the end of the test.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("vstack-export-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            Self(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn image(bytes: &[u8]) -> File {
        let mut file = large::unnamed().unwrap();
        file.write_all(bytes).unwrap();
        file
    }

    #[test]
    fn a_saved_image_never_replaces_another() {
        let folder = Folder::new("save");
        let save = |bytes| save_in(&folder.0, &image(bytes), "image/png", "2026-12-25 02.55.12").unwrap();
        let (first, second) = (save(b"one"), save(b"two"));
        assert_eq!(first, folder.0.join("Vstack 2026-12-25 02.55.12.png"));
        assert_eq!(second, folder.0.join("Vstack 2026-12-25 02.55.12 (2).png"));
        assert_eq!((fs::read(first).unwrap(), fs::read(second).unwrap()), (b"one".into(), b"two".into()));
    }

    #[test]
    fn a_lent_image_is_private_and_goes_with_its_item() {
        let folder = Folder::new("lend");
        let lend = |id| lend_in(&folder.0, id, &image(b"image"), "image/jpeg").unwrap();
        let (a, b, c) = (lend("a-1"), lend("b-2"), lend("../c"));
        assert_eq!(lend("a-1"), a);
        assert_eq!((&a, &c), (&folder.0.join("a-1.jpg"), &folder.0.join("c.jpg")));
        assert_eq!(fs::read(&a).unwrap(), b"image");
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&folder.0), mode(&a)), (0o700, 0o600));
        take_back_in(&folder.0, Some(&["a-1".into()]));
        assert_eq!((a.exists(), b.exists(), c.exists()), (false, true, true));
        take_back_in(&folder.0, None);
        assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 0);
    }

    #[test]
    fn the_folder_for_pictures_is_the_one_of_the_user() {
        let folder = |known: &str| pictures(Path::new("/home/a"), known);
        assert_eq!(folder(""), Path::new("/home/a/Pictures"));
        assert_eq!(
            folder("#XDG_PICTURES_DIR=\"/no\"\nXDG_PICTURES_DIR=\"$HOME/صور\"\n"),
            Path::new("/home/a/صور")
        );
        assert_eq!(folder("XDG_PICTURES_DIR=\"/data/Pictures\""), Path::new("/data/Pictures"));
        assert_eq!(folder("XDG_PICTURES_DIR=\"broken\""), Path::new("/home/a/Pictures"));
    }

    #[test]
    fn files_are_named_after_their_type() {
        let types = ["image/png", "image/jpeg", "image/svg+xml", "image/x-icon", "image/../x", "image/"];
        assert_eq!(types.map(ending), ["png", "jpg", "svg", "icon", "image", "image"]);
    }
}
