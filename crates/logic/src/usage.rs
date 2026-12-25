//! How much the network was used on each day, by the whole computer and by each app. Never what for, or where to.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::files::size;
use crate::traffic::Reading;

/// Older days are forgotten.
const DAYS: i64 = 92;

/// Bytes down and up.
type Bytes = (u64, u64);

#[derive(Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Usage {
    /// By their ids.
    apps: BTreeMap<String, About>,
    /// By their numbers, which grow by one each day.
    days: BTreeMap<i64, Day>,
    /// The counters at the last moment.
    #[serde(skip)]
    last: Option<Last>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
struct About {
    name: String,
    icon: String,
}

#[derive(Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
struct Day {
    all: Bytes,
    apps: BTreeMap<String, Bytes>,
}

#[derive(Debug, Default, PartialEq)]
struct Last {
    all: Bytes,
    apps: HashMap<String, Bytes>,
}

fn plus(sum: &mut Bytes, more: Bytes) {
    sum.0 += more.0;
    sum.1 += more.1;
}

impl Usage {
    /// Empty if the text can't be understood.
    pub fn read(text: &str) -> Self {
        serde_json::from_str(text).unwrap_or_default()
    }

    pub fn text(&self) -> String {
        if self.days.is_empty() { String::new() } else { serde_json::to_string(self).unwrap_or_default() }
    }

    /// Count what was used since the last reading for this day. Returns whether there was something.
    pub fn add(&mut self, day: i64, reading: &Reading) -> bool {
        let mut now = Last { all: (reading.down, reading.up), apps: HashMap::new() };
        for app in reading.apps.iter().flatten() {
            plus(now.apps.entry(app.id.clone()).or_default(), (app.down, app.up));
        }
        let Some(last) = self.last.take() else {
            self.last = Some(now);
            return false;
        };
        // Less than before if a network went away.
        let since = |now: Bytes, last: Bytes| (now.0.saturating_sub(last.0), now.1.saturating_sub(last.1));
        let all = since(now.all, last.all);
        let mut used: Vec<(String, Bytes)> = Vec::new();
        for (id, bytes) in &now.apps {
            // Of a new one everything counts.
            let more = since(*bytes, last.apps.get(id).copied().unwrap_or_default());
            if more != (0, 0) {
                used.push((id.clone(), more));
            }
        }
        self.last = Some(now);
        if all == (0, 0) && used.is_empty() {
            return false;
        }
        for app in reading.apps.iter().flatten().filter(|app| used.iter().any(|(id, _)| *id == app.id)) {
            let about = About { name: app.name.clone(), icon: app.icon.clone() };
            self.apps.insert(app.id.clone(), about);
        }
        let today = self.days.entry(day).or_default();
        plus(&mut today.all, all);
        for (id, more) in used {
            plus(today.apps.entry(id).or_default(), more);
        }
        if self.days.first_key_value().is_some_and(|(first, _)| *first <= day - DAYS) {
            self.days = self.days.split_off(&(day - DAYS + 1));
            let days = &self.days;
            self.apps.retain(|id, _| days.values().any(|day| day.apps.contains_key(id)));
        }
        true
    }

    /// Forget all of it. What is used from now on counts again.
    pub fn clear(&mut self) {
        self.days.clear();
        self.apps.clear();
    }

    /// What to show for this many days, with `today` as the last one.
    pub fn show(&self, today: i64, days: i64) -> Value {
        let (mut all, mut apps) = ((0, 0), BTreeMap::<&String, Bytes>::new());
        for (_, day) in self.days.range(today - days + 1..=today) {
            plus(&mut all, day.all);
            for (id, bytes) in &day.apps {
                plus(apps.entry(id).or_default(), *bytes);
            }
        }
        let known = apps.values().fold((0, 0), |mut sum, bytes| {
            plus(&mut sum, *bytes);
            sum
        });
        let row = |bytes: Bytes| json!({"down": size(bytes.0), "up": size(bytes.1), "used": size(bytes.0 + bytes.1)});
        let mut apps: Vec<_> = apps.into_iter().collect();
        apps.sort_by_key(|(id, bytes)| (std::cmp::Reverse(bytes.0 + bytes.1), *id));
        let rows = apps.into_iter().map(|(id, bytes)| {
            let about =
                self.apps.get(id).cloned().unwrap_or_else(|| About { name: id.clone(), icon: String::new() });
            let mut row = row(bytes);
            row["name"] = about.name.into();
            row["icon"] = about.icon.into();
            row["active"] = true.into();
            row
        });
        json!({
            "days": days,
            "apps": rows.collect::<Vec<_>>(),
            "other": row((all.0.saturating_sub(known.0), all.1.saturating_sub(known.1))),
            "all": row(all),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::traffic::Used;

    fn reading(down: u64, up: u64, apps: &[(&str, u64, u64)]) -> Reading {
        let used = |(id, down, up): &(&str, u64, u64)| Used {
            id: (*id).into(),
            name: id.to_uppercase(),
            icon: String::new(),
            down: *down,
            up: *up,
        };
        Reading { at: Instant::now(), down, up, apps: Some(apps.iter().map(used).collect()) }
    }

    #[test]
    fn days_add_up() {
        let mut usage = Usage::default();
        assert!(!usage.add(100, &reading(5000, 500, &[("a", 9, 9)])), "what was before doesn't count");
        assert!(usage.add(100, &reading(8000, 600, &[("a", 1009, 9), ("b", 500, 0)])));
        assert!(!usage.add(100, &reading(8000, 600, &[("a", 1009, 9), ("b", 500, 0)])));
        assert!(usage.add(101, &reading(9000, 600, &[("a", 2009, 9)])));
        let mut usage = Usage::read(&usage.text());
        let today = usage.show(101, 1);
        assert_eq!((&today["all"]["down"], today["apps"].as_array().unwrap().len()), (&json!("1 KB"), 1));
        let week = usage.show(101, 7);
        assert_eq!((&week["all"]["down"], &week["all"]["up"]), (&json!("4 KB"), &json!("100 bytes")));
        assert_eq!((&week["apps"][0]["name"], &week["apps"][0]["used"]), (&json!("A"), &json!("2 KB")));
        assert_eq!(week["other"]["down"], "2 KB", "3000 + 1000 without 2000 and 500");

        // A network that goes away is no use, and after a restart the counters begin again.
        assert!(!usage.add(101, &reading(9000, 600, &[])));
        assert!(!usage.add(101, &reading(10, 10, &[])));
        assert_eq!(usage.show(101, 7), week);
        // Old days go, with the apps that were only there.
        assert!(usage.add(100 + DAYS, &reading(20, 10, &[])));
        assert_eq!(usage.days.len(), 2);
        assert_eq!(usage.apps.keys().collect::<Vec<_>>(), ["a"]);
        usage.clear();
        assert_eq!(usage.text(), "");
        assert_eq!(Usage::read("{damaged"), Usage::default());
    }
}
