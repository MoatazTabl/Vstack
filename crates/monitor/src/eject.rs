//! Taking a drive out safely: nothing is switched off before everything on it is written. What can't be taken out
//! is checked here again, whatever the interface asks for.

use vstack_logic::tr;

fn not_external() -> String {
    tr!("Only external drives can be ejected.").to_string()
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn run(program: &str, arguments: &[&str]) -> Result<String, String> {
    // No time limit: writing what is left to a slow drive can take minutes, and must not be cut off.
    let output =
        std::process::Command::new(program).args(arguments).output().map_err(|error| error.to_string())?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::fs;
    use std::path::Path;

    use super::{not_external, run, tr};

    /// Where the system itself lives.
    const SYSTEM: [&str; 7] = ["/", "/boot", "/boot/efi", "/efi", "/usr", "/var", "/home"];

    /// Whether this is a disk on USB, or one whose media come out.
    pub(crate) fn is_external(id: &str) -> bool {
        let disk = Path::new("/sys/block").join(id);
        id.strip_prefix("sd").is_some_and(|rest| rest.bytes().all(|byte| byte.is_ascii_lowercase()))
            && disk.canonicalize().is_ok_and(|real| {
                real.to_string_lossy().contains("/usb")
                    || fs::read_to_string(real.join("removable"))
                        .is_ok_and(|removable| removable.trim() == "1")
            })
    }

    /// Which of the parts of a disk, such as "sdc1" with its number "8:33", have to be unmounted first. An error
    /// says why the drive has to stay.
    pub(super) fn mounted(
        mounts: &str,
        swaps: &str,
        parts: &[(String, String)],
    ) -> Result<Vec<String>, String> {
        let mut found = Vec::new();
        for (part, number) in parts {
            let path = format!("/dev/{part}");
            if swaps.lines().any(|line| line.split_whitespace().next() == Some(path.as_str())) {
                return Err(tr!("The system runs from this drive, so it stays.").to_string());
            }
            for line in mounts.lines() {
                let Some((before, after)) = line.split_once(" - ") else { continue };
                let mut before = before.split(' ').skip(2);
                let (device, point) = (before.next(), before.nth(1));
                // Some file systems have numbers of their own, so the name counts too.
                if device != Some(number.as_str()) && after.split(' ').nth(1) != Some(path.as_str()) {
                    continue;
                }
                if point.is_some_and(|point| SYSTEM.contains(&point)) {
                    return Err(tr!("The system runs from this drive, so it stays.").to_string());
                }
                if !found.contains(part) {
                    found.push(part.clone());
                }
            }
        }
        Ok(found)
    }

    fn state(parts: &[(String, String)]) -> Result<Vec<String>, String> {
        // Without the list of what is mounted nothing is safe to say.
        let mounts = fs::read_to_string("/proc/self/mountinfo").map_err(|error| error.to_string())?;
        mounted(&mounts, &fs::read_to_string("/proc/swaps").unwrap_or_default(), parts)
    }

    pub fn eject(id: &str) -> Result<(), String> {
        if !is_external(id) {
            return Err(not_external());
        }
        let disk = Path::new("/sys/block").join(id);
        let number =
            |path: &Path| fs::read_to_string(path.join("dev")).unwrap_or_default().trim().to_string();
        let mut parts = vec![(id.to_string(), number(&disk))];
        for entry in fs::read_dir(&disk).map_err(|error| error.to_string())?.flatten() {
            if entry.path().join("partition").is_file() {
                parts.push((entry.file_name().to_string_lossy().into_owned(), number(&entry.path())));
            }
        }
        // An unlocked or combined volume on top is mounted under another name.
        let held = parts.iter().any(|(part, _)| {
            fs::read_dir(Path::new("/sys/class/block").join(part).join("holders"))
                .is_ok_and(|mut holders| holders.next().is_some())
        });
        if held {
            return Err(tr!(
                "A locked or combined volume on it is still open. Close it in the file manager first."
            )
            .to_string());
        }
        for part in state(&parts)? {
            run("udisksctl", &["unmount", "-b", &format!("/dev/{part}")])?;
        }
        if !state(&parts)?.is_empty() {
            return Err(tr!("Something still uses this drive. Close it and try again.").to_string());
        }
        // It refuses while anything has the drive open.
        run("udisksctl", &["power-off", "-b", &format!("/dev/{id}")]).map(drop)
    }
}

#[cfg(target_os = "linux")]
pub use linux::eject;
#[cfg(target_os = "linux")]
pub(crate) use linux::is_external;

/// The disks in `diskutil list external physical`, such as "disk4".
#[cfg(any(test, target_os = "macos"))]
fn disks(list: &str) -> Vec<String> {
    list.lines()
        .filter_map(|line| line.strip_prefix("/dev/")?.split_whitespace().next())
        .map(str::to_owned)
        .collect()
}

#[cfg(target_os = "macos")]
pub(crate) fn external_disks() -> Vec<(String, String)> {
    let list = run("/usr/sbin/diskutil", &["list", "external", "physical"]).unwrap_or_default();
    disks(&list)
        .into_iter()
        .map(|id| {
            let info = run("/usr/sbin/diskutil", &["info", &id]).unwrap_or_default();
            let name = info
                .lines()
                .find_map(|line| line.trim().strip_prefix("Device / Media Name:"))
                .map_or_else(|| id.clone(), |name| name.trim().to_owned());
            (id, name)
        })
        .collect()
}

#[cfg(target_os = "macos")]
pub fn eject(id: &str) -> Result<(), String> {
    let list = run("/usr/sbin/diskutil", &["list", "external", "physical"])?;
    if !disks(&list).iter().any(|disk| disk == id) {
        return Err(not_external());
    }
    // It unmounts first, and refuses while a file is open.
    run("/usr/sbin/diskutil", &["eject", id]).map(drop)
}

#[cfg(windows)]
mod windows {
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        CM_Get_Device_IDW, CM_Get_Parent, CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW,
        CM_Request_Device_EjectW, CR_SUCCESS,
    };

    use super::{not_external, tr};

    /// The USB device that a disk hangs from, as the system numbers it now. None for a disk inside.
    pub(crate) fn usb_device(disk: &str) -> Option<u32> {
        let disk: Vec<u16> = disk.encode_utf16().chain([0]).collect();
        let mut node = 0;
        // SAFETY: the text ends with a zero, and the number is written to a variable of ours.
        if unsafe { CM_Locate_DevNodeW(&mut node, disk.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) } != CR_SUCCESS {
            return None;
        }
        for _ in 0..8 {
            let mut parent = 0;
            // SAFETY: the number is written to a variable of ours.
            if unsafe { CM_Get_Parent(&mut parent, node, 0) } != CR_SUCCESS {
                return None;
            }
            let mut id = [0u16; 256];
            // SAFETY: the buffer is as long as it says.
            if unsafe { CM_Get_Device_IDW(parent, id.as_mut_ptr(), id.len() as u32, 0) } != CR_SUCCESS {
                return None;
            }
            let id = String::from_utf16_lossy(&id);
            // Not an interface of a device, and not the hub of the computer.
            if id.starts_with("USB\\") && !id.contains("&MI_") {
                return (!id.contains("ROOT_HUB")).then_some(parent);
            }
            node = parent;
        }
        None
    }

    /// The same as "Safely Remove Hardware".
    pub fn eject(disk: &str) -> Result<(), String> {
        let device = usb_device(disk).ok_or_else(not_external)?;
        let mut veto = 0;
        let mut by = [0u16; 260];
        // SAFETY: both are written to variables of ours, and the buffer is as long as it says.
        let result =
            unsafe { CM_Request_Device_EjectW(device, &mut veto, by.as_mut_ptr(), by.len() as u32, 0) };
        if result == CR_SUCCESS && veto == 0 {
            Ok(())
        } else {
            Err(tr!("Something still uses this drive. Close it and try again.").to_string())
        }
    }
}

#[cfg(windows)]
pub use windows::eject;
#[cfg(windows)]
pub(crate) use windows::usb_device;

#[test]
fn only_external_disks_are_listed() {
    let list =
        "/dev/disk4 (external, physical):\n   #: TYPE NAME\n   0: FDisk_partition_scheme *31.9 GB disk4\n";
    assert_eq!(disks(list), ["disk4"]);
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn a_drive_that_the_system_uses_stays() {
    let parts = [("sdc".to_string(), "8:32".to_string()), ("sdc1".to_string(), "8:33".to_string())];
    let mount = |point: &str| format!("36 35 8:33 / {point} rw - vfat /dev/sdc1 rw");
    assert_eq!(linux::mounted(&mount("/media/a/STICK"), "", &parts), Ok(vec!["sdc1".to_string()]));
    // Found by its name, where the numbers are of the file system's own.
    let own = "36 35 0:45 / /media/a/x rw - btrfs /dev/sdc1 rw";
    assert_eq!(linux::mounted(own, "", &parts), Ok(vec!["sdc1".to_string()]));
    assert!(linux::mounted(&mount("/"), "", &parts).is_err());
    assert!(linux::mounted("", "/dev/sdc1 partition 1 0 -2\n", &parts).is_err());
    assert_eq!(linux::mounted("36 35 8:1 / / rw - ext4 /dev/sda1 rw", "", &parts), Ok(Vec::new()));
    // Never anything but a whole disk that can be taken out.
    for id in ["sda1", "../sda", "nvme0n1", ""] {
        assert!(!linux::is_external(id));
    }
}
