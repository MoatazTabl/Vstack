//! What the kernel counts for the network module. Only for the whole computer so far.

use std::fs;
use std::path::Path;
use std::time::Instant;

use vstack_app::network::Meter;
use vstack_app::traffic::Reading;

pub struct Traffic;

impl Meter for Traffic {
    fn read(&mut self) -> Option<Reading> {
        let text = fs::read_to_string("/proc/net/dev").ok()?;
        // Not those of a VPN or a container: what they carry goes through a real one too.
        let (down, up) = sum(&text, |name| Path::new("/sys/class/net").join(name).join("device").exists());
        Some(Reading { at: Instant::now(), down, up, apps: None })
    }
}

fn sum(text: &str, is_real: impl Fn(&str) -> bool) -> (u64, u64) {
    let rows = text.lines().filter_map(|line| {
        let (name, numbers) = line.split_once(':')?;
        let numbers: Vec<u64> = numbers.split_whitespace().map_while(|number| number.parse().ok()).collect();
        is_real(name.trim()).then_some((*numbers.first()?, *numbers.get(8)?))
    });
    rows.fold((0, 0), |(down, up), (more_down, more_up)| (down + more_down, up + more_up))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_networks_count() {
        let text = "Inter-|   Receive  |  Transmit\n face |bytes    packets errs|bytes\n    lo: 9 1 0 0 0 0 0 0 9 1 0 0 0 0 0 0\n\
                    wlan0: 100 1 0 0 0 0 0 0 20 1 0 0 0 0 0 0\nenp3s0:3 1 0 0 0 0 0 0 4 1 0 0 0 0 0 0\n";
        assert_eq!(sum(text, |name| name != "lo"), (103, 24));
    }
}
