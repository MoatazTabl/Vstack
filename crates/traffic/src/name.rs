//! What a program is called.

use std::ffi::c_void;
use std::path::Path;
use std::ptr;

use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};

use crate::client::wide;

/// The name that its makers gave a program, or that of its file. The same as in `ui/windows.cpp`.
pub fn name_of(program: &str) -> String {
    let file = Path::new(program).file_stem().unwrap_or_default().to_string_lossy().into_owned();
    described(program).filter(|name| !name.is_empty()).unwrap_or(file)
}

fn described(program: &str) -> Option<String> {
    let path = wide(program);
    // SAFETY: the path ends with 0, and the buffer is as long as Windows wants it.
    let info = unsafe {
        let length = GetFileVersionInfoSizeW(path.as_ptr(), ptr::null_mut());
        let mut info = vec![0_u32; (length as usize).div_ceil(4)];
        if length == 0 || GetFileVersionInfoW(path.as_ptr(), 0, length, info.as_mut_ptr().cast()) == 0 {
            return None;
        }
        info
    };
    let value = |name: &str| -> Option<(*const u16, usize)> {
        let (mut value, mut length) = (ptr::null_mut::<c_void>(), 0);
        // SAFETY: the name ends with 0. The value stays inside `info`.
        let is_there =
            unsafe { VerQueryValueW(info.as_ptr().cast(), wide(name).as_ptr(), &mut value, &mut length) }
                != 0;
        (is_there && !value.is_null()).then_some((value.cast_const().cast(), length as usize))
    };
    // In the first language that it has. This length is in bytes, that of a text in letters.
    let (language, length) = value(r"\VarFileInfo\Translation")?;
    if length < 4 {
        return None;
    }
    // SAFETY: there are two numbers of 16 bits, which don't have to be aligned.
    let (language, page) = unsafe { (language.read_unaligned(), language.add(1).read_unaligned()) };
    let (text, length) = value(&format!(r"\StringFileInfo\{language:04x}{page:04x}\FileDescription"))?;
    // SAFETY: so many letters are there.
    let letters: Vec<u16> = (0..length).map(|at| unsafe { text.add(at).read_unaligned() }).collect();
    let text = String::from_utf16_lossy(&letters);
    Some(text.trim_end_matches('\0').trim().to_string())
}
