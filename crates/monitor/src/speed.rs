//! How fast a drive really writes and reads, past every cache of the computer. A fast drive often only stays
//! fast until a cache of its own is full, which only writing to it shows.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use serde::Serialize;
use sysinfo::Disks;
use vstack_logic::tr;

/// How much goes at once, a multiple of every sector size.
const CHUNK: usize = 4 << 20;
/// Also FAT32 holds files of this size.
const PART: u64 = 2 << 30;
const PREFIX: &str = ".vstack-speed-test-";

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Test {
    /// "write", "read", "done", "stopped" or "failed".
    pub phase: &'static str,
    pub done: u64,
    pub total: u64,
    /// Megabytes each second, one for each part of the way.
    pub write: Vec<f64>,
    pub read: Vec<f64>,
    /// Bytes that each of those stands for.
    pub step: u64,
    /// What it all means, once it is done.
    pub findings: Vec<String>,
}

fn middle(speeds: &[f64]) -> f64 {
    let mut sorted = speeds.to_vec();
    sorted.sort_by(f64::total_cmp);
    sorted.get(sorted.len() / 2).copied().unwrap_or(0.0)
}

/// Where writing gets much slower and stays so: after how many of the speeds, and from what to what.
fn drop_in_speed(speeds: &[f64]) -> Option<(usize, f64, f64)> {
    // The split at which the two halves differ least from their own middle.
    let off = |part: &[f64]| {
        let middle = middle(part);
        part.iter().map(|speed| (speed - middle).abs()).sum::<f64>()
    };
    let split = (3..speeds.len().saturating_sub(2)).min_by(|a, b| {
        (off(&speeds[..*a]) + off(&speeds[*a..])).total_cmp(&(off(&speeds[..*b]) + off(&speeds[*b..])))
    })?;
    let (before, after) = (middle(&speeds[..split]), middle(&speeds[split..]));
    (after < before * 0.6).then_some((split, before, after))
}

fn gigabytes(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1e9)
}

/// `ceiling` is what the link carries at most, in MB/s, or 0 if unknown.
fn findings(test: &Test, ceiling: f64) -> Vec<String> {
    let mut found = Vec::new();
    let (write, read) = (middle(&test.write), middle(&test.read));
    match drop_in_speed(&test.write) {
        Some((after, fast, slow)) => found.push(
            tr!(
                "Its write cache is full after about %1: writing falls from %2 to %3 MB/s.",
                gigabytes(after as u64 * test.step),
                format!("{fast:.0}"),
                format!("{slow:.0}")
            )
            .to_string(),
        ),
        None => found.push(
            tr!(
                "Writing held about %1 MB/s for all of %2. No full cache showed; a longer test may still find one.",
                format!("{write:.0}"),
                gigabytes(test.total)
            )
            .to_string(),
        ),
    }
    if read > 0.0 && ceiling > 0.0 {
        let text = if read < ceiling * 0.6 {
            tr!(
                "The drive itself is the limit, not USB: it reads %1 MB/s, and the link carries about %2.",
                format!("{read:.0}"),
                format!("{ceiling:.0}")
            )
        } else {
            tr!(
                "The USB link is the limit: it reads %1 MB/s, about all the link carries.",
                format!("{read:.0}")
            )
        };
        found.push(text.to_string());
    }
    found
}

/// The volumes of a drive that are mounted, as the system names them. `id` is what `eject` takes.
#[cfg(target_os = "linux")]
fn volumes(id: &str) -> Vec<PathBuf> {
    if !crate::eject::is_external(id) {
        return Vec::new();
    }
    let partition = |name: &str| {
        name.strip_prefix("/dev/")
            .and_then(|name| name.strip_prefix(id))
            .is_some_and(|rest| rest.bytes().all(|byte| byte.is_ascii_digit()))
    };
    let disks = Disks::new_with_refreshed_list();
    disks
        .list()
        .iter()
        .filter(|disk| partition(&disk.name().to_string_lossy()))
        .map(|disk| disk.mount_point().to_path_buf())
        .filter(|point| point != Path::new("/"))
        .collect()
}

#[cfg(target_os = "macos")]
fn volumes(id: &str) -> Vec<PathBuf> {
    if !crate::eject::external_disks().iter().any(|(disk, _)| disk == id) {
        return Vec::new();
    }
    let ask = |arguments: &[&str]| {
        std::process::Command::new("/usr/sbin/diskutil")
            .args(arguments)
            .output()
            .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
            .unwrap_or_default()
    };
    // The last word of each line of the list is a part, such as "disk4s1".
    let list = ask(&["list", id]);
    list.lines()
        .filter_map(|line| line.split_whitespace().last())
        .filter(|part| part.starts_with(id) && part.len() > id.len())
        .filter_map(|part| {
            ask(&["info", part]).lines().find_map(|line| {
                line.trim().strip_prefix("Mount Point:").map(|point| PathBuf::from(point.trim()))
            })
        })
        .collect()
}

#[cfg(windows)]
fn volumes(id: &str) -> Vec<PathBuf> {
    use std::os::windows::process::CommandExt;

    if crate::eject::usb_device(id).is_none() {
        return Vec::new();
    }
    let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    // The id goes in as a value, never as part of the script.
    let output = std::process::Command::new(
        PathBuf::from(system).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"),
    )
    .args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        r"
            Get-CimInstance Win32_DiskDrive | Where-Object PNPDeviceID -eq $env:VSTACK_DISK |
                Get-CimAssociatedInstance -ResultClassName Win32_DiskPartition |
                Get-CimAssociatedInstance -ResultClassName Win32_LogicalDisk | ForEach-Object DeviceID
        ",
    ])
    .env("VSTACK_DISK", id)
    .creation_flags(0x0800_0000)
    .output();
    output
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
        .unwrap_or_default()
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| PathBuf::from(format!("{}\\", line.trim())))
        .collect()
}

/// The volume with the most room, and how much that is.
fn roomiest(volumes: &[PathBuf]) -> Option<(PathBuf, u64)> {
    let disks = Disks::new_with_refreshed_list();
    disks
        .list()
        .iter()
        .filter(|disk| !disk.is_read_only() && volumes.iter().any(|volume| volume == disk.mount_point()))
        .map(|disk| (disk.mount_point().to_path_buf(), disk.available_space()))
        .max_by_key(|(_, room)| *room)
}

/// Open past the cache of the computer, where the file system allows it.
fn open(path: &Path, write: bool, direct: bool) -> io::Result<File> {
    let mut options = OpenOptions::new();
    if write {
        options.write(true).create_new(true);
    } else {
        options.read(true);
    }
    #[cfg(target_os = "linux")]
    if direct {
        std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, libc::O_DIRECT);
    }
    // Unbuffered, and written through to the drive.
    #[cfg(windows)]
    if direct {
        std::os::windows::fs::OpenOptionsExt::custom_flags(&mut options, 0x2000_0000 | 0x8000_0000);
    }
    let file = options.open(path)?;
    #[cfg(target_os = "macos")]
    if direct {
        // SAFETY: the file is open, and the call takes a number.
        unsafe { libc::fcntl(std::os::fd::AsRawFd::as_raw_fd(&file), libc::F_NOCACHE, 1) };
    }
    Ok(file)
}

/// The files of the test, which are deleted however it ends.
#[derive(Default)]
struct Files(Vec<PathBuf>);

impl Drop for Files {
    fn drop(&mut self) {
        for file in &self.0 {
            if let Err(error) = fs::remove_file(file)
                && error.kind() != io::ErrorKind::NotFound
            {
                eprintln!("vstack: {} could not be deleted: {error}", file.display());
            }
        }
    }
}

/// Write `bytes` into `folder` and read them back. `tell` hears how it goes.
fn measure(
    folder: &Path,
    bytes: u64,
    stop: &AtomicBool,
    test: &mut Test,
    tell: &mut dyn FnMut(&Test),
) -> io::Result<()> {
    // Some drives squeeze what they get, so it must not be squeezable.
    let mut space = vec![0u8; CHUNK + 4096];
    let start = space.as_ptr().align_offset(4096);
    let buffer = &mut space[start..start + CHUNK];
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    for word in buffer.chunks_mut(8) {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        word.copy_from_slice(&state.to_le_bytes()[..word.len()]);
    }

    let chunk = CHUNK as u64;
    test.total = (bytes / chunk) * chunk;
    test.step = (test.total / 128).clamp(32 << 20, 256 << 20) / chunk * chunk;
    let mut files = Files::default();
    let mut direct = true;
    for phase in ["write", "read"] {
        test.phase = phase;
        test.done = 0;
        let mut file = None;
        let mut since = (Instant::now(), 0u64);
        while test.done < test.total {
            if stop.load(Ordering::Relaxed) {
                test.phase = "stopped";
                return Ok(());
            }
            if test.done.is_multiple_of(PART) {
                let index = (test.done / PART) as usize;
                if phase == "write" {
                    let time = std::time::UNIX_EPOCH.elapsed().unwrap_or_default().as_millis();
                    let path = folder.join(format!("{PREFIX}{time}-{index}.tmp"));
                    let opened = open(&path, true, direct).or_else(|error| {
                        // Some file systems don't allow to go past the cache. Then every part is synced.
                        direct = false;
                        let _ = error;
                        open(&path, true, false)
                    })?;
                    files.0.push(path);
                    file = Some(opened);
                } else {
                    let path = &files.0[index];
                    let opened = open(path, false, direct)?;
                    #[cfg(target_os = "linux")]
                    if !direct {
                        // SAFETY: the file is open, and the call only takes numbers.
                        unsafe {
                            libc::posix_fadvise(
                                std::os::fd::AsRawFd::as_raw_fd(&opened),
                                0,
                                0,
                                libc::POSIX_FADV_DONTNEED,
                            )
                        };
                    }
                    file = Some(opened);
                }
            }
            let Some(file) = file.as_mut() else { break };
            if phase == "write" {
                file.write_all(buffer)?;
                if !direct {
                    file.sync_data()?;
                }
            } else {
                file.read_exact(buffer)?;
            }
            test.done += chunk;
            if test.done - since.1 >= test.step || test.done == test.total {
                let speed = (test.done - since.1) as f64 / 1e6 / since.0.elapsed().as_secs_f64().max(1e-6);
                if phase == "write" { &mut test.write } else { &mut test.read }.push(speed.round());
                since = (Instant::now(), test.done);
                tell(test);
            }
        }
    }
    test.phase = "done";
    Ok(())
}

/// Test the drive that `eject` would take: a part of the free room, at most 1 GB or, in full, 32 GB.
pub fn speed_test(
    id: &str,
    full: bool,
    ceiling: f64,
    stop: &AtomicBool,
    mut tell: impl FnMut(&Test),
) -> Test {
    let mut test = Test::default();
    let fail = |mut test: Test, why: String| {
        test.phase = "failed";
        test.findings = vec![why];
        test
    };
    let Some((folder, room)) = roomiest(&volumes(id)) else {
        return fail(
            test,
            tr!("Open the drive in the file manager first, so it can be written to.").to_string(),
        );
    };
    // Files of a test that was cut off.
    for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(PREFIX) && name.ends_with(".tmp") {
            let _ = fs::remove_file(entry.path());
        }
    }
    // Some room stays free.
    let bytes = room.saturating_sub(256 << 20).min(if full { 32 << 30 } else { 1 << 30 });
    if bytes < 64 << 20 {
        return fail(test, tr!("There is not enough free space on the drive for a test.").to_string());
    }
    match measure(&folder, bytes, stop, &mut test, &mut tell) {
        Ok(()) if test.phase == "done" => test.findings = findings(&test, ceiling),
        Ok(()) => {}
        Err(error) => return fail(test, error.to_string()),
    }
    test
}

#[test]
fn a_full_cache_is_found() {
    let mut speeds = vec![300.0, 310.0, 295.0, 305.0, 300.0];
    assert_eq!(drop_in_speed(&speeds), None);
    speeds.extend([40.0, 42.0, 38.0, 41.0, 40.0]);
    assert_eq!(drop_in_speed(&speeds), Some((5, 300.0, 40.0)));
    // One slow moment is no full cache.
    assert_eq!(drop_in_speed(&[300.0, 300.0, 300.0, 20.0, 300.0, 300.0, 300.0]), None);
}

#[test]
fn a_test_leaves_nothing_behind() {
    let folder = std::env::temp_dir().join(format!("vstack-speed-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let (stop, mut test) = (AtomicBool::new(false), Test::default());
    measure(&folder, 64 << 20, &stop, &mut test, &mut |_| {}).unwrap();
    assert_eq!((test.phase, test.done, test.write.len(), test.read.len()), ("done", 64 << 20, 2, 2));
    stop.store(true, Ordering::Relaxed);
    measure(&folder, 64 << 20, &stop, &mut test, &mut |_| {}).unwrap();
    assert_eq!((test.phase, fs::read_dir(&folder).unwrap().count()), ("stopped", 0));
    fs::remove_dir_all(&folder).unwrap();
}
