//! What Linux says about the hardware, all of it without more rights than a user has.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use vstack_logic::files::size;
use vstack_logic::tr;

use crate::devices::{Device, Report, rate};
use crate::diagnose::{diagnose, kernel_log};
use crate::eject::is_external;

fn entries(path: impl AsRef<Path>) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(path).into_iter().flatten().flatten().map(|entry| entry.path())
}

pub(crate) fn value(path: &Path, key: &str) -> String {
    fs::read_to_string(path.join(key)).unwrap_or_default().trim().to_string()
}

pub(crate) fn name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

fn first(one: String, other: impl FnOnce() -> String) -> String {
    if one.is_empty() { other() } else { one }
}

/// What a program prints, or nothing if it isn't there or fails. It may not take longer than a few seconds.
pub(crate) fn output(program: &str, arguments: &[&str]) -> String {
    let output = Command::new("timeout").arg("4").arg(program).args(arguments).env("LC_ALL", "C").output();
    output
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
        .unwrap_or_default()
}

fn udev(id: &str) -> String {
    fs::read_to_string(Path::new("/run/udev/data").join(id)).unwrap_or_default()
}

fn property<'a>(data: &'a str, key: &str) -> &'a str {
    data.lines()
        .find_map(|line| line.strip_prefix("E:")?.strip_prefix(key)?.strip_prefix('='))
        .unwrap_or_default()
}

// The names udev takes from its hardware database, for what doesn't name itself well.
fn known(id: &str) -> String {
    property(&udev(id), "ID_MODEL_FROM_DATABASE").into()
}

pub(crate) fn usb_name(path: &Path) -> String {
    first(value(path, "product"), || first(known(&format!("c{}", value(path, "dev"))), || name(path)))
}

fn pci_name(path: &Path) -> String {
    known(&format!("+pci:{}", name(path)))
}

pub(crate) fn read() -> Report {
    let mut report = Report { partial: !Path::new("/sys/bus").is_dir(), ..Report::default() };
    usb(&mut report);
    pci(&mut report);
    storage(&mut report);
    network(&mut report);
    bluetooth(&mut report);
    memory(&mut report);
    audio(&mut report);
    screens(&mut report);
    report
}

/// The speed a USB device says it can do, in Mbps, from its list of abilities. Only for USB 3 and newer: older
/// ones don't say.
pub(crate) fn usb_capability(abilities: &[u8]) -> Option<u32> {
    let mut rest = abilities.get(5..)?;
    let mut fastest = None;
    while let Some(&length) = rest.first() {
        let ability = rest.get(..usize::from(length)).filter(|ability| ability.len() >= 3)?;
        let speed = match ability[2] {
            // SuperSpeed.
            0x03 => Some(5000),
            // SuperSpeed Plus: a list of speeds, each a number and whether it counts Mbps or Gbps.
            0x0a => ability
                .get(12..)?
                .as_chunks::<4>()
                .0
                .iter()
                .map(|speed| {
                    let unit = if (speed[0] >> 4) & 3 == 3 { 1000 } else { 1 };
                    u32::from(u16::from_le_bytes([speed[2], speed[3]])) * unit
                })
                .max(),
            _ => None,
        };
        fastest = fastest.max(speed);
        rest = &rest[ability.len()..];
    }
    fastest
}

fn usb(report: &mut Report) {
    let log = kernel_log();
    for path in entries("/sys/bus/usb/devices") {
        let speed = value(&path, "speed");
        if rate(&speed, "Mbps").is_empty() || !path.join("idProduct").is_file() {
            continue;
        }
        let upstream = path
            .canonicalize()
            .ok()
            .and_then(|path| {
                let parent = path.parent()?;
                parent.join("idVendor").is_file().then(|| format!("{} · {}", usb_name(parent), name(parent)))
            })
            .unwrap_or_default();
        let hub = value(&path, "bDeviceClass") == "09";
        // The first part of the path below a root hub is the root hub itself, which has no dash in its name.
        let via = path
            .canonicalize()
            .ok()
            .and_then(|path| path.parent().filter(|parent| name(parent).contains('-')).map(usb_name))
            .unwrap_or_default();
        let id = name(&path);
        let (vendor, product) = (value(&path, "idVendor"), value(&path, "idProduct"));
        let capable = usb_capability(&fs::read(path.join("bos_descriptors")).unwrap_or_default());
        let mut device = Device {
            kind: "usb",
            plugged: !hub && id.contains('-'),
            port: id.rsplit(['-', '.']).next().and_then(|port| port.parse().ok()).unwrap_or(0),
            via,
            name: usb_name(&path),
            connection: format!("USB {id}"),
            upstream,
            current: rate(&speed, "Mbps"),
            maximum: capable.map(|speed| format!("{speed} Mbps")).unwrap_or_default(),
            details: [value(&path, "manufacturer"), vendor.clone(), product.clone()]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" · "),
            id: format!("{vendor}:{product}"),
            ..Device::default()
        };
        if device.plugged {
            device.diagnosis = Some(diagnose(&path, &log));
        }
        // A USB 3 hub is there twice, once for the old speeds, so only other devices can be too slow.
        if device.plugged
            && capable.zip(speed.parse::<f64>().ok()).is_some_and(|(can, is)| is < f64::from(can))
        {
            device.problem("slow", tr!("This device can run faster. Try a faster port or cable."));
        }
        report.rows.push(device);
    }
    free_usb(report);
}

/// The sockets with nothing in them. A USB 3 socket is two ports to Linux, one for each speed, and counts once.
fn free_usb(report: &mut Report) {
    let mut free: BTreeMap<(bool, String), Vec<u32>> = BTreeMap::new();
    let fast = |port: &Path| {
        let hub = port.parent().and_then(Path::parent);
        hub.is_some_and(|hub| value(hub, "speed").parse::<u32>().is_ok_and(|speed| speed >= 5000))
    };
    for interface in entries("/sys/bus/usb/devices").filter(|path| name(path).contains(':')) {
        for port in entries(&interface).filter(|path| name(path).contains("-port")) {
            let Ok(port) = port.canonicalize() else { continue };
            if value(&port, "connect_type") != "hotplug" || port.join("device").exists() {
                continue;
            }
            let peer = port.join("peer").canonicalize().ok();
            if let Some(peer) = &peer
                && (peer.join("device").exists() || !fast(&port) && fast(peer))
            {
                continue;
            }
            let Some(hub) = port.parent().and_then(Path::parent) else { continue };
            let title = name(&port);
            let Some(number) = title.rsplit("port").next().and_then(|number| number.parse().ok()) else {
                continue;
            };
            free.entry((fast(&port), usb_name(hub))).or_default().push(number);
        }
    }
    for ((fast, hub), mut ports) in free {
        ports.sort_unstable();
        let ports = ports.iter().map(u32::to_string).collect::<Vec<_>>().join(", ");
        let kind = if fast { tr!("Free USB 3 ports") } else { tr!("Free USB 2 ports") };
        report.free.push((kind.to_string(), format!("{hub}: {ports}")));
    }
}

pub(crate) fn link(path: &Path, speed: &str, lanes: &str) -> String {
    let speed = value(path, speed);
    let lanes = value(path, lanes);
    if lanes.parse::<u32>().is_ok_and(|lanes| lanes > 0) && !speed.is_empty() {
        format!("{speed} ×{lanes}")
    } else {
        String::new()
    }
}

fn pci(report: &mut Report) {
    for path in entries("/sys/bus/pci/devices") {
        let id = format!(
            "{}:{}",
            value(&path, "vendor").trim_start_matches("0x"),
            value(&path, "device").trim_start_matches("0x")
        );
        let driver = path.join("driver").read_link().map(|driver| name(&driver)).unwrap_or_default();
        let upstream = path
            .canonicalize()
            .ok()
            .and_then(|path| {
                let parent = path.parent()?;
                parent
                    .join("vendor")
                    .is_file()
                    .then(|| format!("{} · {}", first(pci_name(parent), || "PCI".into()), name(parent)))
            })
            .unwrap_or_default();
        report.rows.push(Device {
            kind: "pci",
            name: first(pci_name(&path), || first(driver.clone(), || id.clone())),
            connection: format!("PCI {}", name(&path)),
            upstream,
            // Link savings can lower the rate for a while, especially on graphics cards, so it is no problem.
            current: link(&path, "current_link_speed", "current_link_width"),
            maximum: link(&path, "max_link_speed", "max_link_width"),
            details: if driver.is_empty() { id.clone() } else { format!("{driver} · {id}") },
            id,
            ..Device::default()
        });
    }
    let mut slots: Vec<String> = entries("/sys/bus/pci/slots")
        .filter(|slot| {
            let address = value(slot, "address");
            !address.is_empty() && !Path::new("/sys/bus/pci/devices").join(format!("{address}.0")).exists()
        })
        .map(|slot| name(&slot))
        .collect();
    slots.sort_by_key(|slot| slot.parse::<u32>().unwrap_or(u32::MAX));
    if !slots.is_empty() {
        report.free.push((tr!("Free PCIe slots").to_string(), slots.join(", ")));
    }
}

/// What `udisksctl dump` prints, by object.
fn objects(dump: &str) -> HashMap<&str, HashMap<&str, &str>> {
    let mut objects: HashMap<&str, HashMap<&str, &str>> = HashMap::new();
    let mut object = "";
    for line in dump.lines() {
        if line.starts_with('/') {
            object = line.trim_end_matches(':');
        } else if let Some((key, value)) = line.strip_prefix("    ").and_then(|line| line.split_once(':')) {
            objects.entry(object).or_default().insert(key, value.trim().trim_matches('\''));
        }
    }
    objects
}

/// What the drive says about itself, if udisks knows.
fn health(device: &mut Device, drive: &HashMap<&str, &str>) {
    let number = |key: &str| drive.get(key).and_then(|value| value.parse::<f64>().ok()).unwrap_or(0.0);
    // Zero until it was asked.
    if number("SmartUpdated") <= 0.0 {
        return;
    }
    let failing = drive.get("SmartFailing") == Some(&"true")
        || drive.get("SmartCriticalWarning").is_some_and(|warning| !warning.is_empty());
    let worn = number("SmartNumBadSectors") > 0.0 || number("SmartNumAttributesFailing") > 0.0;
    if failing {
        device.fact(tr!("Health"), tr!("Failing").to_string());
        device.problem("health", tr!("This drive reports a problem. Back up what is on it."));
    } else if worn {
        device.fact(tr!("Health"), tr!("Warning").to_string());
        device.problem("health", tr!("This drive has bad parts. Back up what is on it."));
    } else {
        device.fact(tr!("Health"), tr!("Healthy").to_string());
    }
    // In kelvin, and in seconds or hours.
    let kelvin = number("SmartTemperature");
    if kelvin > 0.0 {
        device.fact(tr!("Temperature"), format!("{:.0} °C", kelvin - 273.15));
    }
    let hours = number("SmartPowerOnSeconds") / 3600.0 + number("SmartPowerOnHours");
    if hours >= 1.0 {
        device.fact(tr!("Powered on"), tr!("%1 hours", format!("{hours:.0}")).to_string());
    }
}

fn storage(report: &mut Report) {
    let dump = output("udisksctl", &["dump"]);
    let objects = objects(&dump);
    let mut used = Vec::new();
    // The USB devices that are shown as their drive.
    let mut drives = Vec::new();
    for path in entries("/sys/block") {
        let id = name(&path);
        if !path.join("device").exists() {
            continue;
        }
        let real = path.canonicalize().unwrap_or_default();
        let place = real.to_string_lossy();
        let capacity = value(&path, "size").parse::<u64>().unwrap_or(0).saturating_mul(512);
        let model = first(value(&path, "device/model"), || id.clone());
        let mut device = Device {
            name: model.clone(),
            id: model,
            kind: "storage",
            connection: id.clone(),
            details: if capacity == 0 { String::new() } else { size(capacity) },
            ..Device::default()
        };
        let ata = place.split('/').find_map(|part| part.strip_prefix("ata")?.parse::<u32>().ok());
        if place.contains("/usb") {
            device.fact(tr!("Type"), "USB");
        } else if place.contains("/nvme") {
            device.fact(tr!("Type"), "NVMe");
            if let Some(card) = real.ancestors().find(|path| path.join("current_link_speed").exists()) {
                device.current = link(card, "current_link_speed", "current_link_width");
                device.maximum = link(card, "max_link_speed", "max_link_width");
                if !device.current.is_empty() && device.current != device.maximum {
                    device.problem("slow", tr!("This drive's PCIe link runs below what the drive can do."));
                }
            }
        } else if let Some(ata) = ata {
            used.push(ata);
            device.fact(tr!("Type"), "SATA");
            let speed = value(Path::new(&format!("/sys/class/ata_link/link{ata}")), "sata_spd");
            if speed.ends_with("Gbps") {
                device.current = speed;
            }
        }
        let block = format!("/org/freedesktop/UDisks2/block_devices/{id}");
        if let Some(drive) = objects
            .get(block.as_str())
            .and_then(|block| block.get("Drive"))
            .and_then(|path| objects.get(path))
        {
            health(&mut device, drive);
            // The kernel cuts the model after 16 letters.
            if let Some(model) = drive.get("Model").filter(|model| !model.is_empty()) {
                device.name = (*model).into();
                device.id = (*model).into();
            }
        }
        if is_external(&id) {
            device.eject = id;
            device.plugged = true;
            if let Some(usb) = real.ancestors().find(|path| path.join("idVendor").is_file()) {
                let place = format!("USB {}", name(usb));
                if let Some(plug) = report.rows.iter().find(|row| row.connection == place) {
                    device.port = plug.port;
                    device.via.clone_from(&plug.via);
                    device.upstream.clone_from(&plug.upstream);
                    device.current.clone_from(&plug.current);
                    device.maximum.clone_from(&plug.maximum);
                    if device.issue.is_empty() {
                        (device.issue, device.note) = (plug.issue, plug.note.clone());
                    }
                    device.diagnosis.clone_from(&plug.diagnosis);
                    drives.push(place);
                }
            }
        }
        report.rows.push(device);
    }
    report.rows.retain(|row| row.kind != "usb" || !drives.contains(&row.connection));
    let mut free: Vec<u32> = entries("/sys/class/ata_link")
        .filter_map(|link| name(&link).strip_prefix("link")?.parse().ok())
        .filter(|number| !used.contains(number))
        .collect();
    free.sort_unstable();
    if !free.is_empty() {
        let free = free.iter().map(u32::to_string).collect::<Vec<_>>().join(", ");
        report.free.push((tr!("Free SATA ports").to_string(), free));
    }
}

fn fastest_link(text: &str) -> Option<u32> {
    let (_, modes) = text.split_once("Supported link modes:")?;
    modes
        .lines()
        .take_while(|line| !line.contains(':'))
        .flat_map(str::split_whitespace)
        .filter_map(|mode| mode.split_once("base")?.0.parse().ok())
        .max()
}

/// Signal and band of a wireless connection, without the name of the network.
fn wireless_link(device: &mut Device, text: &str) {
    let field = |key: &str| text.lines().find_map(|line| line.trim().strip_prefix(key)).map(str::trim);
    if let Some(signal) = field("signal:") {
        device.fact(tr!("Signal"), signal);
    }
    if let Some(frequency) = field("freq:").and_then(|frequency| frequency.parse::<f64>().ok()) {
        let band = if frequency < 3000.0 {
            "2.4 GHz"
        } else if frequency < 5900.0 {
            "5 GHz"
        } else {
            "6 GHz"
        };
        device.fact(tr!("Band"), band);
    }
    if let Some(speed) = field("tx bitrate:") {
        device.fact(tr!("Sending at"), speed);
    }
}

fn network(report: &mut Report) {
    for path in entries("/sys/class/net") {
        if !path.join("device").exists() {
            continue;
        }
        let id = name(&path);
        let wireless = path.join("wireless").exists();
        let current = value(&path, "speed");
        let duplex = value(&path, "duplex");
        let maximum = (!wireless && !id.starts_with('-'))
            .then(|| {
                ["/usr/sbin/ethtool", "/usr/bin/ethtool"]
                    .into_iter()
                    .find_map(|tool| fastest_link(&output(tool, &[&id])))
            })
            .flatten();
        let below = current
            .parse::<u32>()
            .ok()
            .zip(maximum)
            .is_some_and(|(current, max)| current > 0 && current < max);
        let statistic = |key: &str| value(&path, &format!("statistics/{key}")).parse::<u64>().unwrap_or(0);
        let errors = statistic("rx_errors").saturating_add(statistic("tx_errors"));
        let packets = statistic("rx_packets").saturating_add(statistic("tx_packets"));
        let mut device = Device {
            kind: "network",
            connection: if wireless { "Wi-Fi".into() } else { "Ethernet".into() },
            current: rate(&current, "Mbps"),
            maximum: maximum.map(|speed| format!("{speed} Mbps")).unwrap_or_default(),
            details: duplex.clone(),
            name: id.clone(),
            ..Device::default()
        };
        if errors > 0 {
            device.fact(tr!("Errors"), errors.to_string());
        }
        if wireless {
            wireless_link(&mut device, &output("/usr/sbin/iw", &["dev", &id, "link"]));
        }
        if errors > 100 && errors > packets / 1000 {
            device.problem(
                "health",
                tr!("This connection has many errors. Check the cable or the switch port."),
            );
        } else if duplex == "half" {
            device.problem("slow", tr!("This connection reports half duplex."));
        } else if below {
            device.problem("slow", tr!("This connection negotiated below the adapter's maximum speed."));
        }
        report.rows.push(device);
    }
}

fn bluetooth(report: &mut Report) {
    let mut adapter = false;
    for path in entries("/sys/class/bluetooth") {
        let id = name(&path);
        if id.strip_prefix("hci").is_some_and(|id| id.parse::<u32>().is_ok()) {
            report.rows.push(Device { name: id, kind: "bluetooth", ..Device::default() });
            adapter = true;
        }
    }
    if !adapter {
        return;
    }
    for line in output("bluetoothctl", &["devices", "Connected"]).lines() {
        let Some((address, title)) = line.strip_prefix("Device ").and_then(|line| line.split_once(' '))
        else {
            continue;
        };
        let mut device = Device {
            name: title.into(),
            kind: "bluetooth",
            connection: "Bluetooth".into(),
            plugged: true,
            ..Device::default()
        };
        let battery = output("bluetoothctl", &["info", address]).lines().find_map(|line| {
            line.trim()
                .strip_prefix("Battery Percentage:")?
                .split_once('(')?
                .1
                .strip_suffix(')')
                .map(str::to_owned)
        });
        if let Some(battery) = battery {
            device.fact(tr!("Battery"), format!("{battery} %"));
        }
        report.rows.push(device);
    }
}

/// The slots of the memory, as systemd reads them from the board at the start.
fn slots(data: &str, report: &mut Report) {
    let mut empty = Vec::new();
    for number in 0.. {
        let field = |key: &str| property(data, &format!("MEMORY_DEVICE_{number}_{key}"));
        let locator = field("LOCATOR");
        if locator.is_empty() {
            break;
        }
        let Some(capacity) = field("SIZE").parse::<u64>().ok().filter(|size| *size > 0) else {
            empty.push(locator.to_owned());
            continue;
        };
        let part = field("PART_NUMBER").trim();
        let mut device = Device {
            name: first(part.into(), || locator.into()),
            id: part.into(),
            kind: "memory",
            connection: locator.into(),
            current: rate(field("CONFIGURED_SPEED_MTS"), "MT/s"),
            maximum: rate(field("SPEED_MTS"), "MT/s"),
            details: format!("{} · {}", size(capacity), field("TYPE")),
            ..Device::default()
        };
        device.fact(tr!("Part number"), part);
        let measured = |key: &str| field(key).parse::<u32>().unwrap_or(0);
        if measured("CONFIGURED_SPEED_MTS") > 0 && measured("CONFIGURED_SPEED_MTS") < measured("SPEED_MTS") {
            device.problem("slow", tr!("Memory is configured below its rated speed."));
        }
        report.rows.push(device);
    }
    if !empty.is_empty() {
        report.free.push((tr!("Free memory slots").to_string(), empty.join(", ")));
    }
}

fn memory(report: &mut Report) {
    slots(&udev("+dmi:id"), report);
    if report.rows.iter().any(|row| row.kind == "memory") {
        return;
    }
    // Older systems only tell through the error checking of the memory.
    for path in entries("/sys/devices/system/edac/mc") {
        for slot in entries(path) {
            let Some(capacity) = value(&slot, "size").parse::<u64>().ok().filter(|size| *size > 0) else {
                continue;
            };
            report.rows.push(Device {
                name: first(value(&slot, "dimm_label"), || name(&slot)),
                kind: "memory",
                connection: value(&slot, "dimm_location"),
                details: format!(
                    "{} · {}",
                    size(capacity.saturating_mul(1024 * 1024)),
                    value(&slot, "dimm_mem_type")
                ),
                ..Device::default()
            });
        }
    }
}

fn audio(report: &mut Report) {
    for path in entries("/sys/class/sound") {
        let id = name(&path);
        if id.strip_prefix("card").is_some_and(|id| id.parse::<u32>().is_ok()) {
            report.rows.push(Device {
                name: first(value(&path, "id"), || id.clone()),
                kind: "audio",
                connection: id,
                ..Device::default()
            });
        }
    }
}

/// The fastest refresh a screen lists for the resolution it prefers, from what it says about itself (EDID).
fn fastest_refresh(edid: &[u8]) -> Option<f64> {
    fn detailed(part: &[u8]) -> Option<(u32, u32, f64)> {
        let clock = f64::from(u16::from_le_bytes([*part.first()?, *part.get(1)?])) * 10_000.0;
        if clock == 0.0 || part.len() < 8 {
            return None;
        }
        let with = |low: usize, high: u8| u32::from(part[low]) | (u32::from(high) << 8);
        let (width, height) = (with(2, part[4] >> 4), with(5, part[7] >> 4));
        let (beside, below) = (with(3, part[4] & 15), with(6, part[7] & 15));
        let total = f64::from(width + beside) * f64::from(height + below);
        (total > 0.0).then(|| (width, height, clock / total))
    }
    let base = edid.get(..128)?;
    let (width, height, mut fastest) = detailed(&base[54..72])?;
    let mut add = |mode: Option<(u32, u32, f64)>| {
        if let Some((across, down, refresh)) = mode
            && (across, down) == (width, height)
        {
            fastest = fastest.max(refresh);
        }
    };
    base[72..126].as_chunks::<18>().0.iter().for_each(|part| add(detailed(part)));
    for more in edid[128..].as_chunks::<128>().0 {
        match more[0] {
            // CTA-861: the same kind of entries, from where it says.
            2 if more[2] >= 4 => {
                more.get(usize::from(more[2])..127)
                    .into_iter()
                    .flat_map(|rest| rest.as_chunks::<18>().0)
                    .for_each(|part| add(detailed(part)));
            }
            // DisplayID: blocks, of which types I and VII list timings of 20 bytes.
            0x70 => {
                let mut at = 5;
                while let Some(&[tag, _, length]) = more.get(at..at + 3).filter(|_| at < 126) {
                    let Some(block) = more.get(at + 3..at + 3 + usize::from(length)) else { break };
                    // The clock counts in 10 kHz in the first, and in 1 kHz in the other.
                    let unit = match tag {
                        0x03 => 10_000.0,
                        0x22 => 1000.0,
                        _ => 0.0,
                    };
                    if unit > 0.0 {
                        for timing in block.as_chunks::<20>().0 {
                            let number = |low: usize| {
                                u32::from(u16::from_le_bytes([timing[low], timing[low + 1]]) & 0x7fff) + 1
                            };
                            let clock =
                                f64::from(u32::from_le_bytes([timing[0], timing[1], timing[2], 0]) + 1)
                                    * unit;
                            let total = f64::from(number(4) + number(6)) * f64::from(number(12) + number(14));
                            add(Some((number(4), number(12), clock / total)));
                        }
                    }
                    if length == 0 {
                        break;
                    }
                    at += 3 + usize::from(length);
                }
            }
            _ => {}
        }
    }
    Some(fastest)
}

fn screens(report: &mut Report) {
    for path in entries("/sys/class/drm") {
        // "card0-DP-2" is the connector DP-2, which is also what the screen is called.
        let title = name(&path);
        let Some((card, connector)) = title.split_once('-') else { continue };
        if !card.starts_with("card") || value(&path, "status") != "connected" {
            continue;
        }
        if let Some(refresh) = fastest_refresh(&fs::read(path.join("edid")).unwrap_or_default()) {
            report.modes.insert(connector.into(), refresh);
        }
    }
}

#[test]
fn advertised_speed_is_not_the_adapter_ceiling() {
    let text = "Supported link modes: 100baseT/Full\n    1000baseT/Full\nAdvertised link modes: 100baseT/Full\nSpeed: 100Mb/s";
    assert_eq!(fastest_link(text), Some(1000));
}

#[test]
fn a_usb_3_device_says_how_fast_it_can_be() {
    // Power saving, then SuperSpeed.
    let three = [5, 15, 22, 0, 2, 7, 16, 2, 2, 0, 0, 0, 10, 16, 3, 0, 14, 0, 1, 10, 255, 7];
    assert_eq!(usb_capability(&three), Some(5000));
    // SuperSpeed Plus at 10 Gbps.
    let plus =
        [5, 15, 25, 0, 1, 20, 16, 10, 0, 1, 0, 0, 0, 0, 0x11, 0, 0, 0x30, 0x40, 10, 0, 0xb0, 0x40, 10, 0];
    assert_eq!(usb_capability(&plus), Some(10_000));
    assert_eq!(usb_capability(&[5, 15, 12, 0, 1, 7, 16, 2, 2, 0, 0, 0]), None);
    assert_eq!(usb_capability(&[5, 15, 9, 0, 1, 0, 16, 3]), None);
}

#[test]
fn a_screen_lists_how_often_it_can_refresh() {
    // 1920 × 1080: 148.5 MHz over 2200 × 1125 is 60 Hz, and 356.4 MHz is 144 Hz.
    let mode = |clock: u16| {
        let [low, high] = clock.to_le_bytes();
        [low, high, 0x80, 0x18, 0x71, 0x38, 0x2d, 0x40, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    };
    let mut edid = [0u8; 128];
    edid[54..72].copy_from_slice(&mode(14_850));
    assert_eq!(fastest_refresh(&edid).map(f64::round), Some(60.0));
    edid[72..90].copy_from_slice(&mode(35_640));
    assert_eq!(fastest_refresh(&edid).map(f64::round), Some(144.0));
    assert_eq!(fastest_refresh(&[0; 20]), None);
}

#[test]
fn memory_slots_and_drive_health_are_read() {
    let mut report = Report::default();
    slots(
        "E:MEMORY_DEVICE_0_LOCATOR=DIMM1\nE:MEMORY_DEVICE_0_SIZE=17179869184\nE:MEMORY_DEVICE_0_SPEED_MTS=3200\nE:MEMORY_DEVICE_0_CONFIGURED_SPEED_MTS=2400\nE:MEMORY_DEVICE_1_LOCATOR=DIMM2\nE:MEMORY_DEVICE_1_PRESENT=0\n",
        &mut report,
    );
    assert_eq!((report.rows.len(), report.rows[0].issue), (1, "slow"));
    assert_eq!(report.free[0].1, "DIMM2");

    let found = objects(
        "/drive:\n  org.freedesktop.UDisks2.Drive.Ata:\n    SmartUpdated:   5\n    SmartFailing:   true\n",
    );
    let mut device = Device::default();
    health(&mut device, &found["/drive"]);
    assert_eq!(device.issue, "health");
}
