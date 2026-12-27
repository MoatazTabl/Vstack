//! Saving images, lending temporary files and selecting copies in the file manager.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use vstack_ipc::Item;

use crate::{files, large, system, tr};

/// A copied photo can be a file with an original path, or just pixels on the clipboard.
pub fn locate(item: &Item, contents: &large::Files, token: String) {
    let paths = if let Some((mime, image)) = contents.iter().find(|(mime, _)| large::is_image(mime)) {
        let Ok(path) = lend(&item.id, image, mime) else {
            return system().notify(tr!("The image could not be written to a file."));
        };
        let Ok(path) = path.into_os_string().into_string() else {
            return system().notify(tr!("The file manager could not show these files."));
        };
        vec![path]
    } else {
        let list = item.formats.iter().find(|(mime, _)| mime == files::URI_LIST);
        list.map_or_else(Vec::new, |(_, bytes)| local_paths(bytes))
    };
    if paths.is_empty() {
        return system().notify(tr!("No local files were found."));
    }
    system().show_files(paths, token);
}

/// Use the original URIs, since the text in the list can be shortened or contain line breaks.
fn local_paths(list: &[u8]) -> Vec<String> {
    files::uris(list)
        .into_iter()
        .filter(|uri| uri.starts_with("file:///") || uri.starts_with("file://localhost/"))
        .map(|uri| files::path(&uri))
        .filter(|path| Path::new(path).is_absolute() && fs::symlink_metadata(path).is_ok())
        .collect()
}

/// Save an image in the folder for pictures. `time` becomes a part of its name. Returns where it is.
pub fn save(image: &File, mime: &str, time: &str) -> io::Result<PathBuf> {
    let folder = system().folders().pictures.as_ref().ok_or(io::ErrorKind::NotFound)?;
    save_in(folder, image, mime, time)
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

/// Emptied after each session. Nothing else is in there: see `take_back`.
fn lent() -> Option<PathBuf> {
    system().folders().session.as_ref().map(|folder| folder.join("images"))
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
    let (mut builder, mut options) = (DirBuilder::new(), OpenOptions::new());
    #[cfg(unix)]
    {
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    }
    builder.recursive(true).create(folder)?;
    let path = folder.join(format!("{}.{}", name(id), ending(mime)));
    let new = path.with_extension("new");
    let file = options.write(true).create(true).truncate(true).open(&new)?;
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
            eprintln!("vstack: the file of an image can't be deleted: {error}");
        }
    }
}

/// Copy the image into the file. Nothing stays behind if that fails, such as on a full disk.
fn fill(mut file: File, image: &File, path: PathBuf) -> io::Result<PathBuf> {
    if let Err(error) = io::copy(&mut large::Reader::new(image), &mut file) {
        drop(file); // Windows deletes no open files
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
    fn selecting_files_uses_the_original_paths_and_skips_missing_or_remote_files() {
        let folder = Folder::new("locate");
        fs::create_dir(&folder.0).unwrap();
        let photo = folder.0.join("photo #1.png");
        fs::write(&photo, b"photo").unwrap();
        let path = folder.0.to_str().unwrap().replace('\\', "/");
        let prefix = if cfg!(windows) { "file:///" } else { "file://" };
        let list = format!(
            "{prefix}{path}/photo%20%231.png\r\n{prefix}{path}/missing\r\nfile://remote{path}/photo%20%231.png\r\nhttps://example.org/"
        );
        assert_eq!(local_paths(list.as_bytes()), [photo.to_str().unwrap().replace('\\', "/")]);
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
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
            assert_eq!((mode(&folder.0), mode(&a)), (0o700, 0o600));
        }
        take_back_in(&folder.0, Some(&["a-1".into()]));
        assert_eq!((a.exists(), b.exists(), c.exists()), (false, true, true));
        take_back_in(&folder.0, None);
        assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 0);
    }

    #[test]
    fn files_are_named_after_their_type() {
        let types = ["image/png", "image/jpeg", "image/svg+xml", "image/x-icon", "image/../x", "image/"];
        assert_eq!(types.map(ending), ["png", "jpg", "svg", "icon", "image", "image"]);
    }
}
