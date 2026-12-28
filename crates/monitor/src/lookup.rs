//! Local ports for the process list, and on-demand lookup by port or open path.

use std::collections::{BTreeSet, HashMap};
use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use vstack_logic::tr;

use crate::Program;

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Lookup {
    pub number: u32,
    query: Query,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Query {
    Port(u16),
    Path(PathBuf),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Matches {
    pub programs: HashMap<(u32, u64), String>,
    pub ports: Ports,
    pub partial: bool,
    pub error: Option<String>,
}

pub type Ports = HashMap<(u32, u64), BTreeSet<u16>>;

pub fn local_ports(programs: &[Program]) -> Ports {
    let mut found = Found::default();
    // Keep any records the platform could read, even if a later table is unavailable.
    let _ = platform::port(None, programs, &mut found);
    programs
        .iter()
        .filter_map(|program| Some(((program.id, program.started), found.ports.remove(&program.id)?)))
        .collect()
}

fn matches_port(query: Option<u16>, local: u16, remote: u16) -> bool {
    local != 0 && query.is_none_or(|port| port == local || port == remote)
}

const LISTEN: u8 = 1;
const CONNECTED: u8 = 2;
const UDP: u8 = 4;
const OPEN: u8 = 8;

#[derive(Default)]
struct Found {
    roles: HashMap<u32, u8>,
    ports: HashMap<u32, BTreeSet<u16>>,
    partial: bool,
}

impl Found {
    fn add(&mut self, id: u32, role: u8) {
        *self.roles.entry(id).or_default() |= role;
    }

    fn socket(&mut self, id: u32, role: u8, local: u16, remote: u16) {
        self.add(id, role);
        self.ports.entry(id).or_default().extend([local, remote].into_iter().filter(|port| *port != 0));
    }
}

impl Lookup {
    pub fn find(&self, programs: &[Program]) -> Matches {
        let mut found = Found::default();
        let result = match &self.query {
            Query::Port(0) => Err(io::ErrorKind::InvalidInput.into()),
            Query::Port(port) => platform::port(Some(*port), programs, &mut found),
            Query::Path(path) if path.is_absolute() => {
                path.canonicalize().and_then(|path| platform::path(&path, programs, &mut found))
            }
            Query::Path(_) => Err(io::ErrorKind::InvalidInput.into()),
        };
        let mut matches = Matches::default();
        if let Err(error) = result {
            matches.error = Some(
                match error.kind() {
                    io::ErrorKind::NotFound => tr!("The file or folder could not be found."),
                    io::ErrorKind::PermissionDenied => tr!("Permission denied."),
                    _ => tr!("The lookup could not be completed."),
                }
                .into(),
            );
            return matches;
        }
        for program in programs {
            let Some(roles) = found.roles.remove(&program.id) else { continue };
            let mut labels = Vec::new();
            if roles & LISTEN != 0 {
                labels.push(tr!("Listening"));
            }
            if roles & CONNECTED != 0 {
                labels.push(tr!("Connected"));
            }
            if roles & UDP != 0 {
                labels.push("UDP");
            }
            if roles & OPEN != 0 {
                labels.push(tr!("Open"));
            }
            let key = (program.id, program.started);
            matches.programs.insert(key, labels.join(" · "));
            if let Some(ports) = found.ports.remove(&program.id) {
                matches.ports.insert(key, ports);
            }
        }
        matches.partial = found.partial || !found.roles.is_empty();
        matches
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use std::fs;
    use std::os::unix::fs::MetadataExt;

    fn sockets(text: &str, port: Option<u16>, udp: bool, sockets: &mut HashMap<String, (u8, u16, u16)>) {
        let endpoint = |text: &str| {
            text.rsplit_once(':').and_then(|(_, number)| u16::from_str_radix(number, 16).ok()).unwrap_or(0)
        };
        for line in text.lines().skip(1) {
            let mut fields = line.split_whitespace().skip(1);
            let (Some(local), Some(remote), Some(state), Some(inode)) =
                (fields.next(), fields.next(), fields.next(), fields.nth(5))
            else {
                continue;
            };
            let (local, remote) = (endpoint(local), endpoint(remote));
            let role = match state {
                _ if udp && matches_port(port, local, 0) => UDP,
                "0A" if !udp && matches_port(port, local, 0) => LISTEN,
                "01" if !udp && matches_port(port, local, remote) => CONNECTED,
                _ => continue,
            };
            if inode != "0" {
                sockets.insert(
                    format!("socket:[{inode}]"),
                    (role, local, if port.is_some() { remote } else { 0 }),
                );
            }
        }
    }

    fn descriptors(
        programs: &[Program],
        found: &mut Found,
        mut visit: impl FnMut(&mut Found, u32, &Path, &Path),
    ) {
        for program in programs {
            let directory = format!("/proc/{}/fd", program.id);
            let files = match fs::read_dir(directory) {
                Ok(files) => files,
                Err(error) => {
                    found.partial |= error.kind() != io::ErrorKind::NotFound;
                    continue;
                }
            };
            for entry in files.flatten() {
                let file = entry.path();
                match fs::read_link(&file) {
                    Ok(link) => visit(found, program.id, &file, &link),
                    Err(error) => found.partial |= error.kind() != io::ErrorKind::NotFound,
                }
            }
        }
    }

    pub fn port(port: Option<u16>, programs: &[Program], found: &mut Found) -> io::Result<()> {
        let mut table = HashMap::new();
        for name in ["tcp", "tcp6", "udp", "udp6"] {
            match fs::read_to_string(format!("/proc/net/{name}")) {
                Ok(text) => sockets(&text, port, name.starts_with("udp"), &mut table),
                Err(error) if error.kind() == io::ErrorKind::NotFound && name.ends_with('6') => {}
                Err(error) => return Err(error),
            }
        }
        if !table.is_empty() {
            descriptors(programs, found, |found, id, _, link| {
                if let Some(&(role, local, remote)) = link.to_str().and_then(|key| table.get(key)) {
                    found.socket(id, role, local, remote);
                }
            });
        }
        Ok(())
    }

    pub fn path(path: &Path, programs: &[Program], found: &mut Found) -> io::Result<()> {
        let target = path.metadata()?;
        let matches = |file: &Path, link: &Path| {
            link.is_absolute()
                && (target.is_dir() && link.starts_with(path)
                    || file
                        .metadata()
                        .is_ok_and(|meta| meta.dev() == target.dev() && meta.ino() == target.ino()))
        };
        descriptors(programs, found, |found, id, file, link| {
            if matches(file, link) {
                found.add(id, OPEN);
            }
        });
        for program in programs {
            let cwd = PathBuf::from(format!("/proc/{}/cwd", program.id));
            if fs::read_link(&cwd).is_ok_and(|link| matches(&cwd, &link)) || program.file.starts_with(path) {
                found.add(program.id, OPEN);
            }
        }
        Ok(())
    }

    #[test]
    fn ports_use_both_ends_and_ignore_closed_connections() {
        let mut table = HashMap::new();
        sockets(
            "header\n0: 0:1F90 0:0000 0A 0 0 0 0 0 42\n1: 0:1234 0:1F90 01 0 0 0 0 0 43\n2: 0:1F90 0:0000 06 0 0 0 0 0 44",
            Some(8080),
            false,
            &mut table,
        );
        assert_eq!(
            table,
            HashMap::from([
                ("socket:[42]".into(), (LISTEN, 8080, 0)),
                ("socket:[43]".into(), (CONNECTED, 4660, 8080))
            ])
        );
    }

    #[test]
    fn finds_actual_sockets_and_open_files_by_program() {
        use std::net::{TcpListener, TcpStream, UdpSocket};

        let program = Program { id: std::process::id(), started: 10, ..Program::default() };
        let key = (program.id, program.started);
        let query = |query| Lookup { number: 1, query }.find(std::slice::from_ref(&program));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let _client = TcpStream::connect(address).unwrap();
        let _accepted = listener.accept().unwrap();
        let _udp = UdpSocket::bind(address).unwrap();
        let found = query(Query::Port(address.port()));
        assert_eq!(found.programs[&key], "Listening · Connected · UDP");
        let expected = BTreeSet::from([address.port(), _client.local_addr().unwrap().port()]);
        assert_eq!(found.ports[&key], expected);
        let extra = UdpSocket::bind("127.0.0.1:0").unwrap();
        let mut expected = expected;
        expected.insert(extra.local_addr().unwrap().port());
        assert_eq!(local_ports(std::slice::from_ref(&program))[&key], expected);

        let path = std::env::temp_dir().join(format!("vstack-open-{}", program.id));
        fs::create_dir(&path).unwrap();
        let file = path.join("a file.txt");
        let open = fs::File::create_new(&file).unwrap();
        assert!(query(Query::Path(file.clone())).programs.contains_key(&key));
        assert!(query(Query::Path(path.clone())).programs.contains_key(&key));
        drop(open);
        assert!(query(Query::Path(file.clone())).programs.is_empty());
        fs::remove_file(file).unwrap();
        fs::remove_dir(path).unwrap();
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use std::process::Command;

    fn read(
        args: &[&str],
        found: &mut Found,
        mut visit: impl FnMut(&mut Found, u32, &str, &str),
    ) -> io::Result<()> {
        let output = Command::new("/usr/sbin/lsof").args(["-nP", "-F0pftnT"]).args(args).output()?;
        if !output.status.success() && output.status.code() != Some(1) {
            return Err(io::ErrorKind::Other.into());
        }
        found.partial |= !output.stderr.is_empty();
        let mut id = 0;
        let mut name = "";
        for raw in output.stdout.split(|byte| *byte == 0) {
            let Ok(field) = std::str::from_utf8(raw) else {
                found.partial = true;
                continue;
            };
            let field = field.trim_start_matches('\n');
            if let Some(pid) = field.strip_prefix('p') {
                id = pid.parse().unwrap_or_default();
            } else if field.starts_with('f') {
                name = "";
            } else if let Some(value) = field.strip_prefix('n') {
                name = value;
                visit(found, id, name, "");
            } else if let Some(state) = field.strip_prefix("TST=") {
                visit(found, id, name, state);
            }
        }
        Ok(())
    }

    pub fn port(port: Option<u16>, _: &[Program], found: &mut Found) -> io::Result<()> {
        let number =
            |endpoint: &str| endpoint.rsplit_once(':').and_then(|(_, port)| port.parse().ok()).unwrap_or(0);
        let filter = |protocol: &str| {
            port.map_or_else(|| format!("-i{protocol}"), |port| format!("-i{protocol}:{port}"))
        };
        read(&[&filter("TCP")], found, |found, id, name, state| {
            let (local, remote) = name.split_once("->").unwrap_or((name, ""));
            let (local, remote) = (number(local), number(remote));
            match state {
                "LISTEN" if matches_port(port, local, 0) => found.socket(id, LISTEN, local, 0),
                "ESTABLISHED" if matches_port(port, local, remote) => {
                    found.socket(id, CONNECTED, local, if port.is_some() { remote } else { 0 })
                }
                _ => {}
            }
        })?;
        read(&[&filter("UDP")], found, |found, id, name, _| {
            let (local, remote) = name.split_once("->").unwrap_or((name, ""));
            let local = number(local);
            if matches_port(port, local, 0) {
                found.socket(id, UDP, local, if port.is_some() { number(remote) } else { 0 });
            }
        })
    }

    pub fn path(path: &Path, _: &[Program], found: &mut Found) -> io::Result<()> {
        // Inspect open files, without walking a whole disk when a folder is dropped.
        read(&[], found, |found, id, name, _| {
            if Path::new(name).starts_with(path) {
                found.add(id, OPEN);
            }
        })
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_MORE_DATA};
    use windows_sys::Win32::NetworkManagement::IpHelper::*;
    use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};
    use windows_sys::Win32::System::RestartManager::*;

    fn table<T: Copy>(read: impl Fn(*mut std::ffi::c_void, &mut u32) -> u32) -> io::Result<Vec<T>> {
        let mut size = 0;
        let mut buffer = Vec::<u32>::new();
        for _ in 0..4 {
            let pointer = if buffer.is_empty() { null_mut() } else { buffer.as_mut_ptr().cast() };
            match read(pointer, &mut size) {
                ERROR_INSUFFICIENT_BUFFER => buffer.resize((size as usize).div_ceil(4), 0),
                0 => {
                    // The four owner-PID tables have a DWORD count followed by fixed-size rows.
                    let count = buffer.first().copied().unwrap_or_default() as usize;
                    if count > buffer.len().saturating_sub(1) * 4 / size_of::<T>() {
                        return Err(io::ErrorKind::InvalidData.into());
                    }
                    let rows = buffer.as_ptr().wrapping_add(1).cast::<T>();
                    // SAFETY: the caller pairs each API and address family with its exact POD row type.
                    return Ok((0..count).map(|i| unsafe { rows.add(i).read_unaligned() }).collect());
                }
                code => return Err(io::Error::from_raw_os_error(code as i32)),
            }
        }
        Err(io::ErrorKind::Interrupted.into())
    }

    pub fn port(port: Option<u16>, _: &[Program], found: &mut Found) -> io::Result<()> {
        let number = |value: u32| u16::from_be(value as u16);
        macro_rules! read {
            ($family:expr, $tcp:ty, $udp:ty) => {{
                // SAFETY: table supplies a writable buffer of the requested size, or null for sizing.
                let tcp = table::<$tcp>(|ptr, size| unsafe {
                    GetExtendedTcpTable(ptr, size, 0, $family.into(), TCP_TABLE_OWNER_PID_ALL, 0)
                })?;
                for row in tcp {
                    let local = number(row.dwLocalPort);
                    let remote = number(row.dwRemotePort);
                    if row.dwState as i32 == MIB_TCP_STATE_LISTEN && matches_port(port, local, 0) {
                        found.socket(row.dwOwningPid, LISTEN, local, 0);
                    } else if row.dwState as i32 == MIB_TCP_STATE_ESTAB && matches_port(port, local, remote) {
                        found.socket(
                            row.dwOwningPid,
                            CONNECTED,
                            local,
                            if port.is_some() { remote } else { 0 },
                        );
                    }
                }
                // SAFETY: as above, for the corresponding UDP table.
                let udp = table::<$udp>(|ptr, size| unsafe {
                    GetExtendedUdpTable(ptr, size, 0, $family.into(), UDP_TABLE_OWNER_PID, 0)
                })?;
                for row in udp {
                    let local = number(row.dwLocalPort);
                    if matches_port(port, local, 0) {
                        found.socket(row.dwOwningPid, UDP, local, 0);
                    }
                }
            }};
        }
        read!(AF_INET, MIB_TCPROW_OWNER_PID, MIB_UDPROW_OWNER_PID);
        read!(AF_INET6, MIB_TCP6ROW_OWNER_PID, MIB_UDP6ROW_OWNER_PID);
        Ok(())
    }

    fn check(code: u32) -> io::Result<()> {
        if code == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(code as i32)) }
    }

    pub fn path(path: &Path, _: &[Program], found: &mut Found) -> io::Result<()> {
        // shortcut: Restart Manager checks files only, up to 2048 pending paths. Use a handle
        // inventory if Windows adds a supported way to query directory handles directly.
        found.partial = path.is_dir();
        let mut files = Vec::new();
        let mut pending = vec![path.to_path_buf()];
        while let Some(item) = pending.pop() {
            if item.is_dir() {
                for entry in item.read_dir()? {
                    let entry = entry?;
                    if files.len() + pending.len() >= 2048 {
                        break;
                    }
                    if !entry.file_type()?.is_symlink() {
                        pending.push(entry.path());
                    }
                }
            } else {
                files.push(item.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>());
            }
        }
        if files.is_empty() {
            return Ok(());
        }
        let names: Vec<_> = files.iter().map(|file| file.as_ptr()).collect();
        let mut session = 0;
        let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
        // SAFETY: the output key includes room for its terminator. The session is always ended below.
        check(unsafe { RmStartSession(&mut session, 0, key.as_mut_ptr()) })?;
        let result = (|| {
            // SAFETY: each name is terminated and its backing vector stays alive throughout the call.
            check(unsafe {
                RmRegisterResources(session, names.len() as u32, names.as_ptr(), 0, null(), 0, null())
            })?;
            let mut processes = Vec::<RM_PROCESS_INFO>::new();
            let (mut needed, mut reasons) = (0, 0);
            for _ in 0..4 {
                let mut count = processes.len() as u32;
                let ptr = if count == 0 { null_mut() } else { processes.as_mut_ptr() };
                // SAFETY: count is the number of initialized records in the writable buffer.
                let code = unsafe { RmGetList(session, &mut needed, &mut count, ptr, &mut reasons) };
                if code == ERROR_MORE_DATA {
                    processes.resize(needed as usize, RM_PROCESS_INFO::default());
                    continue;
                }
                check(code)?;
                for info in processes.iter().take(count as usize) {
                    found.add(info.Process.dwProcessId, OPEN);
                }
                return Ok(());
            }
            Err(io::ErrorKind::Interrupted.into())
        })();
        // SAFETY: this session was started above and has no other users.
        let end = unsafe { RmEndSession(session) };
        result.and_then(|()| check(end))
    }
}
