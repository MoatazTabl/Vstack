//! Why a USB device runs as fast as it does: what it can do, what the port and the way to it can do, and what
//! went wrong since it was plugged in. Linux only for now.

use std::fs;
use std::path::Path;

use serde::Serialize;
use vstack_logic::tr;

use crate::devices_linux::{link, name, output, usb_capability, usb_name, value};

#[derive(Clone, Default, Serialize)]
pub(crate) struct Step {
    pub label: String,
    pub value: String,
    pub detail: String,
    /// For the bar. 0 where it isn't a speed.
    pub mbps: f64,
}

#[derive(Clone, Default, Serialize)]
pub(crate) struct Check {
    pub label: String,
    pub value: String,
    pub bad: bool,
}

#[derive(Clone, Default, Serialize)]
pub(crate) struct Diagnosis {
    /// One sentence: what limits it.
    pub verdict: String,
    pub good: bool,
    pub chain: Vec<Step>,
    pub checks: Vec<Check>,
    /// Megabytes of files each second that the link carries at most, as they usually turn out.
    pub ceiling: f64,
}

/// What a link of so many Mbps is called, and what is left of it for files.
fn kind(mbps: f64) -> (&'static str, f64) {
    match mbps as u64 {
        0..2 => ("USB 1.0 Low Speed", 0.15),
        2..100 => ("USB 1.1 Full Speed", 1.0),
        100..1000 => ("USB 2.0 High Speed", 40.0),
        1000..8000 => ("USB 3.2 Gen 1", 450.0),
        8000..15000 => ("USB 3.2 Gen 2", 1000.0),
        _ => ("USB 3.2 Gen 2×2", 2000.0),
    }
}

fn shown(mbps: f64) -> String {
    if mbps >= 1000.0 { format!("{} Gbps", mbps / 1000.0) } else { format!("{mbps} Mbps") }
}

/// What holds it back. `hub` is the slowest hub on the way, with its name.
fn verdict(now: f64, device: f64, port: f64, hub: Option<(&str, f64)>) -> (bool, String) {
    if now >= device {
        let more = if port > now {
            tr!("Running at the device's own top speed, %1. The port could do more.", shown(now))
        } else {
            tr!("Running at its full speed, %1.", shown(now))
        };
        return (true, more.to_string());
    }
    let text = if let Some((hub, speed)) = hub.filter(|(_, speed)| *speed < device) {
        tr!(
            "The hub \"%1\" is the limit: it runs at %2, the device can do %3.",
            hub,
            shown(speed),
            shown(device)
        )
    } else if port < device {
        tr!(
            "The port is the limit: it carries %1, the device can do %2. Use a faster port.",
            shown(port),
            shown(device)
        )
    } else {
        tr!(
            "Port and device can both do more than the %1 they agreed on. Try another cable, plug it straight in, and check the plug.",
            shown(now)
        )
    };
    (false, text.to_string())
}

fn number(path: &Path, key: &str) -> f64 {
    value(path, key).parse().unwrap_or(0.0)
}

/// How often the kernel had to reset the device or met an error, since it was plugged in. `log` is the kernel's
/// since the start.
fn troubles(log: &str, id: &str, disks: &[String]) -> (usize, usize) {
    let device = format!("usb {id}: ");
    let start = log
        .lines()
        .collect::<Vec<_>>()
        .iter()
        .rposition(|line| {
            line.contains(&device) && line.contains(" USB device number ") && line.contains(": new ")
        })
        .unwrap_or(0);
    let mine = |line: &&str| {
        line.contains(&device)
            || disks
                .iter()
                .any(|disk| line.contains(&format!("[{disk}]")) || line.contains(&format!("dev {disk},")))
    };
    let lines = log.lines().skip(start).filter(mine).map(str::to_ascii_lowercase);
    lines.fold((0, 0), |(resets, errors), line| {
        let reset = line.contains("reset ") && line.contains("usb device");
        let error = line.contains("error") || line.contains("failed") || line.contains("over-current");
        (resets + usize::from(reset), errors + usize::from(error && !reset))
    })
}

/// The kernel's messages about USB and disks since the start, or nothing if the user may not read them.
pub(crate) fn kernel_log() -> String {
    output("journalctl", &["-k", "-b", "-q", "--no-pager", "-o", "cat"])
}

/// `path` is the device in /sys/bus/usb/devices.
pub(crate) fn diagnose(path: &Path, log: &str) -> Diagnosis {
    let id = name(path);
    let now = number(path, "speed");
    let capable = usb_capability(&fs::read(path.join("bos_descriptors")).unwrap_or_default());
    // Older devices don't say, and what they run at is what they are made for.
    let device = capable.map_or(now, f64::from).max(now);
    let real = path.canonicalize().unwrap_or_default();

    // A USB 3 socket is one port for each speed, and belongs to two hubs.
    let port_path = path.join("port").canonicalize().unwrap_or_default();
    let speed_of = |port: &Path| port.parent().and_then(Path::parent).map_or(0.0, |hub| number(hub, "speed"));
    let port = speed_of(&port_path)
        .max(port_path.join("peer").canonicalize().ok().map_or(0.0, |peer| speed_of(&peer)))
        .max(now);

    let hubs: Vec<(String, f64)> = real
        .ancestors()
        .skip(1)
        .filter(|hub| hub.join("idVendor").is_file() && name(hub).contains('-'))
        .map(|hub| (usb_name(hub), number(hub, "speed")))
        .collect();
    let slowest = hubs.iter().min_by(|a, b| a.1.total_cmp(&b.1));
    let (good, verdict) = verdict(now, device, port, slowest.map(|(hub, speed)| (hub.as_str(), *speed)));

    let step = |label: &str, mbps: f64, detail: String| Step {
        label: label.into(),
        value: shown(mbps),
        detail,
        mbps,
    };
    let version = value(path, "version");
    let mut chain = vec![step(tr!("Device can do"), device, format!("{} · USB {version}", kind(device).0))];
    let number_of_port = id.rsplit(['-', '.']).next().unwrap_or_default();
    chain.push(step(tr!("Port can do"), port, tr!("USB port %1", number_of_port).to_string()));
    for (hub, speed) in hubs.iter().rev() {
        chain.push(step(tr!("Through hub"), *speed, hub.clone()));
    }
    // The controller, and its own way to the processor where it has one.
    if let Some(root) = real.ancestors().find(|hub| name(hub).starts_with("usb")) {
        let card = root.parent().unwrap_or(root);
        let way = link(card, "current_link_speed", "current_link_width");
        chain.push(Step {
            label: tr!("Controller").to_string(),
            value: shown(number(root, "speed")),
            detail: [value(root, "product"), way]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" · "),
            mbps: number(root, "speed"),
        });
    }
    chain.push(step(tr!("Running at"), now, kind(now).0.into()));

    let mut checks = Vec::new();
    let mut check = |label: String, value: String, bad: bool| checks.push(Check { label, value, bad });
    let power = value(path, "bMaxPower");
    if !power.is_empty() {
        check(tr!("Power").to_string(), tr!("Asks for up to %1", power).to_string(), false);
    }
    let mut disks = Vec::new();
    // The interfaces say how data moves, and lead to the disks.
    for interface in fs::read_dir(path).into_iter().flatten().flatten().map(|entry| entry.path()) {
        if value(&interface, "bInterfaceClass") != "08" {
            continue;
        }
        let driver = interface.join("driver").read_link().map(|driver| name(&driver)).unwrap_or_default();
        let how = match driver.as_str() {
            "uas" => tr!("Many requests at once (UAS)"),
            "usb-storage" => tr!("One request at a time. Many small files will be slow."),
            _ => continue,
        };
        check(tr!("Transfer").to_string(), how.to_string(), false);
    }
    for disk in fs::read_dir("/sys/block").into_iter().flatten().flatten() {
        if disk.path().canonicalize().is_ok_and(|disk| disk.starts_with(&real)) {
            disks.push(disk.file_name().to_string_lossy().into_owned());
        }
    }
    if !log.is_empty() {
        let (resets, errors) = troubles(log, &id, &disks);
        let text = if resets + errors == 0 {
            tr!("None since it was plugged in").to_string()
        } else {
            tr!("%1 resets and %2 errors. Often a bad cable or plug, or too little power.", resets, errors)
                .to_string()
        };
        check(tr!("Trouble").to_string(), text, resets + errors > 0);
    }
    if value(&path.join("power"), "control") == "auto" {
        check(tr!("Sleep").to_string(), tr!("The system may put it to sleep when idle").to_string(), false);
    }

    Diagnosis { verdict, good, chain, checks, ceiling: kind(now).1 }
}

#[test]
fn the_slowest_part_is_blamed() {
    assert!(verdict(5000.0, 5000.0, 5000.0, None).0);
    assert!(verdict(480.0, 480.0, 5000.0, None).1.contains("could do more"));
    assert!(verdict(480.0, 5000.0, 480.0, None).1.starts_with("The port is the limit"));
    assert!(verdict(480.0, 5000.0, 5000.0, Some(("Dock", 480.0))).1.contains("\"Dock\""));
    assert!(verdict(480.0, 5000.0, 5000.0, None).1.contains("cable"));
}

#[test]
fn only_trouble_since_the_last_plugging_in_counts() {
    let log = "usb 4-1: device descriptor read/64, error -71\n\
        usb 4-1: new SuperSpeed USB device number 3 using xhci_hcd\n\
        usb 4-1: reset SuperSpeed USB device number 3 using xhci_hcd\n\
        sd 6:0:0:0: [sdc] tag#0 FAILED Result: hostbyte=DID_ERROR\n\
        I/O error, dev sdc, sector 5 op 0x1\n\
        usb 4-10: reset high-speed USB device number 9 using xhci_hcd";
    assert_eq!(troubles(log, "4-1", &["sdc".into()]), (1, 2));
}
