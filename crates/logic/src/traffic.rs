//! How fast the network is used, and by which apps. The systems only count bytes.

use std::collections::HashMap;
use std::time::Instant;

use serde_json::{Value, json};

use crate::files::size;

/// What an app has used so far, since any moment that stays the same.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Used {
    /// What tells it apart from others.
    pub id: String,
    pub name: String,
    /// As a name or a path.
    pub icon: String,
    pub down: u64,
    pub up: u64,
}

/// All counters at one moment.
#[derive(Clone, Debug)]
pub struct Reading {
    pub at: Instant,
    /// Of the whole computer.
    pub down: u64,
    pub up: u64,
    /// Each network device, also those that aren't real ones, such as a VPN: its name, and bytes down and up.
    pub networks: Vec<(String, u64, u64)>,
    /// Nothing if the system doesn't tell. The same app may be there several times.
    pub apps: Option<Vec<Used>>,
}

/// Turns counters into speeds.
#[derive(Default)]
pub struct Speeds {
    last: Option<Reading>,
    /// What each app used while it was looked at.
    sums: HashMap<String, u64>,
    /// And what no app is known for.
    other: u64,
}

struct Row {
    app: Used,
    down: f64,
    up: f64,
    sum: u64,
}

pub fn speed(bytes: f64) -> String {
    match bytes {
        ..1000.0 => format!("{bytes:.0} B/s"),
        ..1e6 => format!("{:.0} KB/s", bytes / 1e3),
        ..1e9 => format!("{:.1} MB/s", bytes / 1e6),
        _ => format!("{:.2} GB/s", bytes / 1e9),
    }
}

/// Several processes of an app count as one.
fn merge(apps: Vec<Used>) -> HashMap<String, Used> {
    let mut merged: HashMap<String, Used> = HashMap::new();
    for app in apps {
        if let Some(known) = merged.get_mut(&app.id) {
            known.down += app.down;
            known.up += app.up;
        } else {
            merged.insert(app.id.clone(), app);
        }
    }
    merged
}

impl Speeds {
    /// What to show after this reading. Nothing after the first one: a speed needs two.
    pub fn add(&mut self, reading: Reading) -> Option<Value> {
        let apps = reading.apps.map(merge);
        let kept = Reading {
            apps: apps.clone().map(|apps| apps.into_values().collect()),
            networks: reading.networks.clone(),
            ..reading
        };
        let last = self.last.replace(kept)?;
        let seconds = (reading.at - last.at).as_secs_f64();
        if seconds <= 0.0 {
            return None;
        }
        // A counter starts again when a network or an app does.
        let since = |now: u64, before: u64| now.saturating_sub(before);
        let (down, up) = (since(reading.down, last.down), since(reading.up, last.up));
        let networks = reading.networks.iter().filter_map(|(name, down, up)| {
            let (_, old_down, old_up) = last.networks.iter().find(|(other, ..)| other == name)?;
            let (down, up) = (since(*down, *old_down) as f64 / seconds, since(*up, *old_up) as f64 / seconds);
            Some(
                json!({"name": name, "down": speed(down), "up": speed(up), "downBytes": down, "upBytes": up}),
            )
        });
        let networks: Vec<Value> = networks.collect();
        let before: HashMap<String, (u64, u64)> =
            last.apps.into_iter().flatten().map(|app| (app.id, (app.down, app.up))).collect();
        let (mut known_down, mut known_up) = (0, 0);
        let rows = apps.map(|apps| {
            let mut rows: Vec<Row> = apps
                .into_values()
                .filter_map(|app| {
                    // Of a new one everything counts.
                    let (old_down, old_up) = before.get(&app.id).copied().unwrap_or_default();
                    let (down, up) = (since(app.down, old_down), since(app.up, old_up));
                    known_down += down;
                    known_up += up;
                    let sum = self.sums.entry(app.id.clone()).or_default();
                    *sum += down + up;
                    let sum = *sum;
                    (sum > 0).then_some(Row { app, down: down as f64 / seconds, up: up as f64 / seconds, sum })
                })
                .collect();
            rows.sort_by(|a, b| {
                (b.down + b.up).total_cmp(&(a.down + a.up)).then(b.sum.cmp(&a.sum)).then(a.app.name.cmp(&b.app.name))
            });
            let rows = rows.into_iter().map(|Row { app, down, up, sum }| {
                json!({
                    "id": app.id, "name": app.name, "icon": app.icon, "down": speed(down), "up": speed(up), "used": size(sum),
                    "bytes": [down, up, sum],
                    "active": down + up > 0.0,
                })
            });
            rows.collect::<Vec<_>>()
        });
        let other = rows.is_some().then(|| {
            // Never guessed: only what is left.
            let (down, up) = (since(down, known_down), since(up, known_up));
            self.other += down + up;
            let speed = |bytes: u64| speed(bytes as f64 / seconds);
            json!({"down": speed(down), "up": speed(up), "used": size(self.other)})
        });
        let (down, up) = (down as f64 / seconds, up as f64 / seconds);
        Some(json!({
            "down": speed(down), "up": speed(up), "downBytes": down, "upBytes": up, "apps": rows, "other": other, "networks": networks,
        }))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn used(id: &str, down: u64, up: u64) -> Used {
        Used { id: id.into(), name: id.into(), icon: String::new(), down, up }
    }

    #[test]
    fn counters_become_speeds() {
        let start = Instant::now();
        let mut speeds = Speeds::default();
        let mut read = |seconds, down, up, apps| {
            let networks = vec![("wlan0".to_string(), down, up)];
            speeds.add(Reading { at: start + Duration::from_secs(seconds), down, up, networks, apps })
        };
        assert_eq!(read(0, 5000, 100, Some(vec![used("a", 1000, 0), used("idle", 7, 7)])), None);
        // Two processes of b, which is new. What it had counts, and nothing of a from before.
        let apps = vec![used("a", 3000, 0), used("b", 4000, 100), used("b", 2000, 100), used("idle", 7, 7)];
        let shown = read(2, 15_000, 500, Some(apps)).unwrap();
        assert_eq!((&shown["down"], &shown["up"]), (&json!("5 KB/s"), &json!("200 B/s")));
        let names = |shown: &Value| {
            let apps = shown["apps"].as_array().unwrap();
            apps.iter().map(|app| app["name"].as_str().unwrap().to_string()).collect::<Vec<_>>()
        };
        assert_eq!(names(&shown), ["b", "a"], "the fastest first, without those that did nothing");
        assert_eq!(shown["apps"][0]["id"], "b");
        assert_eq!(shown["apps"][0]["down"], "3 KB/s");
        assert_eq!(shown["apps"][0]["bytes"], json!([3000.0, 100.0, 7000 - 800]));
        assert_eq!(
            (&shown["networks"][0]["name"], &shown["networks"][0]["down"]),
            (&json!("wlan0"), &json!("5 KB/s"))
        );
        assert_eq!(shown["apps"][0]["used"], "7 KB");
        assert_eq!(shown["other"], json!({"down": "1 KB/s", "up": "100 B/s", "used": "3 KB"}));
        // Everything starts again. That is no speed, and a sum stays.
        let shown = read(3, 10, 10, Some(vec![used("a", 0, 0)])).unwrap();
        assert_eq!((&shown["down"], &shown["apps"][0]["used"]), (&json!("0 B/s"), &json!("2 KB")));
        assert_eq!(shown["apps"][0]["active"], false);
        let shown = read(4, 2_000_010, 10, None).unwrap();
        assert_eq!(
            (&shown["down"], &shown["apps"], &shown["other"]),
            (&json!("2.0 MB/s"), &Value::Null, &Value::Null)
        );
    }
}
