//! How much history is kept: what the user picked, in a small file beside the database.

use std::io::{self, Write};
use std::path::Path;
use std::{fs, ops::RangeInclusive};

use vstack_core::Limits;

/// The number of copies, days since a copy was last used, and megabytes.
pub type Picked = (u32, u32, u32);

const DEFAULT: Picked = (5000, 15, 500);
/// Keep copies however old they are.
const FOREVER: u32 = 0;
const ITEMS: RangeInclusive<u32> = 200..=100_000;
const MAX_DAYS: u32 = 3650;
const MEGABYTES: RangeInclusive<u32> = 100..=100_000;

pub fn is_valid((items, days, megabytes): Picked) -> bool {
    ITEMS.contains(&items) && days <= MAX_DAYS && MEGABYTES.contains(&megabytes)
}

pub fn limits((items, days, megabytes): Picked) -> Limits {
    let seconds = if days == FOREVER { i64::MAX } else { i64::from(days) * 24 * 60 * 60 };
    Limits { items, seconds, bytes: i64::from(megabytes) * 1_000_000 }
}

/// If the file can't be read, nothing may be deleted because of a guess: then as much as possible is kept.
pub fn read(file: &Path) -> Picked {
    let text = match fs::read_to_string(file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return DEFAULT,
        text => text.unwrap_or_default(),
    };
    parse(&text).unwrap_or_else(|| {
        eprintln!("the limits can't be read, so everything is kept: {}", file.display());
        (*ITEMS.end(), FOREVER, *MEGABYTES.end())
    })
}

fn parse(text: &str) -> Option<Picked> {
    let mut numbers = text.split_whitespace().map(str::parse);
    let mut next = || numbers.next()?.ok();
    let picked = (next()?, next()?, next()?);
    (next().is_none() && is_valid(picked)).then_some(picked)
}

/// Replaces the file in one step, so it is never half written.
pub fn write(file: &Path, (items, days, megabytes): Picked) -> io::Result<()> {
    let new = file.with_extension("new");
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(&new)?.write_all(format!("{items} {days} {megabytes}\n").as_bytes())?;
    fs::rename(new, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_are_read_back_and_never_guessed() {
        let folder = std::env::temp_dir().join(format!("vstack-limits-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("limits");
        assert_eq!(read(&file), DEFAULT);
        write(&file, (1000, FOREVER, 250)).unwrap();
        assert_eq!(read(&file), (1000, FOREVER, 250));
        for broken in ["", "1000", "1000 7", "1 7 500", "1000 7 500 9", "a b c", "1000 -7 500"] {
            fs::write(&file, broken).unwrap();
            assert_eq!(limits(read(&file)).seconds, i64::MAX, "{broken}");
            assert_eq!(read(&file).0, *ITEMS.end(), "{broken}");
        }
        fs::remove_dir_all(folder).unwrap();
        assert_eq!(limits(DEFAULT).seconds, 15 * 24 * 60 * 60);
    }
}
