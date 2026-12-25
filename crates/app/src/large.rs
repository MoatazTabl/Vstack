//! Contents that are too large to keep in memory, such as images. They stay files all the way from the
//! app that offers them to the history, and back to the app that they are pasted into.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read};
use std::sync::Mutex;

pub use vstack_logic::large::{Files, Typed, dimensions, is_image, read_at};

use crate::{lock, system};

/// Images that the history may not have yet, by the id of their item.
static NEW: Mutex<Option<HashMap<String, Typed>>> = Mutex::new(None);

/// A file without a name, which is gone once nobody has it open.
#[cfg(target_os = "linux")]
pub fn unnamed() -> io::Result<File> {
    use rustix::fs::{MemfdFlags, memfd_create};
    Ok(memfd_create("vstack", MemfdFlags::CLOEXEC)?.into())
}

/// The same, on the disk.
#[cfg(not(target_os = "linux"))]
pub fn unnamed() -> io::Result<File> {
    let mut options = File::options();
    options.read(true).write(true).create_new(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_TEMPORARY, FILE_FLAG_DELETE_ON_CLOSE};
        options.custom_flags(FILE_FLAG_DELETE_ON_CLOSE).attributes(FILE_ATTRIBUTE_TEMPORARY);
    }
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let path = std::env::temp_dir().join(format!("vstack-{}", crate::copy::new_id()));
    let file = options.open(&path)?;
    #[cfg(unix)]
    std::fs::remove_file(&path)?;
    Ok(file)
}

/// Reads a file from its start. Others may be in the middle of it.
pub struct Reader<'a> {
    file: &'a File,
    at: u64,
}

impl<'a> Reader<'a> {
    pub fn new(file: &'a File) -> Self {
        Self { file, at: 0 }
    }
}

impl Read for Reader<'_> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let count = read_at(self.file, bytes, self.at)?;
        self.at += count as u64;
        Ok(count)
    }
}

/// The same file with a place of its own, to give away.
fn reopen(file: &File) -> io::Result<File> {
    #[cfg(target_os = "linux")]
    return File::open(format!("/proc/self/fd/{}", std::os::fd::AsRawFd::as_raw_fd(file)));
    #[cfg(target_os = "macos")]
    return match rustix::fs::getpath(file).ok().and_then(|path| Some(File::open(path.to_str().ok()?))) {
        Some(Ok(file)) => Ok(file),
        _ => at_start(detach(file)?), // it has no name
    };
    #[cfg(windows)]
    {
        use std::os::windows::io::{AsRawHandle, FromRawHandle};
        use windows_sys::Win32::Foundation::{GENERIC_READ, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, ReOpenFile,
        };
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
        // SAFETY: the file is open. What comes back belongs to nobody else.
        unsafe {
            match ReOpenFile(file.as_raw_handle(), GENERIC_READ, share, 0) {
                INVALID_HANDLE_VALUE => Err(io::Error::last_os_error()),
                handle => Ok(File::from_raw_handle(handle)),
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn at_start(mut file: File) -> io::Result<File> {
    io::Seek::rewind(&mut file)?;
    Ok(file)
}

/// A copy of its own. The history overwrites its file when the item is deleted, but what is on the
/// clipboard has to stay whole.
pub fn detach(file: &File) -> io::Result<File> {
    let mut copy = unnamed()?;
    io::copy(&mut Reader::new(file), &mut copy)?;
    Ok(copy)
}

/// All of it as text.
pub fn text(file: &File, limit: u64) -> io::Result<String> {
    let mut bytes = Vec::new();
    Reader::new(file).take(limit).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).replace('\0', ""))
}

/// Remember an image until the history has it.
pub fn remember(id: &str, files: &Files) {
    if let Some(image) = files.iter().find(|(mime, _)| is_image(mime)) {
        lock(&NEW).get_or_insert_default().insert(id.into(), image.clone());
    }
}

pub fn forget(id: &str) {
    lock(&NEW).get_or_insert_default().remove(id);
}

/// The image of an item, and its type. Not from the thread of the interface, because it may have to wait
/// for the history.
pub fn image(id: &str) -> Option<(String, File)> {
    let new = lock(&NEW).as_ref().and_then(|new| new.get(id).cloned());
    match new {
        Some((mime, file)) => Some((mime, reopen(&file).ok()?)),
        None => system().image(id),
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
    image(&id).map_or(-1, |(_, file)| descriptor(file))
}

/// Writes the small picture of an item to `to`, and returns how long it is. 0 if there is none that fits.
///
/// # Safety
/// `id` ends with a zero, and `to` has room for `room` bytes.
#[unsafe(no_mangle)]
unsafe extern "C" fn vstack_thumbnail(id: *const std::ffi::c_char, to: *mut u8, room: usize) -> usize {
    // SAFETY: the caller promises that.
    let id = unsafe { std::ffi::CStr::from_ptr(id) }.to_string_lossy();
    let is_new = lock(&NEW).as_ref().is_some_and(|new| new.contains_key(&*id));
    match if is_new { None } else { system().thumbnail(&id) } {
        Some(picture) if picture.len() <= room => {
            // SAFETY: it fits, and nobody else knows this vector.
            unsafe { picture.as_ptr().copy_to_nonoverlapping(to, picture.len()) };
            picture.len()
        }
        _ => 0,
    }
}

/// Keep the small picture of an item for the next time.
///
/// # Safety
/// `id` ends with a zero, and `picture` has `size` bytes.
#[unsafe(no_mangle)]
unsafe extern "C" fn vstack_keep_thumbnail(id: *const std::ffi::c_char, picture: *const u8, size: usize) {
    // SAFETY: the caller promises that.
    let (id, picture) = unsafe { (std::ffi::CStr::from_ptr(id), std::slice::from_raw_parts(picture, size)) };
    // After the item itself, if that isn't saved yet.
    system().request(crate::Request::KeepThumbnail(id.to_string_lossy().into(), picture.into()));
}

#[cfg(unix)]
fn descriptor(file: File) -> std::ffi::c_int {
    std::os::fd::IntoRawFd::into_raw_fd(file)
}

/// Windows has handles instead, so the C library makes one.
#[cfg(windows)]
fn descriptor(file: File) -> std::ffi::c_int {
    unsafe extern "C" {
        fn _open_osfhandle(handle: isize, flags: std::ffi::c_int) -> std::ffi::c_int;
    }
    const READ_BYTES: std::ffi::c_int = 0x8000;
    let handle = std::os::windows::io::IntoRawHandle::into_raw_handle(file);
    // SAFETY: the handle is ours, and belongs to the descriptor from now on.
    unsafe { _open_osfhandle(handle as isize, READ_BYTES) }
}

#[cfg(test)]
mod tests {
    use std::io::{Seek, SeekFrom, Write};

    use super::*;

    #[test]
    fn a_copy_outlives_the_original() {
        let mut file = unnamed().unwrap();
        file.write_all(b"image").unwrap();
        let copy = detach(&file).unwrap();
        file.seek(SeekFrom::Start(0)).unwrap();
        file.write_all(&[0; 5]).unwrap();
        assert_eq!(text(&copy, 99).unwrap(), "image");
    }

    #[test]
    fn each_reader_starts_at_the_beginning() {
        let mut file = unnamed().unwrap();
        file.write_all("مرحبا".as_bytes()).unwrap();
        assert_eq!((text(&file, 99).unwrap(), text(&file, 4).unwrap()), ("مرحبا".into(), "مر".into()));
        let (mut one, mut other) = (reopen(&file).unwrap(), reopen(&file).unwrap());
        let mut start = [0; 2];
        one.read_exact(&mut start).unwrap();
        let mut all = String::new();
        other.read_to_string(&mut all).unwrap();
        assert_eq!((str::from_utf8(&start).unwrap(), all.as_str()), ("م", "مرحبا"));
    }
}
