//! Large contents, such as images. Each is a file of its own beside the database: SQLite is slow with
//! those, and would write them several times to delete them for good.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};

const CHUNK: usize = 1 << 18;
const SMALL: &str = ".small";

/// Reads a file from its start, wherever others who have it open are in it.
struct Reader<'a> {
    file: &'a File,
    at: u64,
}

impl Read for Reader<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        #[cfg(unix)]
        let count = std::os::unix::fs::FileExt::read_at(self.file, buffer, self.at)?;
        #[cfg(windows)]
        let count = std::os::windows::fs::FileExt::seek_read(self.file, buffer, self.at)?;
        self.at += count as u64;
        Ok(count)
    }
}

pub fn folder(database: &Path) -> PathBuf {
    database.with_extension("files")
}

/// Copy the start of a file, which has to be at least that long.
pub fn save(source: &File, size: u64, to: &Path) -> io::Result<()> {
    let mut file = File::create(to)?;
    let source = Reader { file: source, at: 0 }.take(size);
    if io::copy(&mut BufReader::with_capacity(CHUNK, source), &mut file)? != size {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    file.sync_data()
}

pub fn same(one: &File, other: &File) -> io::Result<bool> {
    let mut parts = [one, other].map(|file| (Reader { file, at: 0 }, Vec::with_capacity(CHUNK)));
    loop {
        for (reader, part) in &mut parts {
            part.clear();
            reader.by_ref().take(CHUNK as u64).read_to_end(part)?;
        }
        if parts[0].1 != parts[1].1 {
            return Ok(false);
        }
        if parts[0].1.is_empty() {
            return Ok(true);
        }
    }
}

/// The small picture of an image is beside it.
pub fn thumbnail(folder: &Path, image: i64) -> PathBuf {
    folder.join(format!("{image}{SMALL}"))
}

/// Overwrite and delete the files that don't belong to an item. The names of the others are numbers. Those of
/// `shown` may also have a small picture.
pub fn sweep(folder: &Path, used: &HashSet<i64>, shown: &HashSet<i64>) -> io::Result<()> {
    let files = match fs::read_dir(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        files => files?,
    };
    for file in files {
        let file = file?;
        let name = file.file_name();
        let name = name.to_str().unwrap_or_default();
        let (number, owners) = match name.strip_suffix(SMALL) {
            Some(number) => (number, shown),
            None => (name, used),
        };
        if number.parse().is_ok_and(|n| owners.contains(&n)) {
            continue;
        }
        let size = file.metadata()?.len();
        let mut contents = File::options().write(true).open(file.path())?;
        io::copy(&mut io::repeat(0).take(size), &mut contents)?;
        contents.flush()?;
        contents.sync_data()?;
        fs::remove_file(file.path())?;
    }
    Ok(())
}
