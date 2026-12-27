//! How much the network was used on each day, by the whole computer and by each app. Never what for, or where to.

use crate::tr;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::files::size;
use crate::traffic::Reading;

/// Older days are forgotten.
const DAYS: i64 = 92;

/// When to tell the user, in gigabytes. 0 is never.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Limits {
    /// Of the whole computer.
    pub day: u32,
    /// In a month of the calendar.
    pub month: u32,
    /// Of each app in a day.
    pub app: u32,
    /// An app uses the network that never did in the last 3 months.
    pub new_apps: bool,
}

/// Bytes down and up.
type Bytes = (u64, u64);

#[derive(Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Usage {
    /// By their ids.
    apps: BTreeMap<String, About>,
    /// By their numbers, which grow by one each day.
    days: BTreeMap<i64, Day>,
    /// What the user was told about already, see `warn`.
    told: BTreeSet<String>,
    /// The counters at the last moment.
    #[serde(skip)]
    last: Option<Last>,
    /// Apps that were not there before, until `warn` tells about them.
    #[serde(skip)]
    new: Vec<String>,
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
            if self.apps.insert(app.id.clone(), about).is_none() {
                self.new.push(app.id.clone());
            }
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
        self.told.clear();
        self.new.clear();
    }

    /// What to tell the user now, each only once. `month` is the first day of this month.
    pub fn warn(&mut self, limits: Limits, today: i64, month: i64) -> Vec<String> {
        let new = std::mem::take(&mut self.new);
        let mut texts = Vec::new();
        // On the first day all of them are new.
        if limits.new_apps && self.days.first_key_value().is_some_and(|(first, _)| *first < today) {
            let names = new.iter().filter_map(|id| self.apps.get(id));
            texts.extend(names.map(|app| tr!("%1 uses the network for the first time.", app.name)));
        }
        let told = &mut self.told;
        // Those of other days don't matter any more.
        told.retain(|key| {
            [format!("d{today}"), format!("m{month}")].iter().any(|start| key.starts_with(start))
        });
        let mut check = |key: String, used: Bytes, limit: u32, what: &str, is_month: bool| {
            if limit > 0 && used.0 + used.1 >= u64::from(limit) * 1_000_000_000 && told.insert(key) {
                let used = size(used.0 + used.1);
                texts.push(if is_month {
                    tr!("%1 used %2 this month. You wanted to know at %3 GB.", what, used, limit)
                } else {
                    tr!("%1 used %2 today. You wanted to know at %3 GB.", what, used, limit)
                });
            }
        };
        if let Some(day) = self.days.get(&today) {
            check(format!("d{today}:{}", limits.day), day.all, limits.day, tr!("This computer"), false);
            for (id, bytes) in &day.apps {
                let name = self.apps.get(id).map_or(id, |app| &app.name);
                check(format!("d{today}:{}:{id}", limits.app), *bytes, limits.app, name, false);
            }
        }
        let sum = self.days.range(month..=today).fold((0, 0), |mut sum, (_, day)| {
            plus(&mut sum, day.all);
            sum
        });
        check(format!("m{month}:{}", limits.month), sum, limits.month, tr!("This computer"), true);
        texts
    }

    /// Every day and app as a table for other programs. `date` writes the number of a day.
    pub fn table(&self, date: impl Fn(i64) -> String) -> String {
        // A program for tables would run a name that begins like a formula.
        let text = |text: &str| {
            let is_formula = text.starts_with(['=', '+', '-', '@', '\t', '\r']);
            format!("\"{}{}\"", if is_formula { "'" } else { "" }, text.replace('"', "\"\""))
        };
        let mut lines = vec!["Date,App,Downloaded bytes,Uploaded bytes".to_string()];
        for (number, day) in &self.days {
            let date = date(*number);
            for (id, (down, up)) in &day.apps {
                let name = self.apps.get(id).map_or(id, |app| &app.name);
                lines.push(format!("{date},{},{down},{up}", text(name)));
            }
            lines.push(format!("{date},\"Whole computer\",{},{}", day.all.0, day.all.1));
        }
        lines.join("\r\n") + "\r\n"
    }

    /// What to show for this many days, with `today` as the last one. If one of them is chosen, only that one counts,
    /// and if an app is, the graph is of that.
    pub fn show(&self, today: i64, days: i64, chosen: Option<i64>, app: Option<&str>) -> Value {
        let all_days = today - days + 1..=today;
        let graph = all_days.clone().map(|number| {
            let day = self.days.get(&number);
            let (down, up) = match app {
                Some(app) => day.and_then(|day| day.apps.get(app)).copied(),
                None => day.map(|day| day.all),
            }
            .unwrap_or_default();
            json!([number, down, up, size(down), size(up)])
        });
        let graph: Vec<Value> = graph.collect();
        let shown = chosen.filter(|day| all_days.contains(day)).map_or(all_days, |day| day..=day);
        let (mut all, mut apps) = ((0, 0), BTreeMap::<&String, Bytes>::new());
        for (_, day) in self.days.range(shown) {
            plus(&mut all, day.all);
            for (id, bytes) in &day.apps {
                plus(apps.entry(id).or_default(), *bytes);
            }
        }
        let known = apps.values().fold((0, 0), |mut sum, bytes| {
            plus(&mut sum, *bytes);
            sum
        });
        let row = |bytes: Bytes| {
            json!({"down": size(bytes.0), "up": size(bytes.1), "used": size(bytes.0 + bytes.1),
            "bytes": [bytes.0, bytes.1, bytes.0 + bytes.1]})
        };
        let mut apps: Vec<_> = apps.into_iter().collect();
        apps.sort_by_key(|(id, bytes)| (std::cmp::Reverse(bytes.0 + bytes.1), *id));
        let rows = apps.into_iter().map(|(id, bytes)| {
            let about =
                self.apps.get(id).cloned().unwrap_or_else(|| About { name: id.clone(), icon: String::new() });
            let mut row = row(bytes);
            row["id"] = id.clone().into();
            row["name"] = about.name.into();
            row["icon"] = about.icon.into();
            row["active"] = true.into();
            row
        });
        json!({
            "days": days,
            "day": chosen,
            "app": app,
            "graph": graph,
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
        Reading {
            at: Instant::now(),
            down,
            up,
            networks: Vec::new(),
            apps: Some(apps.iter().map(used).collect()),
        }
    }

    #[test]
    fn days_add_up() {
        let mut usage = Usage::default();
        assert!(!usage.add(100, &reading(5000, 500, &[("a", 9, 9)])), "what was before doesn't count");
        assert!(usage.add(100, &reading(8000, 600, &[("a", 1009, 9), ("b", 500, 0)])));
        assert!(!usage.add(100, &reading(8000, 600, &[("a", 1009, 9), ("b", 500, 0)])));
        assert!(usage.add(101, &reading(9000, 600, &[("a", 2009, 9)])));
        let mut usage = Usage::read(&usage.text());
        let today = usage.show(101, 1, None, None);
        assert_eq!((&today["all"]["down"], today["apps"].as_array().unwrap().len()), (&json!("1 KB"), 1));
        let week = usage.show(101, 7, None, None);
        assert_eq!((&week["all"]["down"], &week["all"]["up"]), (&json!("4 KB"), &json!("100 bytes")));
        assert_eq!((&week["apps"][0]["name"], &week["apps"][0]["used"]), (&json!("A"), &json!("2 KB")));
        assert_eq!(week["other"]["down"], "2 KB", "3000 + 1000 without 2000 and 500");

        // A network that goes away is no use, and after a restart the counters begin again.
        assert!(!usage.add(101, &reading(9000, 600, &[])));
        assert!(!usage.add(101, &reading(10, 10, &[])));
        assert_eq!(usage.show(101, 7, None, None), week);
        assert_eq!(week["graph"].as_array().unwrap().len(), 7);
        let one = usage.show(101, 7, Some(100), Some("b"));
        assert_eq!(
            (&one["all"]["down"], &one["graph"][5]),
            (&json!("3 KB"), &json!([100, 500, 0, "500 bytes", "0 bytes"]))
        );
        let table = usage.table(|day| format!("day {day}"));
        assert_eq!(table.lines().nth(1), Some("day 100,\"A\",1000,0"));
        assert_eq!(table.lines().last(), Some("day 101,\"Whole computer\",1000,0"));
        // Old days go, with the apps that were only there.
        assert!(usage.add(100 + DAYS, &reading(20, 10, &[])));
        assert_eq!(usage.days.len(), 2);
        assert_eq!(usage.apps.keys().collect::<Vec<_>>(), ["a"]);
        usage.clear();
        assert_eq!(usage.text(), "");
        assert_eq!(Usage::read("{damaged"), Usage::default());
    }

    #[test]
    fn a_warning_comes_once() {
        const GB: u64 = 1_000_000_000;
        let limits = Limits { day: 2, month: 3, app: 1, new_apps: true };
        let mut usage = Usage::default();
        usage.add(100, &reading(0, 0, &[]));
        usage.add(100, &reading(GB / 2, 0, &[("a", GB / 2, 0)]));
        assert!(usage.warn(limits, 100, 90).is_empty(), "everything is new on the first day");
        usage.add(101, &reading(2 * GB, 0, &[("a", GB, 0), ("b", GB, 0)]));
        assert_eq!(
            usage.warn(limits, 101, 90),
            ["B uses the network for the first time.", "B used 1.0 GB today. You wanted to know at 1 GB."]
        );
        usage.add(101, &reading(3 * GB, 0, &[("a", GB, 0), ("b", GB, 0)]));
        let told = usage.warn(limits, 101, 90);
        assert_eq!(told.len(), 2, "the day and the month: {told:?}");
        let mut usage = Usage::read(&usage.text());
        assert!(usage.warn(limits, 101, 90).is_empty(), "not again after a restart");
        assert_eq!(usage.warn(Limits { day: 1, ..limits }, 101, 90).len(), 1, "a new limit counts again");
        assert!(usage.warn(Limits::default(), 101, 90).is_empty());
    }

    #[test]
    fn a_name_is_never_a_formula() {
        let mut usage = Usage::default();
        usage.add(1, &reading(0, 0, &[]));
        usage.add(1, &reading(5, 5, &[("=cmd(\"x\")", 5, 5)]));
        assert!(usage.table(|_| "d".into()).contains("d,\"'=CMD(\"\"X\"\")\",5,5"));
    }
}
