//! The helper itself, which runs as an administrator.

use std::collections::HashMap;
use std::ffi::c_void;
use std::fs::OpenOptions;
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr;

use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, GetPerTcp6ConnectionEStats, GetPerTcpConnectionEStats, MIB_TCP_STATE_ESTAB,
    MIB_TCP6ROW, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_LH, MIB_TCPROW_OWNER_PID, SetPerTcp6ConnectionEStats,
    SetPerTcpConnectionEStats, TCP_ESTATS_DATA_ROD_v0, TCP_ESTATS_DATA_RW_v0,
    TCP_TABLE_OWNER_PID_CONNECTIONS, TcpConnectionEstatsData,
};
use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};
use windows_sys::Win32::Storage::FileSystem::SECURITY_ANONYMOUS;
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};

use crate::Used;

/// Until the pipe ends.
pub fn answer_questions(pipe: &str) -> io::Result<()> {
    // Without rights for the other side: it must never be able to act as an administrator.
    let mut pipe =
        OpenOptions::new().read(true).write(true).security_qos_flags(SECURITY_ANONYMOUS).open(pipe)?;
    let mut counter = Counter::default();
    let mut question = [0];
    loop {
        pipe.read_exact(&mut question)?;
        let mut answer = serde_json::to_vec(&counter.count())?;
        answer.push(b'\n');
        pipe.write_all(&answer)?;
    }
}

/// A connection, the way Windows wants to hear about it.
#[derive(Clone, Copy)]
enum Row {
    V4(MIB_TCPROW_LH),
    V6(MIB_TCP6ROW),
}

/// Both ends, and the process.
type Key = (IpAddr, u32, IpAddr, u32, u32);

struct Known {
    row: Row,
    /// The path of its program, if that is known.
    program: Option<String>,
    down: u64,
    up: u64,
    /// Whether nobody counted this before.
    is_ours: bool,
}

#[derive(Default)]
struct Counter {
    known: HashMap<Key, Known>,
    /// By program, also over connections that are closed by now.
    sums: HashMap<String, (u64, u64)>,
}

impl Counter {
    fn count(&mut self) -> Vec<Used> {
        let mut open = HashMap::new();
        for (key, row) in rows() {
            let known = self.known.remove(&key).or_else(|| begin(row, key.4));
            let Some(mut known) = known else { continue };
            if let Some((down, up)) = row.bytes()
                && let Some(program) = &known.program
            {
                let sum = self.sums.entry(program.clone()).or_default();
                sum.0 += down.saturating_sub(known.down);
                sum.1 += up.saturating_sub(known.up);
                (known.down, known.up) = (down, up);
            }
            open.insert(key, known);
        }
        self.known = open;
        self.sums.iter().map(|(program, (down, up))| (program.clone(), *down, *up)).collect()
    }
}

impl Drop for Counter {
    fn drop(&mut self) {
        for known in self.known.values().filter(|known| known.is_ours) {
            known.row.set_counted(false);
        }
    }
}

/// Windows only counts for a connection once somebody wants that.
fn begin(row: Row, process: u32) -> Option<Known> {
    let is_ours = !row.is_counted()?;
    if is_ours && !row.set_counted(true) {
        return None;
    }
    let (down, up) = row.bytes().unwrap_or_default();
    Some(Known { row, program: program_of(process), down, up, is_ours })
}

fn size<T>() -> u32 {
    size_of::<T>() as u32
}

impl Row {
    fn is_counted(&self) -> Option<bool> {
        let mut settings = TCP_ESTATS_DATA_RW_v0::default();
        let to = (&raw mut settings).cast::<u8>();
        let length = size::<TCP_ESTATS_DATA_RW_v0>();
        let (none, kind) = (ptr::null_mut(), TcpConnectionEstatsData);
        // SAFETY: the row is a whole one, and only as much is written as there is room for.
        let result = unsafe {
            match self {
                Self::V4(row) => GetPerTcpConnectionEStats(row, kind, to, 0, length, none, 0, 0, none, 0, 0),
                Self::V6(row) => GetPerTcp6ConnectionEStats(row, kind, to, 0, length, none, 0, 0, none, 0, 0),
            }
        };
        (result == NO_ERROR).then_some(settings.EnableCollection as u8 != 0)
    }

    fn set_counted(&self, on: bool) -> bool {
        let settings = TCP_ESTATS_DATA_RW_v0 { EnableCollection: on as _ };
        let from = (&raw const settings).cast::<u8>();
        let length = size::<TCP_ESTATS_DATA_RW_v0>();
        // SAFETY: both are whole, and only read.
        let result = unsafe {
            match self {
                Self::V4(row) => SetPerTcpConnectionEStats(row, TcpConnectionEstatsData, from, 0, length, 0),
                Self::V6(row) => SetPerTcp6ConnectionEStats(row, TcpConnectionEstatsData, from, 0, length, 0),
            }
        };
        result == NO_ERROR
    }

    /// Received and sent.
    fn bytes(&self) -> Option<(u64, u64)> {
        let mut data = TCP_ESTATS_DATA_ROD_v0::default();
        let to = (&raw mut data).cast::<u8>();
        let length = size::<TCP_ESTATS_DATA_ROD_v0>();
        let (none, kind) = (ptr::null_mut(), TcpConnectionEstatsData);
        // SAFETY: as in `is_counted`.
        let result = unsafe {
            match self {
                Self::V4(row) => GetPerTcpConnectionEStats(row, kind, none, 0, 0, none, 0, 0, to, 0, length),
                Self::V6(row) => GetPerTcp6ConnectionEStats(row, kind, none, 0, 0, none, 0, 0, to, 0, length),
            }
        };
        (result == NO_ERROR).then_some((data.DataBytesIn, data.DataBytesOut))
    }
}

/// All open connections to other computers.
fn rows() -> Vec<(Key, Row)> {
    let mut found = Vec::new();
    for row in table::<MIB_TCPROW_OWNER_PID>(AF_INET.into()) {
        // The bytes are in the order of the network already.
        let address = |address: u32| IpAddr::from(Ipv4Addr::from(address.to_ne_bytes()));
        let (own, other) = (address(row.dwLocalAddr), address(row.dwRemoteAddr));
        if row.dwState != MIB_TCP_STATE_ESTAB as u32 || other.is_loopback() || own == other {
            continue;
        }
        let mut same = MIB_TCPROW_LH {
            dwLocalAddr: row.dwLocalAddr,
            dwLocalPort: row.dwLocalPort,
            dwRemoteAddr: row.dwRemoteAddr,
            dwRemotePort: row.dwRemotePort,
            ..Default::default()
        };
        same.Anonymous.dwState = row.dwState;
        found.push(((own, row.dwLocalPort, other, row.dwRemotePort, row.dwOwningPid), Row::V4(same)));
    }
    for row in table::<MIB_TCP6ROW_OWNER_PID>(AF_INET6.into()) {
        let (own, other) =
            (Ipv6Addr::from(row.ucLocalAddr).to_canonical(), Ipv6Addr::from(row.ucRemoteAddr).to_canonical());
        if row.dwState != MIB_TCP_STATE_ESTAB as u32 || other.is_loopback() || own == other {
            continue;
        }
        let mut same = MIB_TCP6ROW {
            State: MIB_TCP_STATE_ESTAB,
            dwLocalScopeId: row.dwLocalScopeId,
            dwLocalPort: row.dwLocalPort,
            dwRemoteScopeId: row.dwRemoteScopeId,
            dwRemotePort: row.dwRemotePort,
            ..Default::default()
        };
        same.LocalAddr.u.Byte = row.ucLocalAddr;
        same.RemoteAddr.u.Byte = row.ucRemoteAddr;
        found.push(((own, row.dwLocalPort, other, row.dwRemotePort, row.dwOwningPid), Row::V6(same)));
    }
    found
}

/// `T` has to be the row that Windows uses for this family.
fn table<T: Copy>(family: u32) -> Vec<T> {
    let mut length = 0;
    // For alignment. Starts with the number of rows.
    let mut buffer: Vec<u32> = Vec::new();
    loop {
        let to = if buffer.is_empty() { ptr::null_mut() } else { buffer.as_mut_ptr().cast::<c_void>() };
        // SAFETY: `length` is the size of the buffer, and is 0 for none.
        let result =
            unsafe { GetExtendedTcpTable(to, &mut length, 0, family, TCP_TABLE_OWNER_PID_CONNECTIONS, 0) };
        match result {
            NO_ERROR if !buffer.is_empty() => break,
            // There may be more the next time.
            ERROR_INSUFFICIENT_BUFFER => buffer = vec![0; length as usize / 4 + 256],
            _ => return Vec::new(),
        }
        length = (buffer.len() * 4) as u32;
    }
    let count = (buffer[0] as usize).min((buffer.len() - 1) * 4 / size_of::<T>());
    // SAFETY: the rows come after their number, all their parts are aligned like that, and there is room for so many.
    unsafe { std::slice::from_raw_parts(buffer.as_ptr().add(1).cast::<T>(), count) }.to_vec()
}

pub(crate) fn program_of(process: u32) -> Option<String> {
    if process == 4 {
        return Some("System".into()); // Windows itself, such as shared folders. It has no file.
    }
    // SAFETY: the handle is closed by its owner, and the length is that of the buffer.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
        if handle.is_null() {
            return None;
        }
        let handle = OwnedHandle::from_raw_handle(handle);
        let mut path = vec![0; 32 << 10];
        let mut length = path.len() as u32;
        let is_known =
            QueryFullProcessImageNameW(handle.as_raw_handle(), 0, path.as_mut_ptr(), &mut length) != 0;
        is_known.then(|| String::from_utf16_lossy(&path[..length as usize]))
    }
}
