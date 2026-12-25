//! Vstack's side, without any special rights.

use std::ffi::{OsStr, c_void};
use std::hash::{BuildHasher, RandomState};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    ERROR_NO_DATA, ERROR_PIPE_CONNECTED, ERROR_PIPE_LISTENING, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile,
};
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId, PIPE_NOWAIT, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
};
use windows_sys::Win32::System::Threading::{GetProcessId, WaitForSingleObject};
use windows_sys::Win32::UI::Shell::{
    SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SW_HIDE};

use crate::{Used, pipe};

/// It only takes some milliseconds, so then something is wrong.
const PATIENCE: Duration = Duration::from_secs(2);

/// Ends when this is dropped, because its pipe does.
pub struct Helper {
    pipe: OwnedHandle,
    process: OwnedHandle,
    is_connected: bool,
}

pub(crate) fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain(Some(0)).collect()
}

impl Helper {
    /// Asks the user, and waits for the answer.
    pub fn start(program: &Path) -> io::Result<Self> {
        // Nobody can guess it, and nobody else can have made a pipe with this name before.
        let number = RandomState::new().hash_one(Instant::now()).to_string();
        let name = wide(pipe(&number).ok_or(io::ErrorKind::InvalidInput)?);
        let mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS;
        // SAFETY: the name ends with 0, and there are no other pointers.
        let pipe = unsafe {
            let access = PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE;
            let pipe = CreateNamedPipeW(name.as_ptr(), access, mode, 1, 1 << 16, 1 << 16, 0, ptr::null());
            if pipe == INVALID_HANDLE_VALUE {
                return Err(io::Error::last_os_error());
            }
            OwnedHandle::from_raw_handle(pipe)
        };
        let process = start_as_administrator(program, &number)?;
        Ok(Self { pipe, process, is_connected: false })
    }

    /// Nothing while it still starts. After an error it is of no use any more.
    pub fn read(&mut self) -> io::Result<Option<Vec<Used>>> {
        if !self.is_connected && !self.connect()? {
            return Ok(None);
        }
        let mut written = 0;
        // SAFETY: one byte is read, and the handle is open.
        if unsafe { WriteFile(self.pipe.as_raw_handle(), b"\n".as_ptr(), 1, &mut written, ptr::null_mut()) }
            == 0
        {
            return Err(io::Error::last_os_error());
        }
        let (mut answer, mut part) = (Vec::new(), vec![0_u8; 16 << 10]);
        let start = Instant::now();
        while answer.last() != Some(&b'\n') {
            let mut length = 0;
            // SAFETY: no more is written than there is room for.
            let is_read = unsafe {
                ReadFile(
                    self.pipe.as_raw_handle(),
                    part.as_mut_ptr(),
                    part.len() as u32,
                    &mut length,
                    ptr::null_mut(),
                )
            };
            if is_read != 0 && length > 0 {
                answer.extend(&part[..length as usize]);
                continue;
            }
            let error = io::Error::last_os_error();
            if is_read == 0 && error.raw_os_error() != Some(ERROR_NO_DATA as i32) {
                return Err(error);
            }
            if start.elapsed() > PATIENCE {
                return Err(io::ErrorKind::TimedOut.into());
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        Ok(Some(serde_json::from_slice(&answer)?))
    }

    fn connect(&mut self) -> io::Result<bool> {
        // SAFETY: the handle is open. Returns at once, because of PIPE_NOWAIT.
        let is_done = unsafe { ConnectNamedPipe(self.pipe.as_raw_handle(), ptr::null_mut()) } != 0;
        let error = io::Error::last_os_error();
        match error.raw_os_error().map(|code| code as u32) {
            // The first call only opens it for others.
            _ if is_done => return Ok(false),
            Some(ERROR_PIPE_CONNECTED) => {}
            Some(ERROR_PIPE_LISTENING) => {
                // SAFETY: the handle is open.
                let has_ended =
                    unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) } == WAIT_OBJECT_0;
                return if has_ended { Err(io::Error::other("it ended at once")) } else { Ok(false) };
            }
            _ => return Err(error),
        }
        let mut client = 0;
        // SAFETY: both handles are open.
        let is_ours = unsafe {
            GetNamedPipeClientProcessId(self.pipe.as_raw_handle(), &mut client) != 0
                && client == GetProcessId(self.process.as_raw_handle())
        };
        if !is_ours {
            return Err(io::Error::other("another program connected"));
        }
        self.is_connected = true;
        Ok(true)
    }
}

fn start_as_administrator(program: &Path, number: &str) -> io::Result<OwnedHandle> {
    let (verb, file, parameters) = (wide("runas"), wide(program), wide(number));
    // SAFETY: all texts end with 0 and live longer than the call. What isn't set is 0, which means that it isn't used.
    unsafe {
        let com = CoInitializeEx(ptr::null::<c_void>(), COINIT_APARTMENTTHREADED as u32);
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
            // Or the question could hide behind it.
            hwnd: GetForegroundWindow(),
            lpVerb: verb.as_ptr(),
            lpFile: file.as_ptr(),
            lpParameters: parameters.as_ptr(),
            nShow: SW_HIDE,
            ..Default::default()
        };
        let is_started = ShellExecuteExW(&mut info) != 0;
        let error = io::Error::last_os_error();
        if com >= 0 {
            CoUninitialize();
        }
        if !is_started {
            return Err(error); // the user may have said no
        }
        if info.hProcess.is_null() {
            return Err(io::Error::other("it can't be watched"));
        }
        Ok(OwnedHandle::from_raw_handle(info.hProcess))
    }
}
