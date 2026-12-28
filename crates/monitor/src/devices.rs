//! Device inventory. This runs only when the Devices page requests a scan.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{Value, json};
#[cfg(any(windows, target_os = "macos"))]
use vstack_logic::tr;

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Device {
    pub name: String,
    pub kind: &'static str,
    pub connection: String,
    pub upstream: String,
    pub current: String,
    pub maximum: String,
    pub details: String,
    pub note: String,
    /// What the note is about: "slow", "health", "driver" or nothing.
    pub issue: &'static str,
    /// What else the system says about it, each with its label.
    pub facts: Vec<(String, String)>,
    /// The vendor and device, or the model of a part, to look it up. Never a serial number.
    pub id: String,
    /// Whether someone plugged it in, unlike a hub or a part of the computer.
    pub plugged: bool,
    /// The USB port, or 0 where the system doesn't say.
    pub port: u32,
    /// The hub in between, if there is one.
    pub via: String,
    /// What `eject` takes, for a drive that can be taken out.
    pub eject: String,
    /// Why it runs as fast as it does, for what is plugged into a USB port.
    #[cfg(target_os = "linux")]
    pub diagnosis: Option<crate::diagnose::Diagnosis>,
}

impl Device {
    pub fn fact(&mut self, label: impl ToString, value: impl Into<String>) {
        let value = value.into();
        if !value.is_empty() {
            self.facts.push((label.to_string(), value));
        }
    }

    pub fn problem(&mut self, issue: &'static str, note: impl ToString) {
        self.issue = issue;
        self.note = note.to_string();
    }
}

#[derive(Default)]
pub(crate) struct Report {
    pub rows: Vec<Device>,
    /// What has nothing in it: the kind of port or slot, and which.
    pub free: Vec<(String, String)>,
    /// The fastest refresh of each screen at its own resolution, by its connector.
    pub modes: BTreeMap<String, f64>,
    pub partial: bool,
}

pub fn devices() -> Value {
    let mut report = read();
    report.rows.sort_by(|a, b| (&a.kind, &a.name, &a.connection).cmp(&(&b.kind, &b.name, &b.connection)));
    json!({"rows": report.rows, "free": report.free, "modes": report.modes, "partial": report.partial})
}

#[cfg(any(test, not(target_os = "macos")))]
pub(crate) fn rate(text: &str, unit: &str) -> String {
    if text.parse::<f64>().is_ok_and(|value| value.is_finite() && value > 0.0) {
        format!("{text} {unit}")
    } else {
        String::new()
    }
}

#[cfg(target_os = "linux")]
use crate::devices_linux::read;

/// Changes when hardware comes or goes. Cheap enough to ask for every second, unlike `devices`.
#[cfg(target_os = "linux")]
pub fn devices_stamp() -> String {
    let mut found: Vec<String> = ["/sys/bus/usb/devices", "/sys/block", "/sys/class/net"]
        .into_iter()
        .flat_map(|folder| std::fs::read_dir(folder).into_iter().flatten().flatten())
        .map(|entry| {
            let path = entry.path();
            // A cable that is plugged in or out keeps the adapter, and only changes its state.
            let state = std::fs::read_to_string(path.join("operstate")).unwrap_or_default();
            // A device that is plugged in again in the same port has a new number.
            let number = std::fs::read_to_string(path.join("devnum")).unwrap_or_default();
            format!("{}{state}{number}", path.display())
        })
        .collect();
    found.sort();
    found.concat()
}

// shortcut: a program each time; listen to IOKit instead if it costs too much.
#[cfg(target_os = "macos")]
pub fn devices_stamp() -> String {
    let output = std::process::Command::new("/usr/sbin/ioreg").args(["-p", "IOUSB", "-w0"]).output();
    let text = output.map(|output| String::from_utf8_lossy(&output.stdout).into_owned()).unwrap_or_default();
    // What follows the class changes all the time.
    text.lines().filter_map(|line| line.split('<').next()).collect()
}

#[cfg(windows)]
pub fn devices_stamp() -> String {
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        CM_GETIDLIST_FILTER_PRESENT, CM_Get_Device_ID_List_SizeW, CM_Get_Device_ID_ListW, CR_SUCCESS,
    };

    let mut length = 0;
    // SAFETY: the length is written to a variable of ours, and there is no filter text.
    let sized =
        unsafe { CM_Get_Device_ID_List_SizeW(&mut length, std::ptr::null(), CM_GETIDLIST_FILTER_PRESENT) };
    if sized != CR_SUCCESS {
        return String::new();
    }
    let mut ids = vec![0; length as usize];
    // SAFETY: the buffer is as long as it says.
    let listed = unsafe {
        CM_Get_Device_ID_ListW(std::ptr::null(), ids.as_mut_ptr(), length, CM_GETIDLIST_FILTER_PRESENT)
    };
    if listed != CR_SUCCESS {
        return String::new();
    }
    String::from_utf16_lossy(&ids)
}

#[cfg(target_os = "macos")]
fn read() -> Report {
    use std::process::Command;

    let types = [
        ("SPUSBDataType", "usb"),
        ("SPThunderboltDataType", "usb"),
        ("SPPCIDataType", "pci"),
        ("SPNVMeDataType", "storage"),
        ("SPSerialATADataType", "storage"),
        ("SPBluetoothDataType", "bluetooth"),
        ("SPAudioDataType", "audio"),
        ("SPMemoryDataType", "memory"),
        ("SPEthernetDataType", "network"),
    ];
    let output = Command::new("/usr/sbin/system_profiler")
        .args(["-json", "-detailLevel", "mini", "-timeout", "12"])
        .args(types.iter().map(|(kind, _)| kind))
        .output();
    let failed = || Report { partial: true, ..Report::default() };
    let Ok(output) = output else { return failed() };
    let Ok(report) = serde_json::from_slice::<Value>(&output.stdout) else { return failed() };

    // `parent` is the hub or bus above, and `deep` how far below a bus.
    fn collect(value: &Value, kind: &'static str, connection: &str, deep: u32, rows: &mut Vec<Device>) {
        let items = value.as_array().into_iter().flatten();
        for item in items {
            let text =
                |keys: &[&str]| keys.iter().find_map(|key| item[*key].as_str()).unwrap_or("").to_owned();
            let name = text(&["_name", "spsata_medium_type"]);
            if !name.is_empty() {
                // "0x046d  (Logitech Inc.)" and "0xc52b".
                let number = |key: &str| {
                    let word = text(&[key]);
                    word.strip_prefix("0x").and_then(|word| word.split_whitespace().next()).map(str::to_owned)
                };
                let mut device = Device {
                    name: name.clone(),
                    kind,
                    connection: connection.into(),
                    upstream: connection.into(),
                    current: text(&["speed", "link_speed", "dimm_speed", "spsata_negotiated_linkspeed"]),
                    maximum: text(&["spsata_linkspeed"]),
                    details: text(&["dimm_size", "size", "dimm_type"]),
                    plugged: kind == "usb" && deep > 0 && item["_items"].is_null(),
                    via: if deep > 1 { connection.into() } else { String::new() },
                    id: number("vendor_id")
                        .zip(number("product_id"))
                        .map(|(vendor, product)| format!("{vendor}:{product}"))
                        .unwrap_or_default(),
                    ..Device::default()
                };
                let health = text(&["smart_status"]);
                if !health.is_empty() {
                    device.fact(tr!("Health"), health.clone());
                    if health != "Verified" {
                        device.problem("health", tr!("This drive reports a problem. Back up what is on it."));
                    }
                }
                rows.push(device);
            }
            collect(&item["_items"], kind, &name, deep + 1, rows);
        }
    }

    let mut rows = Vec::new();
    for (source, kind) in types {
        collect(&report[source], kind, "", 0, &mut rows);
    }
    for (id, name) in crate::eject::external_disks() {
        rows.push(Device {
            name,
            kind: "storage",
            connection: id.clone(),
            eject: id,
            plugged: true,
            ..Device::default()
        });
    }
    Report { rows, partial: !output.status.success() || !output.stderr.is_empty(), ..Report::default() }
}

#[cfg(windows)]
fn read() -> Report {
    use std::os::windows::process::CommandExt;
    use std::path::PathBuf;
    use std::process::Command;
    use vstack_logic::files::size;

    let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let output = Command::new(PathBuf::from(system).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-Command", r#"
            [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
            $result = @{
                pnp = @(Get-CimInstance Win32_PnPEntity -Filter 'Present = TRUE' -OperationTimeoutSec 6 |
                    Select-Object Name,PNPClass,DeviceID,ConfigManagerErrorCode,Service)
                disks = @(Get-CimInstance Win32_DiskDrive -OperationTimeoutSec 6 |
                    Select-Object Model,InterfaceType,Size,Status,PNPDeviceID)
                health = @(Get-PhysicalDisk -ErrorAction SilentlyContinue |
                    Select-Object FriendlyName,@{n='Bus';e={"$($_.BusType)"}},@{n='Health';e={"$($_.HealthStatus)"}})
                memory = @(Get-CimInstance Win32_PhysicalMemory -OperationTimeoutSec 6 |
                    Select-Object DeviceLocator,PartNumber,Capacity,Speed,ConfiguredClockSpeed)
                network = @(Get-CimInstance Win32_NetworkAdapter -Filter 'PhysicalAdapter = TRUE AND NetEnabled = TRUE' -OperationTimeoutSec 6 |
                    Select-Object Name,Speed)
            }
            # Where each USB device is plugged in, and what it calls itself. Not its interfaces.
            $usb = @($result.pnp.DeviceID | Where-Object { $_ -like 'USB\*' -and $_ -notlike '*&MI_*' })
            $result.usb = @(if ($usb) { Get-PnpDeviceProperty -InstanceId $usb -KeyName 'DEVPKEY_Device_Parent','DEVPKEY_Device_BusReportedDeviceDesc','DEVPKEY_Device_LocationInfo' |
                Select-Object InstanceId,KeyName,Data })
            ConvertTo-Json -InputObject $result -Depth 4 -Compress
        "#]).creation_flags(0x0800_0000).output();
    let failed = || Report { partial: true, ..Report::default() };
    let Ok(output) = output else { return failed() };
    let Ok(report) = serde_json::from_slice::<Value>(&output.stdout) else { return failed() };
    let items = |key: &str| report[key].as_array().into_iter().flatten();
    let mut rows = Vec::new();
    let property = |id: &str, key: &str| {
        items("usb")
            .find(|item| {
                item["InstanceId"].as_str().is_some_and(|other| other.eq_ignore_ascii_case(id))
                    && item["KeyName"].as_str() == Some(key)
            })
            .and_then(|item| item["Data"].as_str())
            .unwrap_or_default()
    };
    let is_hub = |id: &str| {
        items("pnp").any(|item| {
            item["DeviceID"].as_str().is_some_and(|other| other.eq_ignore_ascii_case(id))
                && item["Service"]
                    .as_str()
                    .is_some_and(|service| service.to_ascii_lowercase().starts_with("usbhub"))
        })
    };
    for item in items("pnp") {
        let (Some(name), Some(id)) = (item["Name"].as_str(), item["DeviceID"].as_str()) else { continue };
        // A whole device on a USB port, not one of its interfaces, a hub or a controller.
        let plugged = id.starts_with("USB\\VID_") && !id.contains("&MI_") && !is_hub(id);
        let parent = property(id, "DEVPKEY_Device_Parent");
        let reported = property(id, "DEVPKEY_Device_BusReportedDeviceDesc");
        let port = property(id, "DEVPKEY_Device_LocationInfo")
            .strip_prefix("Port_#")
            .and_then(|text| text.split('.').next()?.parse().ok())
            .unwrap_or(0);
        let via = if is_hub(parent) && !parent.contains("ROOT_HUB") {
            property(parent, "DEVPKEY_Device_BusReportedDeviceDesc")
        } else {
            ""
        };
        let kind = match item["PNPClass"].as_str().unwrap_or("") {
            _ if plugged => "usb",
            "Bluetooth" => "bluetooth",
            "MEDIA" | "AudioEndpoint" => "audio",
            _ if id.starts_with("USB\\") => "usb",
            _ if id.starts_with("PCI\\") => "pci",
            _ => continue,
        };
        // "USB\VID_046D&PID_C52B\..." and "PCI\VEN_8086&DEV_1234&...".
        let number =
            |key: &str| id.split_once(key).and_then(|(_, rest)| rest.get(..4)).map(str::to_ascii_lowercase);
        let ids = number("VID_").zip(number("PID_")).or_else(|| number("VEN_").zip(number("DEV_")));
        let mut device = Device {
            name: if plugged && !reported.is_empty() { reported } else { name }.into(),
            kind,
            plugged,
            port,
            via: via.into(),
            connection: id.split('\\').next().unwrap_or_default().into(),
            id: ids.map(|(vendor, product)| format!("{vendor}:{product}")).unwrap_or_default(),
            ..Device::default()
        };
        match item["ConfigManagerErrorCode"].as_u64() {
            Some(28) => device.problem("driver", tr!("The device driver is missing.")),
            // 22 is a device that was turned off on purpose.
            Some(0 | 22) | None => {}
            Some(code) => device.problem("driver", tr!("Windows reports problem code %1.", code)),
        }
        rows.push(device);
    }
    for item in items("disks") {
        let capacity = item["Size"].as_u64().unwrap_or_default();
        let model = item["Model"].as_str().unwrap_or_default();
        let mut device = Device {
            name: model.into(),
            kind: "storage",
            id: model.into(),
            connection: item["InterfaceType"].as_str().unwrap_or_default().into(),
            details: if capacity == 0 { String::new() } else { size(capacity) },
            ..Device::default()
        };
        let physical = items("health").find(|disk| disk["FriendlyName"].as_str() == Some(model));
        let health = physical.and_then(|disk| disk["Health"].as_str()).unwrap_or_default();
        device.fact(tr!("Type"), physical.and_then(|disk| disk["Bus"].as_str()).unwrap_or_default());
        device.fact(tr!("Health"), health);
        if let Some(disk) = item["PNPDeviceID"].as_str()
            && crate::eject::usb_device(disk).is_some()
        {
            device.eject = disk.into();
            device.plugged = true;
        }
        if !matches!(health, "" | "Healthy") || item["Status"].as_str().is_some_and(|status| status != "OK") {
            device.problem("health", tr!("This drive reports a problem. Back up what is on it."));
        }
        rows.push(device);
    }
    for item in items("memory") {
        let measured = |field: &str| {
            item[field]
                .as_u64()
                .filter(|speed| *speed > 0)
                .map_or_else(String::new, |speed| format!("{speed} MT/s"))
        };
        let part = item["PartNumber"].as_str().unwrap_or_default().trim();
        let slow = matches!(
            (item["ConfiguredClockSpeed"].as_u64(), item["Speed"].as_u64()),
            (Some(current), Some(maximum)) if current != 0 && current < maximum
        );
        let mut device = Device {
            name: part.into(),
            id: part.into(),
            kind: "memory",
            connection: item["DeviceLocator"].as_str().unwrap_or_default().into(),
            current: measured("ConfiguredClockSpeed"),
            maximum: measured("Speed"),
            details: item["Capacity"].as_u64().map(size).unwrap_or_default(),
            ..Device::default()
        };
        if slow {
            device.problem("slow", tr!("Memory is configured below its rated speed."));
        }
        rows.push(device);
    }
    for item in items("network") {
        rows.push(Device {
            name: item["Name"].as_str().unwrap_or_default().into(),
            kind: "network",
            current: rate(&(item["Speed"].as_u64().unwrap_or_default() / 1_000_000).to_string(), "Mbps"),
            ..Device::default()
        });
    }
    Report { rows, partial: !output.status.success() || !output.stderr.is_empty(), ..Report::default() }
}

#[test]
fn only_positive_measured_link_rates_are_shown() {
    assert_eq!(rate("5000", "Mbps"), "5000 Mbps");
    assert_eq!(rate("-1", "Mbps"), "");
    assert_eq!(rate("unknown", "Mbps"), "");
}
