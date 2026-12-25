//! Contents that are too large to keep in memory, such as images. They stay files all the way from the
//! app that offers them to the daemon, and back to the app that they are pasted into.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::{AsRawFd, IntoRawFd};
use std::sync::Mutex;

use rustix::fs::{MemfdFlags, memfd_create};

use crate::{bus, lock};

pub use vstack_logic::large::{Files, Typed, dimensions, is_image};

/// Images that the daemon may not have yet, by the id of their item.
static NEW: Mutex<Option<HashMap<String, Typed>>> = Mutex::new(None);

/// A file without a name, which is gone once nobody has it open.
pub fn unnamed() -> io::Result<File> {
    Ok(memfd_create("vstack", MemfdFlags::CLOEXEC)?.into())
}

/// The same file, read from its start. Others may be in the middle of it.
pub fn reopen(file: &File) -> io::Result<File> {
    File::open(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

/// A copy in memory. The daemon overwrites its own file when the item is deleted, but what is on the
/// clipboard has to stay whole.
pub fn detach(file: &File) -> io::Result<File> {
    let mut copy = unnamed()?;
    io::copy(&mut reopen(file)?, &mut copy)?;
    Ok(copy)
}

/// All of it as text.
pub fn text(file: &File, limit: u64) -> io::Result<String> {
    let mut bytes = Vec::new();
    reopen(file)?.take(limit).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).replace('\0', ""))
}

/// Remember an image until the daemon has it.
pub fn remember(id: &str, files: &Files) {
    if let Some(image) = files.iter().find(|(mime, _)| is_image(mime)) {
        lock(&NEW).get_or_insert_default().insert(id.into(), image.clone());
    }
}

pub fn forget(id: &str) {
    lock(&NEW).get_or_insert_default().remove(id);
}

/// The image of an item, and its type. Not from the thread of the interface, because it may have to wait
/// for the daemon.
pub fn image(id: &str) -> Option<(String, File)> {
    let new = lock(&NEW).as_ref().and_then(|new| new.get(id).cloned());
    match new {
        Some((mime, file)) => Some((mime, reopen(&file).ok()?)),
        None => bus::image(id),
    }
}

/// The same, for Qt to read and close. Below 0 if there is none.
///
/// # Safety
/// `id` ends with a zero.
#[unsafe(no_mangle)]
unsafe extern "C" fn vstack_picture(id: *const std::ffi::c_char) -> std::ffi::c_int {
    // SAFETY: the caller promises that.
    let id = unsafe { std::ffi::CStr::from_ptr(id) }.to_string_lossy();
    image(&id).map_or(-1, |(_, file)| file.into_raw_fd())
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::os::unix::fs::FileExt;

    use super::*;

    #[test]
    fn a_copy_outlives_the_original() {
        let mut file = unnamed().unwrap();
        file.write_all(b"image").unwrap();
        let copy = detach(&file).unwrap();
        file.write_all_at(&[0; 5], 0).unwrap();
        assert_eq!(text(&copy, 99).unwrap(), "image");
    }

    #[test]
    fn each_reader_starts_at_the_beginning() {
        let mut file = unnamed().unwrap();
        file.write_all("مرحبا".as_bytes()).unwrap();
        assert_eq!((text(&file, 99).unwrap(), text(&file, 4).unwrap()), ("مرحبا".into(), "مر".into()));
    }
}
