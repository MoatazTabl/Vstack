//! What the user wants to see of a reading, and in which order.

use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use vstack_logic::files::size;
use vstack_logic::tr;
use vstack_logic::traffic::speed;
use vstack_logic::words::count;

use crate::act::priority;
use crate::{Card, Lookup, Matches, Program, Reading};

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// All programs of an app together.
    #[default]
    Apps,
    Programs,
    /// Below the program that started them.
    Tree,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    Name,
    #[default]
    Processor,
    Memory,
    Disk,
    Network,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct View {
    pub mode: Mode,
    pub sort: Sort,
    /// The other way around.
    pub reversed: bool,
    pub search: String,
    /// A new number requests a fresh snapshot, even for the same port or path.
    pub lookup: Option<Lookup>,
    #[serde(skip)]
    pub matches: Option<Box<Matches>>,
    /// Those whose children are hidden in the tree.
    pub closed: HashSet<u32>,
    /// The key of the row whose details are shown.
    pub chosen: Option<String>,
    /// In percent of one core, not of all.
    pub per_core: bool,
}

/// Down and up of each app by its id, in bytes per second.
pub type Network = HashMap<String, (f64, f64)>;

#[derive(Clone, Debug, Default)]
struct Row<'a> {
    key: String,
    name: &'a str,
    icon: &'a str,
    processor: f32,
    memory: u64,
    disk: f64,
    network: Option<(f64, f64)>,
    depth: usize,
    /// Whether there are some below it in the tree.
    has_more: bool,
    is_closed: bool,
    programs: Vec<&'a Program>,
}

impl Row<'_> {
    fn traffic(&self) -> f64 {
        self.network.map_or(-1.0, |(down, up)| down + up)
    }
}

fn matches(program: &Program, words: &str) -> bool {
    if let Some(id) = words.strip_prefix("pid:").and_then(|id| id.trim().parse::<u32>().ok()) {
        return program.id == id;
    }
    let has = |text: &str| text.to_lowercase().contains(words);
    words.is_empty()
        || has(&program.name)
        || has(&program.app.name)
        || has(&program.command)
        || has(&program.user)
        || program.id.to_string() == words
}

fn row(program: &Program) -> Row<'_> {
    Row {
        key: program.id.to_string(),
        name: &program.name,
        icon: program.app.program_icon.as_deref().unwrap_or(&program.app.icon),
        processor: program.processor,
        memory: program.memory,
        disk: program.read + program.written,
        programs: vec![program],
        ..Row::default()
    }
}

fn order(rows: &mut [Row], view: &View) {
    let name = |row: &Row| (row.name.to_lowercase(), row.key.clone());
    match view.sort {
        Sort::Name => rows.sort_by_cached_key(name),
        Sort::Processor => {
            rows.sort_by(|a, b| b.processor.total_cmp(&a.processor).then(b.memory.cmp(&a.memory)))
        }
        Sort::Memory => rows.sort_by_key(|row| Reverse(row.memory)),
        Sort::Disk => rows.sort_by(|a, b| b.disk.total_cmp(&a.disk).then(b.memory.cmp(&a.memory))),
        Sort::Network => {
            rows.sort_by(|a, b| b.traffic().total_cmp(&a.traffic()).then(b.memory.cmp(&a.memory)))
        }
    }
    if view.reversed {
        rows.reverse();
    }
}

fn apps<'a>(programs: &[&'a Program], network: &Network) -> Vec<Row<'a>> {
    let mut apps: HashMap<&str, Row> = HashMap::new();
    for program in programs {
        let app = apps.entry(&program.app.id).or_insert_with(|| Row {
            key: format!("app:{}", program.app.id),
            name: &program.app.name,
            icon: &program.app.icon,
            network: network.get(&program.app.id).copied(),
            ..Row::default()
        });
        app.processor += program.processor;
        app.memory += program.memory;
        app.disk += program.read + program.written;
        app.programs.push(program);
    }
    apps.into_values().collect()
}

/// A program that doesn't match still shows if one below it does.
fn tree<'a>(programs: &'a [Program], view: &View, words: &str) -> Vec<Row<'a>> {
    let known: HashSet<u32> = programs.iter().map(|program| program.id).collect();
    let mut below: HashMap<Option<u32>, Vec<Row>> = HashMap::new();
    for program in programs {
        let parent = program.parent.filter(|parent| known.contains(parent) && *parent != program.id);
        below.entry(parent).or_default().push(row(program));
    }
    for rows in below.values_mut() {
        order(rows, view);
    }
    let mut wanted = HashSet::new();
    let parents: HashMap<u32, u32> =
        programs.iter().filter_map(|program| Some((program.id, program.parent?))).collect();
    for program in programs.iter().filter(|program| matches(program, words)) {
        let mut next = Some(program.id);
        while let Some(id) = next.filter(|id| wanted.insert(*id)) {
            next = parents.get(&id).copied();
        }
    }
    let mut shown = Vec::new();
    let mut left: Vec<(usize, Row)> =
        below.remove(&None).unwrap_or_default().into_iter().rev().map(|row| (0, row)).collect();
    while let Some((depth, mut row)) = left.pop() {
        let id = row.programs[0].id;
        if !wanted.contains(&id) {
            continue;
        }
        let children = below.remove(&Some(id)).unwrap_or_default();
        row.has_more = children.iter().any(|child| wanted.contains(&child.programs[0].id));
        // Whoever searches wants to see what was found.
        row.is_closed = row.has_more && words.is_empty() && view.closed.contains(&id);
        row.depth = depth;
        if !row.is_closed {
            left.extend(children.into_iter().rev().map(|child| (depth + 1, child)));
        }
        shown.push(row);
    }
    shown
}

fn percent(value: f64) -> String {
    if value < 9.95 { format!("{value:.1}%") } else { format!("{value:.0}%") }
}

fn time(seconds: u64) -> String {
    let (days, hours, minutes) = (seconds / 86400, seconds / 3600 % 24, seconds / 60 % 60);
    match (days, hours) {
        (0, 0) => tr!("%1 min", minutes),
        (0, _) => tr!("%1 h %2 min", hours, minutes),
        _ => format!("{} {}", count("%n days", days), tr!("%1 h", hours)),
    }
}

/// Whose parent isn't one of them: they end the others themselves.
fn first_ones<'a>(programs: &[&'a Program]) -> Vec<&'a Program> {
    let ids: HashSet<u32> = programs.iter().map(|program| program.id).collect();
    let is_first = |program: &&&Program| program.parent.is_none_or(|parent| !ids.contains(&parent));
    programs.iter().filter(is_first).copied().collect()
}

pub fn process_tree(programs: &[Program], root: u32) -> Vec<&Program> {
    let Some(main) = programs.iter().find(|program| program.id == root) else { return Vec::new() };
    let mut children: HashMap<u32, Vec<&Program>> = HashMap::new();
    for program in programs {
        if let Some(parent) = program.parent {
            children.entry(parent).or_default().push(program);
        }
    }
    let mut tree = vec![main];
    let mut i = 0;
    while let Some(parent) = tree.get(i) {
        let started = parent.started;
        if let Some(mut children) = children.remove(&parent.id) {
            children.sort_by_key(|child| child.id);
            tree.extend(children.into_iter().filter(|child| child.id != root && child.started >= started));
        }
        i += 1;
    }
    tree
}

pub fn tree_target(tree: &[&Program]) -> bool {
    let protected = |id| id <= 1 || id == std::process::id() || cfg!(target_os = "linux") && id == 2;
    !tree.is_empty() && tree.iter().all(|p| !protected(p.id))
}

pub fn same_tree(tree: &[&Program], reviewed: &[(u32, u64)]) -> bool {
    if !tree_target(tree) || tree.len() != reviewed.len() {
        return false;
    }
    let reviewed: HashSet<_> = reviewed.iter().copied().collect();
    tree.iter().all(|p| reviewed.contains(&(p.id, p.started)))
}

fn details(row: &Row, reading: &Reading, now: u64, cpu: f64) -> Value {
    let first = first_ones(&row.programs);
    let main = first.first().copied().unwrap_or(row.programs[0]);
    let list =
        |programs: &[&Program]| programs.iter().map(|one| json!([one.id, one.started])).collect::<Vec<_>>();
    let (read, written) =
        row.programs.iter().fold((0.0, 0.0), |sum, one| (sum.0 + one.read, sum.1 + one.written));
    let started = row.programs.iter().map(|one| one.started).min().unwrap_or(now);
    let mut ancestry = Vec::new();
    let mut child = main;
    while let Some(parent) =
        child.parent.and_then(|id| reading.programs.iter().find(|p| p.id == id && p.started <= child.started))
    {
        if parent.id == main.id || ancestry.iter().any(|p: &&Program| p.id == parent.id) {
            break;
        }
        ancestry.push(parent);
        child = parent;
    }
    let tree =
        if row.key.starts_with("app:") { Vec::new() } else { process_tree(&reading.programs, main.id) };
    let describe = |p: &&Program| {
        let command =
            if p.command.is_empty() { p.file.to_string_lossy().into_owned() } else { p.command.clone() };
        json!({"id": p.id, "name": p.name, "command": command})
    };
    json!({
        "key": row.key,
        "name": row.name,
        "icon": row.icon,
        "count": row.programs.len(),
        "id": main.id,
        "parent": main.parent,
        "ancestry": ancestry.iter().map(describe).collect::<Vec<_>>(),
        "tree": tree.iter().skip(1).map(describe).collect::<Vec<_>>(),
        "treeTargets": tree_target(&tree).then(|| list(&tree)),
        "started": started,
        "file": main.file,
        "cpu": cpu,
        "cpuText": percent(cpu),
        "memory": row.memory,
        "memoryText": size(row.memory),
        "user": main.user,
        "state": main.state,
        "command": if main.command.is_empty() { main.file.to_string_lossy().into_owned() } else { main.command.clone() },
        "priority": priority(main.id),
        "time": time(now.saturating_sub(started)),
        "read": speed(read),
        "written": speed(written),
        "network": row.network.map(|(down, up)| [speed(down), speed(up)]),
        // To end an app it is enough to ask the first ones. By force that has to be all of them.
        "first": list(&first),
        "all": list(&row.programs),
    })
}

fn card(card: &Card) -> Value {
    json!({
        "name": card.name,
        "asleep": card.asleep,
        "partly": card.is_partly,
        "used": card.used,
        "text": card.used.map(percent),
        "memory": card.memory.map(|(used, all)| if all > 0 { tr!("%1 of %2", size(used), size(all)) } else { size(used) }),
        "heat": card.celsius.map(|heat| format!("{heat:.0} °C")),
        "watts": card.watts.map(|watts| format!("{watts:.1} W")),
        "speed": card.megahertz.map(|speed| format!("{speed} MHz")),
    })
}

/// Everything for the interface. `now` is in seconds since 1970.
pub fn show(reading: &Reading, view: &View, network: Option<&Network>, now: u64) -> Value {
    let words = view.search.trim().to_lowercase();
    let none = Network::new();
    let known = network.unwrap_or(&none);
    let usage = |program: &Program| view.matches.as_ref()?.programs.get(&(program.id, program.started));
    let programs: Vec<&Program> = reading
        .programs
        .iter()
        .filter(
            |program| {
                if view.matches.is_some() { usage(program).is_some() } else { matches(program, &words) }
            },
        )
        .collect();
    let mode = if view.matches.is_some() { Mode::Programs } else { view.mode };
    let mut rows = match mode {
        Mode::Apps => apps(&programs, known),
        Mode::Programs => programs.iter().map(|program| row(program)).collect(),
        Mode::Tree => tree(&reading.programs, view, &words),
    };
    if mode != Mode::Tree {
        order(&mut rows, view);
    }
    let cores = reading.processor.cores.len().max(1);
    let ports = |row: &Row<'_>| {
        let known = view.matches.as_ref().map_or(&reading.ports, |found| &found.ports);
        row.programs
            .iter()
            .filter_map(|program| known.get(&(program.id, program.started)))
            .flatten()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|port| port.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let share = |used: f32| f64::from(used) / if view.per_core { 1.0 } else { cores as f64 };
    // It may be hidden by the search, or in a closed part of the tree. Then its details stay.
    let chosen = view.chosen.as_ref().and_then(|key| {
        let describe = |row: &Row| details(row, reading, now, share(row.processor));
        let found = rows.iter().find(|row| row.key == *key).map(describe);
        if view.matches.is_some() {
            return found;
        }
        found.or_else(|| {
            let all: Vec<&Program> = reading.programs.iter().collect();
            let mut others = if key.starts_with("app:") {
                apps(&all, known)
            } else {
                all.iter().map(|one| row(one)).collect()
            };
            others.retain(|row| row.key == *key);
            others.first().map(describe)
        })
    });
    let shown = rows.iter().map(|row| {
        json!({
            "key": row.key,
            "usage": usage(row.programs[0]),
            "ports": ports(row),
            "name": row.name,
            "icon": row.icon,
            "count": row.programs.len(),
            "processor": percent(share(row.processor)),
            "memory": size(row.memory),
            "disk": if row.disk > 0.0 { speed(row.disk) } else { String::new() },
            "network": (row.traffic() > 0.0).then(|| speed(row.traffic())),
            "depth": row.depth,
            "more": row.has_more,
            "closed": row.is_closed,
        })
    });
    let (processor, memory) = (&reading.processor, &reading.memory);
    let part = |used: u64, all: u64| if all == 0 { 0.0 } else { used as f64 / all as f64 };
    json!({
        "rows": shown.collect::<Vec<_>>(),
        "lookup": view.lookup.as_ref().zip(view.matches.as_ref()).map(|(lookup, found)| json!({
            "number": lookup.number,
            "error": found.error,
            "partial": found.partial,
        })),
        "count": reading.programs.len(),
        "chosen": chosen,
        "hasNetwork": network.is_some(),
        "processor": {
            "name": processor.name,
            "used": processor.used / 100.0,
            "text": percent(processor.used.into()),
            "cores": processor.cores.iter().map(|(used, _)| used / 100.0).collect::<Vec<_>>(),
            "speeds": processor.cores.iter().map(|(_, speed)| speed).collect::<Vec<_>>(),
            "speed": processor.cores.iter().map(|(_, speed)| *speed).max().filter(|speed| *speed > 0)
                .map(|speed| format!("{:.2} GHz", speed as f64 / 1e3)),
            "physical": processor.physical,
            "heat": processor.celsius.map(|heat| format!("{heat:.0} °C")),
            "load": processor.load.map(|load| load.map(|load| format!("{load:.2}")).join("  ")),
            "watts": processor.watts.map(|watts| format!("{watts:.1} W")),
            "uptime": time(reading.uptime),
        },
        "memory": {
            "used": part(memory.used, memory.total),
            "text": percent(part(memory.used, memory.total) * 100.0),
            "all": size(memory.total),
            "parts": [
                [tr!("Used"), size(memory.used), part(memory.used, memory.total)],
                [tr!("Available"), size(memory.available), part(memory.available, memory.total)],
                [tr!("Cached"), memory.cached.map(size), part(memory.cached.unwrap_or_default(), memory.total)],
                [tr!("Free"), size(memory.free), part(memory.free, memory.total)],
            ],
            "swap": (memory.swap_total > 0).then(|| json!([
                tr!("Swap"), tr!("%1 of %2", size(memory.swap_used), size(memory.swap_total)),
                part(memory.swap_used, memory.swap_total),
            ])),
        },
        "disks": reading.disks.iter().map(|disk| json!({
            "name": disk.name,
            "place": disk.place,
            "kind": disk.kind,
            "used": part(disk.total.saturating_sub(disk.free), disk.total),
            "text": tr!("%1 free of %2", size(disk.free), size(disk.total)),
            "read": speed(disk.read),
            "written": speed(disk.written),
            "bytes": [disk.read, disk.written],
        })).collect::<Vec<_>>(),
        "battery": reading.battery.as_ref().map(|battery| json!({
            "used": battery.percent / 100.0,
            "text": format!("{:.0}%", battery.percent),
            "state": battery.state,
            "watts": battery.watts.map(|watts| format!("{watts:.1} W")),
            "time": battery.seconds.map(time),
            "health": battery.health.map(|health| format!("{health:.0}%")),
        })),
        "cards": reading.cards.iter().map(card).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{App, Processor};

    fn program(id: u32, parent: u32, name: &str, app: &str, processor: f32, memory: u64) -> Program {
        Program {
            id,
            parent: (parent > 0).then_some(parent),
            name: name.into(),
            processor,
            memory,
            started: 100,
            app: App { id: app.to_lowercase(), name: app.into(), ..App::default() },
            ..Program::default()
        }
    }

    fn reading() -> Reading {
        Reading {
            processor: Processor { cores: vec![(50.0, 2000), (10.0, 1000)], ..Processor::default() },
            programs: vec![
                program(1, 0, "systemd", "System", 0.0, 5),
                program(20, 1, "chrome", "Chrome", 10.0, 1000),
                program(21, 20, "renderer", "Chrome", 40.0, 3000),
                program(30, 1, "bash", "Terminal", 20.0, 100),
                program(31, 30, "cargo", "Terminal", 0.0, 9000),
            ],
            ..Reading::default()
        }
    }

    #[test]
    fn apps_combine_the_local_ports_of_their_current_programs() {
        let reading = Reading {
            ports: HashMap::from([
                ((20, 100), BTreeSet::from([80, 443])),
                ((21, 100), BTreeSet::from([80, 8080])),
                ((20, 99), BTreeSet::from([9999])),
            ]),
            ..reading()
        };
        let apps = show(&reading, &View::default(), None, 0);
        assert_eq!(apps["rows"][0]["ports"], "80, 443, 8080");
        let programs = show(&reading, &View { mode: Mode::Programs, ..View::default() }, None, 0);
        let chrome = programs["rows"].as_array().unwrap().iter().find(|row| row["key"] == "20").unwrap();
        assert_eq!(chrome["ports"], "80, 443");
    }

    fn names(shown: &Value) -> Vec<String> {
        let rows = shown["rows"].as_array().unwrap().iter();
        rows.map(|row| {
            format!(
                "{}{}",
                " ".repeat(row["depth"].as_u64().unwrap() as usize),
                row["name"].as_str().unwrap()
            )
        })
        .collect()
    }

    #[test]
    fn inspector_targets_only_the_reviewed_process_tree() {
        let mut reading = reading();
        reading.programs.push(program(32, 31, "worker", "Terminal", 1.0, 50));
        reading.programs.push(program(33, 30, "other-job", "Terminal", 1.0, 50));
        let view = View {
            mode: Mode::Programs,
            chosen: Some("31".into()),
            search: "pid:31".into(),
            ..View::default()
        };
        let shown = show(&reading, &view, None, 150);
        assert_eq!(names(&shown), ["cargo"]);
        assert_eq!(shown["chosen"]["ancestry"][0]["id"], 30);
        assert_eq!(shown["chosen"]["tree"][0]["id"], 32);
        assert_eq!(shown["chosen"]["treeTargets"], json!([[31, 100], [32, 100]]));
        let reviewed = [(31, 100), (32, 100)];
        assert!(same_tree(&process_tree(&reading.programs, 31), &reviewed));
        assert!(!same_tree(&process_tree(&reading.programs, 30), &reviewed));
        assert!(!tree_target(&process_tree(&reading.programs, 1)));
        reading.programs[5].started += 1;
        assert!(!same_tree(&process_tree(&reading.programs, 31), &reviewed));
        reading.programs[3].started += 1;
        assert!(show(&reading, &view, None, 150)["chosen"]["ancestry"].as_array().unwrap().is_empty());
    }

    #[test]
    fn programs_are_grouped_by_app() {
        let network = Network::from([("chrome".to_string(), (2000.0, 1000.0))]);
        let view = View { chosen: Some("app:chrome".into()), ..View::default() };
        let shown = show(&reading(), &view, Some(&network), 3700);
        assert_eq!(names(&shown), ["Chrome", "Terminal", "System"]);
        let first = &shown["rows"][0];
        assert_eq!((&first["processor"], &first["count"]), (&json!("25%"), &json!(2)), "50 of two cores");
        assert_eq!(first["network"], "3 KB/s");
        assert_eq!(shown["chosen"]["network"], json!(["2 KB/s", "1 KB/s"]));
        assert_eq!(shown["chosen"]["first"], json!([[20, 100]]), "the other one is its child");
        assert_eq!(shown["chosen"]["all"].as_array().unwrap().len(), 2);
        assert_eq!(shown["chosen"]["time"], "1 h 0 min");
        let view = View { sort: Sort::Memory, reversed: true, per_core: true, ..View::default() };
        let shown = show(&reading(), &view, None, 0);
        assert_eq!(names(&shown), ["System", "Chrome", "Terminal"]);
        assert_eq!(shown["rows"][1]["processor"], "50%");
    }

    #[test]
    fn apps_with_the_same_name_keep_their_own_traffic() {
        let mut reading = reading();
        reading.programs[3].app.name = "Chrome".into();
        let network = Network::from([("chrome".into(), (100.0, 0.0)), ("terminal".into(), (0.0, 250.0))]);
        let view = View { sort: Sort::Network, chosen: Some("app:terminal".into()), ..View::default() };
        let shown = show(&reading, &view, Some(&network), 0);
        assert_eq!(shown["rows"][0]["key"], "app:terminal");
        assert_eq!(shown["rows"][0]["network"], "250 B/s");
        assert_eq!(shown["rows"][1]["network"], "100 B/s");
        assert_eq!(shown["chosen"]["network"], json!(["0 B/s", "250 B/s"]));
        let view = View { mode: Mode::Programs, chosen: Some("20".into()), ..view };
        assert_eq!(show(&reading, &view, Some(&network), 0)["chosen"]["network"], Value::Null);
    }

    #[test]
    fn a_tree_shows_what_was_found_with_its_parents() {
        let mut view = View { mode: Mode::Tree, ..View::default() };
        let shown = show(&reading(), &view, None, 0);
        assert_eq!(names(&shown), ["systemd", " bash", "  cargo", " chrome", "  renderer"]);
        view.closed.insert(20);
        let shown = show(&reading(), &view, None, 0);
        assert_eq!(names(&shown), ["systemd", " bash", "  cargo", " chrome"]);
        assert_eq!((&shown["rows"][3]["closed"], &shown["rows"][3]["more"]), (&json!(true), &json!(true)));
        view.search = "RENDER".into();
        assert_eq!(names(&show(&reading(), &view, None, 0)), ["systemd", " chrome", "  renderer"]);
        // One that is its own parent, or whose parent is gone, isn't lost.
        let strange = Reading {
            programs: vec![program(5, 5, "a", "A", 0.0, 0), program(6, 99, "b", "B", 0.0, 0)],
            ..Reading::default()
        };
        assert_eq!(
            names(&show(&strange, &View { mode: Mode::Tree, sort: Sort::Name, ..View::default() }, None, 0)),
            ["a", "b"]
        );
    }

    #[test]
    fn details_stay_while_something_else_is_searched() {
        let view = View {
            mode: Mode::Programs,
            search: "cargo".into(),
            chosen: Some("20".into()),
            ..View::default()
        };
        let shown = show(&reading(), &view, None, 0);
        assert_eq!((names(&shown), &shown["chosen"]["name"]), (vec!["cargo".to_string()], &json!("chrome")));
        assert_eq!(
            show(&reading(), &View { chosen: Some("77".into()), ..view }, None, 0)["chosen"],
            Value::Null
        );
        assert_eq!([time(59), time(90_000), time(200_000)], ["0 min", "1 day 1 h", "2 days 7 h"]);
    }
}
