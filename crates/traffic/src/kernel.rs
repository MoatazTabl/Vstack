//! Counts in Linux' kernel, with a small program (eBPF) that it runs for each packet of a socket. That only adds up
//! lengths, and never looks at what is in a packet or where it goes. It ends with ours.

use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};

use crate::Row;

/// More sockets than this between two looks push out those that were quiet for the longest.
const SOCKETS: u32 = 16 << 10;
/// How many are fetched at once. More than can be in one bucket of the kernel's table.
const PART: usize = 1 << 10;

// From `linux/bpf.h`.
const MAP_CREATE: i64 = 0;
const PROGRAM_LOAD: i64 = 5;
const TAKE_BATCH: i64 = 25;
const LINK_CREATE: i64 = 28;
const LRU_HASH: u32 = 9;
const CGROUP_SKB: u32 = 8;
const INGRESS: u32 = 0;
const EGRESS: u32 = 1;

/// What the kernel keeps for each socket. `code` has these places too.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Sum {
    down: u64,
    up: u64,
    group: u64,
    user: u32,
    _unused: u32,
}

pub struct Counter {
    sums: OwnedFd,
    /// The kernel stops counting when these are closed.
    _links: [OwnedFd; 2],
}

/// The argument of the system call: a number of bytes at each of these places. The kernel may change it, also if there
/// is an error.
fn call(command: i64, parts: &[(usize, &[u8])]) -> (io::Result<i32>, [u8; 128]) {
    #[repr(align(8))]
    struct Argument([u8; 128]);
    let mut argument = Argument([0; 128]);
    for (at, bytes) in parts {
        argument.0[*at..at + bytes.len()].copy_from_slice(bytes);
    }
    // SAFETY: the size is right, and all pointers in it are to what outlives the call and has the size that is told.
    let result = unsafe { libc::syscall(libc::SYS_bpf, command, argument.0.as_mut_ptr(), argument.0.len()) };
    let result = if result < 0 { Err(io::Error::last_os_error()) } else { Ok(result as i32) };
    (result, argument.0)
}

fn open(command: i64, parts: &[(usize, &[u8])]) -> io::Result<OwnedFd> {
    let file = call(command, parts).0?;
    // SAFETY: the kernel just opened it for us.
    Ok(unsafe { OwnedFd::from_raw_fd(file) })
}

fn address<T>(of: *const T) -> [u8; 8] {
    (of as u64).to_ne_bytes()
}

impl Counter {
    /// Needs CAP_BPF and CAP_NET_ADMIN.
    pub fn start() -> io::Result<Self> {
        let (key, value) = (size_of::<u64>() as u32, size_of::<Sum>() as u32);
        let sums = open(
            MAP_CREATE,
            &[
                (0, &LRU_HASH.to_ne_bytes()),
                (4, &key.to_ne_bytes()),
                (8, &value.to_ne_bytes()),
                (12, &SOCKETS.to_ne_bytes()),
                (28, b"vstack_traffic"),
            ],
        )?;
        let all = File::open("/sys/fs/cgroup")?;
        let link = |direction: u32| {
            let code = code(sums.as_raw_fd(), if direction == INGRESS { 0 } else { 8 });
            let program = open(
                PROGRAM_LOAD,
                &[
                    (0, &CGROUP_SKB.to_ne_bytes()),
                    (4, &(code.len() as u32).to_ne_bytes()),
                    (8, &address(code.as_ptr())),
                    (16, &address(c"".as_ptr())), // it uses nothing that wants a license
                    (48, b"vstack_traffic"),
                    (68, &direction.to_ne_bytes()),
                ],
            )?;
            let (program, all) = (program.as_raw_fd().to_ne_bytes(), all.as_raw_fd().to_ne_bytes());
            open(LINK_CREATE, &[(0, &program), (4, &all), (8, &direction.to_ne_bytes())])
        };
        let links = [link(INGRESS)?, link(EGRESS)?];
        Ok(Self { sums, _links: links })
    }

    /// What was carried since the last time.
    pub fn take(&mut self) -> io::Result<Vec<Row>> {
        let mut rows = Vec::new();
        let (mut sockets, mut sums) = (vec![0_u64; PART], vec![Sum::default(); PART]);
        let (mut place, mut next) = (0_u64, 0_u64);
        let mut is_first = true;
        loop {
            let from = if is_first { [0; 8] } else { address(&raw const place) };
            let (result, argument) = call(
                TAKE_BATCH,
                &[
                    (0, &from),
                    (8, &address(&raw mut next)),
                    (16, &address(sockets.as_mut_ptr())),
                    (24, &address(sums.as_mut_ptr())),
                    (32, &(PART as u32).to_ne_bytes()),
                    (36, &self.sums.as_raw_fd().to_ne_bytes()),
                ],
            );
            let is_last = match result {
                Ok(_) => false,
                Err(error) if error.raw_os_error() == Some(libc::ENOENT) => true,
                Err(error) => return Err(error),
            };
            let count = argument[32..36].try_into().map_or(0, u32::from_ne_bytes) as usize;
            let found = sockets.iter().zip(&sums).take(count);
            rows.extend(found.map(|(socket, sum)| Row {
                socket: *socket,
                group: sum.group,
                user: sum.user.into(),
                down: sum.down,
                up: sum.up,
            }));
            if is_last {
                return Ok(rows);
            }
            // SAFETY: written by the kernel, and a number either way.
            place = unsafe { (&raw const next).read_volatile() };
            is_first = false;
        }
    }
}

/// One instruction. See "BPF Instruction Set Architecture" in the documentation of the kernel.
#[repr(C)]
#[derive(Clone, Copy)]
struct Step {
    code: u8,
    /// The target in the lower half, and the source in the upper one.
    registers: u8,
    offset: i16,
    value: i32,
}

const fn step(code: u8, to: u8, from: u8, offset: i16, value: i32) -> Step {
    Step {
        code,
        registers: if cfg!(target_endian = "little") { to | from << 4 } else { to << 4 | from },
        offset,
        value,
    }
}

/// Adds the length of a packet to the sum of its socket, `place` bytes into that:
///
/// ```c
/// if (skb->ifindex == 1) return 1; // stays inside the computer
/// u64 socket = bpf_get_socket_cookie(skb);
/// if (!socket) return 1;
/// struct sum *sum = bpf_map_lookup_elem(&sums, &socket);
/// if (!sum) {
///     struct sum new = {0, 0, bpf_skb_cgroup_id(skb), bpf_get_socket_uid(skb), 0};
///     bpf_map_update_elem(&sums, &socket, &new, BPF_NOEXIST);
///     sum = bpf_map_lookup_elem(&sums, &socket);
///     if (!sum) return 1;
/// }
/// __sync_fetch_and_add(&sum->down, skb->len);
/// return 1; // let it through
/// ```
fn code(sums: RawFd, place: i16) -> [Step; 41] {
    const LOAD_32: u8 = 0x61;
    const STORE_32: u8 = 0x63;
    const STORE_64: u8 = 0x7b;
    const STORE_VALUE_64: u8 = 0x7a;
    const COPY: u8 = 0xbf;
    const SET: u8 = 0xb7;
    const ADD: u8 = 0x07;
    const IF_EQUAL: u8 = 0x15;
    const IF_NOT: u8 = 0x55;
    const ADD_TO_MEMORY: u8 = 0xdb;
    const CALL: u8 = 0x85;
    const EXIT: u8 = 0x95;
    // The table takes two steps, the first with its number.
    let table = step(0x18, 1, 1, 0, sums);
    let rest = step(0, 0, 0, 0, 0);
    // The socket is 8 bytes below the end of the stack, and a new sum 48.
    [
        step(COPY, 6, 1, 0, 0),
        step(LOAD_32, 1, 6, 40, 0),  // ifindex
        step(IF_EQUAL, 1, 0, 36, 1), // to the end
        step(COPY, 1, 6, 0, 0),
        step(CALL, 0, 0, 0, 46),     // bpf_get_socket_cookie
        step(IF_EQUAL, 0, 0, 33, 0), // to the end
        step(STORE_64, 10, 0, -8, 0),
        table,
        rest,
        step(COPY, 2, 10, 0, 0),
        step(ADD, 2, 0, 0, -8),
        step(CALL, 0, 0, 0, 1),    // bpf_map_lookup_elem
        step(IF_NOT, 0, 0, 23, 0), // to the sum
        step(STORE_VALUE_64, 10, 0, -48, 0),
        step(STORE_VALUE_64, 10, 0, -40, 0),
        step(STORE_VALUE_64, 10, 0, -24, 0),
        step(COPY, 1, 6, 0, 0),
        step(CALL, 0, 0, 0, 79), // bpf_skb_cgroup_id
        step(STORE_64, 10, 0, -32, 0),
        step(COPY, 1, 6, 0, 0),
        step(CALL, 0, 0, 0, 47), // bpf_get_socket_uid
        step(STORE_32, 10, 0, -24, 0),
        table,
        rest,
        step(COPY, 2, 10, 0, 0),
        step(ADD, 2, 0, 0, -8),
        step(COPY, 3, 10, 0, 0),
        step(ADD, 3, 0, 0, -48),
        step(SET, 4, 0, 0, 1),  // BPF_NOEXIST
        step(CALL, 0, 0, 0, 2), // bpf_map_update_elem
        table,
        rest,
        step(COPY, 2, 10, 0, 0),
        step(ADD, 2, 0, 0, -8),
        step(CALL, 0, 0, 0, 1),     // bpf_map_lookup_elem
        step(IF_EQUAL, 0, 0, 3, 0), // to the end
        step(COPY, 7, 0, 0, 0),     // the sum
        step(LOAD_32, 1, 6, 0, 0),  // len
        step(ADD_TO_MEMORY, 7, 1, place, 0),
        step(SET, 0, 0, 0, 1), // the end
        step(EXIT, 0, 0, 0, 0),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jumps_land_where_they_should() {
        let code = code(3, 8);
        let target = |at: usize| at + 1 + code[at].offset as usize;
        let jumps: Vec<_> =
            (0..code.len()).filter(|&at| matches!(code[at].code, 0x15 | 0x55)).map(target).collect();
        assert_eq!(jumps, [39, 39, 36, 39]);
        assert_eq!((code[36].code, code[36].registers), (0xbf, 7), "the sum is kept first");
        assert_eq!((code[39].code, code[40].code), (0xb7, 0x95));
        assert_eq!(size_of::<Step>(), 8);
    }
}
