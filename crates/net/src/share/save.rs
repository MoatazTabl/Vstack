//! Where files go that others send. Each is written under a name that nobody would open, and only gets its own once
//! all of it is there. Nothing that was there before is replaced.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use ring::rand::{SecureRandom, SystemRandom};
use vstack_logic::share::{numbered, place};

use super::tls::hex;

const START: &str = ".vstack-";
const END: &str = ".part";
/// Something else may need room too.
const SPARE: u64 = 100_000_000;

/// What one device sends in one go.
pub struct Folder {
    root: PathBuf,
    /// The folders that came, and what they are called here.
    tops: HashMap<String, PathBuf>,
}

impl Folder {
    pub fn new(root: &Path) -> Self {
        Self { root: root.into(), tops: HashMap::new() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Give a file that is complete its name. Returns that, or the folder that came with it.
    pub fn keep(&mut self, part: Part, name: &str) -> io::Result<PathBuf> {
        let mut folders = place(name);
        let name = folders.pop().unwrap_or_default();
        let (mut folder, mut top) = (self.root.clone(), None);
        for (depth, part) in folders.iter().enumerate() {
            if depth > 0 {
                folder.push(part);
                continue;
            }
            // A new folder, so that nothing lands in one of the user or behind a link.
            folder = match self.tops.get(part) {
                Some(known) => known.clone(),
                None => {
                    let new = unused(&self.root, part, |path| fs::create_dir(path))?;
                    self.tops.insert(part.clone(), new.clone());
                    new
                }
            };
            top = Some(folder.clone());
        }
        fs::create_dir_all(&folder)?;
        // The name is taken with an empty file, which is then replaced.
        let path = unused(&folder, &name, |path| {
            OpenOptions::new().write(true).create_new(true).open(path).map(drop)
        })?;
        if let Err(error) = fs::rename(&part.path, &path) {
            let _ = fs::remove_file(&path);
            return Err(error);
        }
        mark(&path);
        Ok(top.unwrap_or(path))
    }
}

/// Make something with this name, or with a number behind it if there is one already.
fn unused(folder: &Path, name: &str, make: impl Fn(&Path) -> io::Result<()>) -> io::Result<PathBuf> {
    for number in 1..10_000 {
        let path = folder.join(if number == 1 { name.to_string() } else { numbered(name, number) });
        match make(&path) {
            Ok(()) => return Ok(path),
            // Windows says no if there is a folder with this name.
            Err(_) if path.symlink_metadata().is_ok() => {}
            Err(error) => return Err(error),
        }
    }
    Err(ErrorKind::AlreadyExists.into())
}

/// Windows asks before it starts a program with this, as after a download.
#[cfg(windows)]
fn mark(path: &Path) {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    let _ = fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n"); // not every disk can
}
#[cfg(not(windows))]
fn mark(_: &Path) {}

/// A file that isn't complete. It is gone with this, unless it was kept.
pub struct Part {
    path: PathBuf,
}

impl Part {
    pub fn new(folder: &Path) -> io::Result<(Self, File)> {
        fs::create_dir_all(folder)?;
        let path = folder.join(format!("{START}{}{END}", random()?));
        let file = OpenOptions::new().write(true).create_new(true).open(&path)?;
        Ok((Self { path }, file))
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Delete what is left if we were killed in the middle of something.
pub fn clean(folder: &Path) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let random = name.to_str().and_then(|name| name.strip_prefix(START)?.strip_suffix(END));
        if random.is_some_and(|name| name.len() == 32 && name.bytes().all(|byte| byte.is_ascii_hexdigit())) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Nobody can guess it.
pub fn random() -> io::Result<String> {
    let mut bytes = [0; 16];
    SystemRandom::new().fill(&mut bytes).map_err(|_| io::Error::other("no random numbers"))?;
    Ok(hex(&bytes))
}

/// Whether so much more fits in there. If that can't be known, it is only seen once it doesn't.
pub fn has_room(folder: &Path, bytes: u64) -> bool {
    // It may only be made once something comes.
    let folder = folder.ancestors().find(|folder| folder.is_dir()).unwrap_or(folder);
    free(folder).is_none_or(|free| free >= bytes.saturating_add(SPARE))
}

#[cfg(unix)]
fn free(folder: &Path) -> Option<u64> {
    rustix::fs::statvfs(folder).ok().map(|disk| disk.f_bavail.saturating_mul(disk.f_frsize))
}

#[cfg(windows)]
fn free(folder: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    let name: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let (mut free, none) = (0, std::ptr::null_mut());
    // SAFETY: the name ends with a zero, and the number is ours.
    let known = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(name.as_ptr(), &mut free, none, none)
    };
    (known != 0).then_some(free)
}

#[cfg(test)]
pub mod tests {
    use std::io::Write;

    use super::*;

    /// An empty folder of its own for a test.
    pub fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("vstack-share-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn save(folder: &mut Folder, name: &str, text: &str) -> PathBuf {
        let (part, mut file) = Part::new(&folder.root).unwrap();
        file.write_all(text.as_bytes()).unwrap();
        folder.keep(part, name).unwrap()
    }

    #[test]
    fn nothing_is_replaced() {
        let root = folder("replace");
        fs::write(root.join("a.txt"), "mine").unwrap();
        fs::create_dir(root.join("Trip")).unwrap();
        let mut new = Folder::new(&root);
        assert_eq!(save(&mut new, "a.txt", "new"), root.join("a (2).txt"));
        assert_eq!(save(&mut new, "../a.txt", "newer"), root.join("a (3).txt"));
        assert_eq!(save(&mut new, "Trip/1/b.txt", "b"), root.join("Trip (2)"));
        assert_eq!(save(&mut new, "Trip/1/b.txt", "c"), root.join("Trip (2)"));
        assert_eq!(fs::read_to_string(root.join("a.txt")).unwrap(), "mine");
        assert_eq!(fs::read_to_string(root.join("Trip (2)/1/b (2).txt")).unwrap(), "c");
        assert_eq!(fs::read_dir(root.join("Trip")).unwrap().count(), 0);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn half_files_are_deleted() {
        let root = folder("half");
        drop(Part::new(&root).unwrap());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        let (killed, _) = Part::new(&root).unwrap();
        std::mem::forget(killed);
        fs::write(root.join(".vstack-mine.part"), "").unwrap();
        clean(&root);
        let left: Vec<_> = fs::read_dir(&root).unwrap().flatten().map(|entry| entry.file_name()).collect();
        assert_eq!(left, [".vstack-mine.part"]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_full_disk_is_noticed_before() {
        let folder = std::env::temp_dir();
        assert!(has_room(&folder, 0) || !has_room(&folder, 1));
        assert!(!has_room(&folder.join("not there yet"), u64::MAX));
    }
}
