//! Remembers that the user allowed the helper, so that Windows doesn't ask after every start of Vstack.
//!
//! The helper puts a copy of itself where only administrators can change it, and a task without a time into Windows'
//! Task Scheduler, which starts that copy with the user's full rights. Vstack may start the task, but can't change what
//! it does. Whatever else starts it only learns which program used how much.

use std::io;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::{fs, ptr};

use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows_sys::Win32::UI::Shell::{FOLDERID_ProgramFiles, SHGetKnownFolderPath};

use crate::{pipe, task};

/// Where the copy is. The number has to grow when Vstack and the helper speak or count differently: then Windows asks again.
pub(crate) fn program() -> io::Result<PathBuf> {
    let mut path = ptr::null_mut();
    // SAFETY: Windows makes the text, which ends with 0, and wants it back in any case.
    let folder = unsafe {
        // Not from the environment, which others can change.
        let result = SHGetKnownFolderPath(&FOLDERID_ProgramFiles, 0, ptr::null_mut(), &mut path);
        let folder = (result >= 0).then(|| PathBuf::from(std::ffi::OsString::from_wide(text(path))));
        CoTaskMemFree(path.cast());
        folder
    };
    let folder = folder.ok_or_else(|| io::Error::other("the folder for programs is unknown"))?;
    Ok(folder.join("Vstack helper").join("vstack-traffic-2.exe"))
}

/// The pipe of the saved helper. Each user who is logged in has another one.
pub fn saved_pipe() -> io::Result<String> {
    let mut session = 0;
    // SAFETY: only writes the number.
    if unsafe { ProcessIdToSessionId(std::process::id(), &mut session) } == 0 {
        return Err(io::Error::last_os_error());
    }
    pipe(&session.to_string()).ok_or_else(|| io::ErrorKind::InvalidInput.into())
}

/// Only works as an administrator.
pub fn remember() -> io::Result<()> {
    let (program, user) = (program()?, user()?);
    let folder = program.parent().ok_or(io::ErrorKind::NotFound)?;
    fs::create_dir_all(folder)?;
    // An older copy may be running, and then it is the same one.
    if let Err(error) = fs::copy(std::env::current_exe()?, &program)
        && !program.exists()
    {
        return Err(error);
    }
    let file = folder.join("task.xml");
    let text = task::describe(&program.to_string_lossy(), &user);
    let bytes: Vec<u8> =
        Some(0xfeff).into_iter().chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect();
    fs::write(&file, bytes)?;
    let result = schtasks(|command| {
        command.args(["/Create", "/F", "/TN", &task::name(&user), "/XML"]).arg(&file);
    });
    fs::remove_file(file)?;
    result
}

/// An error if the user didn't allow it before.
pub(crate) fn start() -> io::Result<()> {
    if !program()?.exists() {
        return Err(io::ErrorKind::NotFound.into());
    }
    let name = task::name(&user()?);
    schtasks(|command| {
        command.args(["/Run", "/TN", &name]);
    })
}

fn schtasks(add: impl FnOnce(&mut Command)) -> io::Result<()> {
    let mut folder = vec![0; 1 << 10];
    // SAFETY: the length is that of the buffer.
    let length = unsafe { GetSystemDirectoryW(folder.as_mut_ptr(), folder.len() as u32) } as usize;
    let folder = folder.get(..length).filter(|folder| !folder.is_empty()).ok_or(io::ErrorKind::NotFound)?;
    let mut command = Command::new(PathBuf::from(std::ffi::OsString::from_wide(folder)).join("schtasks.exe"));
    add(&mut command);
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    command.creation_flags(0x0800_0000); // no console window
    if command.status()?.success() { Ok(()) } else { Err(io::Error::other("the task scheduler refused")) }
}

/// The number of the user, such as S-1-5-21-…
fn user() -> io::Result<String> {
    let mut token = ptr::null_mut();
    // For alignment. Longer than any user's.
    let mut buffer = [0_u64; 32];
    let mut length = 0;
    let mut sid = ptr::null_mut();
    // SAFETY: the length is that of the buffer, which starts with a TOKEN_USER if there is no error. The text ends
    // with 0, and is given back once.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let token = OwnedHandle::from_raw_handle(token);
        let (to, room) = (buffer.as_mut_ptr(), size_of_val(&buffer) as u32);
        if GetTokenInformation(token.as_raw_handle(), TokenUser, to.cast(), room, &mut length) == 0
            || ConvertSidToStringSidW((*to.cast::<TOKEN_USER>()).User.Sid, &mut sid) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let user = String::from_utf16_lossy(text(sid));
        LocalFree(sid.cast());
        Ok(user)
    }
}

/// # Safety
/// It has to end with 0, and to live as long as the result is used.
unsafe fn text<'a>(start: *const u16) -> &'a [u16] {
    // SAFETY: nothing after the 0 is read.
    unsafe {
        let length = (0..).take_while(|&at| *start.add(at) != 0).count();
        std::slice::from_raw_parts(start, length)
    }
}
