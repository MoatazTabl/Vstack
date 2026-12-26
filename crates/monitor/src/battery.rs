//! The battery, if there is one.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Battery {
    pub percent: f64,
    pub state: &'static str,
    /// What goes in or out.
    pub watts: Option<f64>,
    /// Until it is empty or full.
    pub seconds: Option<u64>,
    /// How much it still holds, in percent of when it was new.
    pub health: Option<f64>,
}

#[cfg(target_os = "linux")]
pub fn read() -> Option<Battery> {
    let all = std::fs::read_dir("/sys/class/power_supply").ok()?.flatten().map(|entry| entry.path());
    let read = |folder: &std::path::Path, name: &str| {
        std::fs::read_to_string(folder.join(name)).ok().map(|text| text.trim().to_string())
    };
    // A mouse or a keyboard may have one too, which says that it is of a device.
    let mut own = all.filter(|folder| {
        read(folder, "type").as_deref() == Some("Battery")
            && read(folder, "scope").as_deref() != Some("Device")
    });
    let folder = own.next()?;
    from_files(|name| read(&folder, name))
}

/// Some count energy in millionths of a watt hour, others charge in those of an ampere hour.
#[cfg(any(target_os = "linux", test))]
fn from_files(read: impl Fn(&str) -> Option<String>) -> Option<Battery> {
    let number = |name: &str| read(name)?.parse::<f64>().ok().map(f64::abs);
    let volts = number("voltage_now").map(|volts| volts / 1e6);
    let energy = |energy: &str, charge: &str| {
        number(energy).map(|energy| energy / 1e6).or_else(|| Some(number(charge)? / 1e6 * volts?))
    };
    let (now, full) = (energy("energy_now", "charge_now"), energy("energy_full", "charge_full"));
    let new = energy("energy_full_design", "charge_full_design");
    let watts = energy("power_now", "current_now").filter(|watts| *watts > 0.05);
    let state = match read("status")?.as_str() {
        "Charging" => "Charging",
        "Discharging" => "In use",
        "Full" => "Full",
        _ => "Not charging",
    };
    let hours = match state {
        "Charging" => full.zip(now).map(|(full, now)| full - now),
        "In use" => now,
        _ => None,
    };
    let hours = hours.zip(watts).map(|(left, watts)| left / watts);
    // Any of these may be missing.
    let hours = hours.filter(|hours| hours.is_finite() && (0.0..100.0).contains(hours));
    Some(Battery {
        percent: number("capacity").or_else(|| Some(now? / full? * 100.0))?.min(100.0),
        state,
        watts,
        seconds: hours.map(|hours| (hours * 3600.0) as u64),
        health: full
            .zip(new)
            .filter(|(_, new)| *new > 0.0)
            .map(|(full, new)| (full / new * 100.0).min(100.0)),
    })
}

#[cfg(windows)]
pub fn read() -> Option<Battery> {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    // SAFETY: only numbers, which it fills in.
    let status = unsafe {
        let mut status: SYSTEM_POWER_STATUS = std::mem::zeroed();
        (GetSystemPowerStatus(&raw mut status) != 0).then_some(status)?
    };
    // 128 means that there is none, 255 that nothing is known.
    if status.BatteryFlag & 128 != 0 || status.BatteryLifePercent > 100 {
        return None;
    }
    let state = match (status.BatteryFlag & 8 != 0, status.ACLineStatus) {
        (true, _) => "Charging",
        (_, 1) => "Not charging",
        _ => "In use",
    };
    let seconds = (status.BatteryLifeTime != u32::MAX).then_some(u64::from(status.BatteryLifeTime));
    Some(Battery { percent: f64::from(status.BatteryLifePercent), state, seconds, ..Battery::default() })
}

#[cfg(target_os = "macos")]
pub fn read() -> Option<Battery> {
    let output = std::process::Command::new("/usr/bin/pmset").args(["-g", "batt"]).output().ok()?;
    from_pmset(&String::from_utf8_lossy(&output.stdout))
}

/// A line has a name, a tab, and then `85%; discharging; 4:32 remaining present: true`.
#[cfg(any(target_os = "macos", test))]
fn from_pmset(text: &str) -> Option<Battery> {
    let line = text.lines().find(|line| line.contains("InternalBattery"))?;
    let mut parts = line.split('\t').nth(1)?.split(';').map(str::trim);
    let percent = parts.next()?.strip_suffix('%')?.parse().ok()?;
    let state = match parts.next()? {
        "charging" | "finishing charge" => "Charging",
        "discharging" => "In use",
        "charged" => "Full",
        _ => "Not charging",
    };
    let left = parts.next().and_then(|left| left.split_whitespace().next()?.split_once(':'));
    let seconds = left.and_then(|(hours, minutes)| {
        Some(hours.parse::<u64>().ok()? * 3600 + minutes.parse::<u64>().ok()? * 60)
    });
    let seconds = seconds.filter(|seconds| *seconds > 0);
    Some(Battery { percent, state, seconds, ..Battery::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_battery_of_linux() {
        let read = |files: &'static [(&str, &str)]| {
            from_files(|name| {
                files.iter().find(|(file, _)| *file == name).map(|(_, text)| (*text).to_string())
            })
        };
        let battery = read(&[
            ("status", "Discharging"),
            ("capacity", "50"),
            ("voltage_now", "10000000"),
            ("charge_now", "2000000"),
            ("charge_full", "4000000"),
            ("charge_full_design", "5000000"),
            ("current_now", "1000000"),
        ])
        .unwrap();
        assert_eq!((battery.percent, battery.state, battery.watts), (50.0, "In use", Some(10.0)));
        assert_eq!((battery.seconds, battery.health), (Some(7200), Some(80.0)));
        let full = read(&[("status", "Full"), ("capacity", "100")]).unwrap();
        assert_eq!((full.state, full.watts, full.seconds), ("Full", None, None));
        // As a laptop tells it that only charges up to a limit.
        let waiting =
            read(&[("status", "Charging"), ("capacity", "92"), ("voltage_now", "16"), ("current_now", "0")])
                .unwrap();
        assert_eq!((waiting.state, waiting.watts, waiting.seconds), ("Charging", None, None));
        assert_eq!(read(&[]), None);
    }

    #[test]
    fn a_battery_of_macos() {
        let text = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=123)\t85%; discharging; 4:32 remaining present: true\n";
        let battery = from_pmset(text).unwrap();
        assert_eq!((battery.percent, battery.state, battery.seconds), (85.0, "In use", Some(16320)));
        let text = " -InternalBattery-0 (id=123)\t100%; charged; 0:00 remaining present: true";
        assert_eq!(from_pmset(text).map(|battery| (battery.state, battery.seconds)), Some(("Full", None)));
        assert_eq!(from_pmset("Now drawing from 'AC Power'\n"), None);
    }
}
