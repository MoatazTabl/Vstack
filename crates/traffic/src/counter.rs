//! The helper itself, which runs as an administrator. Windows tells it about each packet: which program, and how long.

use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::{self, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};

use windows_sys::Win32::Foundation::{ERROR_SUCCESS, WAIT_OBJECT_0};
use windows_sys::Win32::Storage::FileSystem::{SECURITY_ANONYMOUS, SYNCHRONIZE};
use windows_sys::Win32::System::Diagnostics::Etw::{
    CONTROLTRACE_HANDLE, CloseTrace, ControlTraceW, EVENT_CONTROL_CODE_ENABLE_PROVIDER, EVENT_RECORD,
    EVENT_TRACE_CONTROL_STOP, EVENT_TRACE_LOGFILEW, EVENT_TRACE_PROPERTIES, EVENT_TRACE_REAL_TIME_MODE,
    EnableTraceEx2, OpenTraceW, PROCESS_TRACE_MODE_EVENT_RECORD, PROCESS_TRACE_MODE_REAL_TIME, ProcessTrace,
    StartTraceW, TRACE_LEVEL_INFORMATION, WNODE_FLAG_TRACED_GUID,
};
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW, WaitForSingleObject,
};
use windows_sys::core::GUID;

use crate::client::wide;
use crate::{Used, event};

/// Microsoft-Windows-Kernel-Network, and its events for IPv4 and IPv6.
const NETWORK: GUID = GUID::from_u128(0x7dd42a49_5329_4832_8dfd_43d979153a88);
const BOTH: u64 = 0x10 | 0x20;

/// Until the pipe ends.
pub fn answer_questions(pipe: &str) -> io::Result<()> {
    // Without rights for the other side: it must never be able to act as an administrator.
    let mut pipe =
        OpenOptions::new().read(true).write(true).security_qos_flags(SECURITY_ANONYMOUS).open(pipe)?;
    let _trace = Trace::start()?;
    let mut question = [0];
    loop {
        pipe.read_exact(&mut question)?;
        let used = sums().count();
        let mut answer = serde_json::to_vec(&used)?;
        answer.push(b'\n');
        pipe.write_all(&answer)?;
    }
}

static SUMS: LazyLock<Mutex<Sums>> = LazyLock::new(Mutex::default);

fn sums() -> MutexGuard<'static, Sums> {
    SUMS.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
struct Sums {
    processes: HashMap<u32, Process>,
    /// By program, also of those that have ended.
    programs: HashMap<String, (u64, u64)>,
}

struct Process {
    /// While this is open, Windows gives its number to no other.
    handle: Option<OwnedHandle>,
    program: Option<String>,
    has_ended: bool,
}

impl Sums {
    fn add(&mut self, packet: event::Packet) {
        let process = self.processes.entry(packet.process).or_insert_with(|| {
            let handle = open(packet.process);
            let program = path(packet.process, handle.as_ref());
            Process { handle, program, has_ended: false }
        });
        if let Some(program) = &process.program {
            if !self.programs.contains_key(program) {
                self.programs.insert(program.clone(), (0, 0));
            }
            if let Some(sum) = self.programs.get_mut(program) {
                sum.0 += packet.down;
                sum.1 += packet.up;
            }
        }
    }

    fn count(&mut self) -> Vec<Used> {
        // Packets arrive up to a second late, so one that has ended stays until the next time.
        self.processes.retain(|number, process| {
            // SAFETY: the handle is open.
            let is_over = |handle: &OwnedHandle| unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) };
            let has_ended = match &process.handle {
                Some(handle) => is_over(handle) == WAIT_OBJECT_0,
                None => *number != SYSTEM, // unknown, so look again
            };
            !has_ended || !std::mem::replace(&mut process.has_ended, true)
        });
        self.programs.iter().map(|(program, (down, up))| (program.clone(), *down, *up)).collect()
    }
}

/// Windows sends the events as long as this lives.
struct Trace {
    name: Vec<u16>,
    reader: Option<JoinHandle<()>>,
}

/// With room for the name, which Windows writes behind it.
#[repr(C)]
struct Settings {
    properties: EVENT_TRACE_PROPERTIES,
    name: [u16; 128],
}

impl Settings {
    fn new() -> Self {
        let mut properties = EVENT_TRACE_PROPERTIES::default();
        properties.Wnode.BufferSize = size_of::<Self>() as u32;
        properties.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
        properties.Wnode.ClientContext = 1; // the usual clock
        properties.LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
        properties.BufferSize = 64; // KB
        properties.MinimumBuffers = 8;
        properties.MaximumBuffers = 64;
        properties.FlushTimer = 1; // second
        properties.LoggerNameOffset = std::mem::offset_of!(Self, name) as u32;
        Self { properties, name: [0; 128] }
    }
}

fn check(result: u32) -> io::Result<()> {
    if result == ERROR_SUCCESS { Ok(()) } else { Err(io::Error::from_raw_os_error(result as i32)) }
}

impl Trace {
    fn start() -> io::Result<Self> {
        let mut session = 0;
        // SAFETY: only writes the number.
        if unsafe { ProcessIdToSessionId(std::process::id(), &mut session) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // Each user who is logged in has another one.
        let mut trace = Self { name: wide(format!("Vstack network use {session}")), reader: None };
        // It goes on if a helper was killed.
        trace.stop();
        let (mut settings, mut handle) = (Settings::new(), CONTROLTRACE_HANDLE::default());
        // SAFETY: the name ends with 0, and the settings tell their size, with the room for the name.
        check(unsafe { StartTraceW(&mut handle, trace.name.as_ptr(), (&raw mut settings).cast()) })?;
        // SAFETY: the trace was just started. If there is an error, it ends when `trace` is dropped.
        check(unsafe {
            let level = TRACE_LEVEL_INFORMATION as u8;
            EnableTraceEx2(
                handle,
                &NETWORK,
                EVENT_CONTROL_CODE_ENABLE_PROVIDER,
                level,
                BOTH,
                0,
                0,
                ptr::null(),
            )
        })?;
        let mut file = EVENT_TRACE_LOGFILEW { LoggerName: trace.name.as_mut_ptr(), ..Default::default() };
        file.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
        file.Anonymous2.EventRecordCallback = Some(hear);
        // SAFETY: the name lives as long as the trace.
        let reader = unsafe { OpenTraceW(&mut file) };
        if reader.Value == u64::MAX {
            return Err(io::Error::last_os_error());
        }
        trace.reader = Some(thread::spawn(move || {
            // SAFETY: it is open, and closed once. This returns when the trace is stopped.
            unsafe {
                ProcessTrace(&reader, 1, ptr::null(), ptr::null());
                CloseTrace(reader);
            }
        }));
        Ok(trace)
    }

    fn stop(&self) {
        let mut settings = Settings::new();
        // SAFETY: as in `start`. An error means that there is none.
        unsafe {
            let any = CONTROLTRACE_HANDLE::default();
            ControlTraceW(any, self.name.as_ptr(), (&raw mut settings).cast(), EVENT_TRACE_CONTROL_STOP);
        }
    }
}

impl Drop for Trace {
    fn drop(&mut self) {
        self.stop();
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

unsafe extern "system" fn hear(record: *mut EVENT_RECORD) {
    // SAFETY: Windows gives a whole one, whose data has this length.
    let (number, data) = unsafe {
        let record = &*record;
        if record.UserData.is_null() {
            return;
        }
        let data = std::slice::from_raw_parts(record.UserData.cast::<u8>(), record.UserDataLength.into());
        (record.EventHeader.EventDescriptor.Id, data)
    };
    if let Some(packet) = event::read(number, data) {
        sums().add(packet);
    }
}

/// Windows itself, such as shared folders. It has no file.
const SYSTEM: u32 = 4;

fn open(process: u32) -> Option<OwnedHandle> {
    // SAFETY: the handle is closed by its owner.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE, 0, process);
        (!handle.is_null()).then(|| OwnedHandle::from_raw_handle(handle))
    }
}

fn path(process: u32, handle: Option<&OwnedHandle>) -> Option<String> {
    if process == SYSTEM {
        return Some("System".into());
    }
    let mut path = vec![0; 32 << 10];
    let mut length = path.len() as u32;
    // SAFETY: the handle is open, and the length is that of the buffer.
    let is_known =
        unsafe { QueryFullProcessImageNameW(handle?.as_raw_handle(), 0, path.as_mut_ptr(), &mut length) }
            != 0;
    is_known.then(|| String::from_utf16_lossy(&path[..length as usize]))
}

pub(crate) fn program_of(process: u32) -> Option<String> {
    path(process, open(process).as_ref())
}
