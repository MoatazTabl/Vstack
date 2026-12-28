//! What the system page shows: the processor, memory, disks, battery, graphics cards and all programs, on every
//! system. Nothing here has a thread or a timer: whoever wants numbers asks for them.

mod act;
mod autostart;
mod battery;
mod devices;
#[cfg(target_os = "linux")]
mod devices_linux;
#[cfg(target_os = "linux")]
mod diagnose;
mod eject;
mod graphics;
mod lookup;
mod speed;
mod view;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use sysinfo::{
    Components, CpuRefreshKind, DiskRefreshKind, Disks, MemoryRefreshKind, Process, ProcessRefreshKind,
    ProcessesToUpdate, RefreshKind, System, UpdateKind, Users,
};

pub use act::{Act, act};
pub use autostart::{Task, autostart};
pub use battery::Battery;
pub use devices::{devices, devices_stamp};
pub use eject::eject;
pub use graphics::Card;
pub use lookup::{Lookup, Matches, Ports, local_ports};
pub use speed::{Test, speed_test};
pub use view::{Mode, Sort, View, process_tree, same_tree, show};

/// How often to look for new disks, sensors and users, which takes longer than reading those that are known.
const SELDOM: Duration = Duration::from_secs(10);

/// Everything at one moment.
#[derive(Clone, Debug, Default)]
pub struct Reading {
    pub processor: Processor,
    pub memory: Memory,
    pub disks: Vec<Disk>,
    pub battery: Option<Battery>,
    pub cards: Vec<Card>,
    pub programs: Vec<Program>,
    pub ports: Ports,
    /// How long the computer is on, in seconds.
    pub uptime: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Processor {
    pub name: String,
    /// All of it, in percent.
    pub used: f32,
    /// Each thread that the system sees, in percent and megahertz.
    pub cores: Vec<(f32, u64)>,
    pub physical: Option<usize>,
    pub celsius: Option<f32>,
    /// How many programs wanted to run in the last 1, 5 and 15 minutes. Windows doesn't count that.
    pub load: Option<[f64; 3]>,
    /// Only where the system tells that to everybody.
    pub watts: Option<f64>,
}

/// In bytes.
#[derive(Clone, Debug, Default)]
pub struct Memory {
    pub total: u64,
    pub used: u64,
    pub available: u64,
    pub cached: Option<u64>,
    pub free: u64,
    pub swap_total: u64,
    pub swap_used: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Disk {
    pub name: String,
    pub place: String,
    pub kind: String,
    pub total: u64,
    pub free: u64,
    /// In bytes per second.
    pub read: f64,
    pub written: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Program {
    pub id: u32,
    pub parent: Option<u32>,
    pub name: String,
    pub command: String,
    pub file: PathBuf,
    pub user: String,
    /// In percent of one core.
    pub processor: f32,
    /// In bytes.
    pub memory: u64,
    /// In bytes per second.
    pub read: f64,
    pub written: f64,
    /// In seconds since 1970. Together with the number this never means another program.
    pub started: u64,
    pub state: &'static str,
    /// The app that it belongs to.
    pub app: App,
}

/// What a program belongs to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct App {
    pub id: String,
    pub name: String,
    /// As a name or a path.
    pub icon: String,
    /// The individual program may have an icon different from its app group.
    pub program_icon: Option<String>,
}

/// Tells which app a program belongs to, by its number, its file and its name.
pub type Identify = Box<dyn Fn(u32, &Path, &str) -> App + Send>;

pub struct Monitor {
    system: System,
    physical: Option<usize>,
    disks: Disks,
    sensors: Components,
    users: Users,
    looked: Instant,
    last: Option<Instant>,
    cards: graphics::Cards,
    energy: Energy,
    identify: Identify,
    /// By number and start.
    apps: HashMap<(u32, u64), App>,
}

impl Monitor {
    pub fn new(identify: Identify) -> Self {
        let begin = RefreshKind::nothing().with_cpu(CpuRefreshKind::everything());
        Self {
            system: System::new_with_specifics(begin),
            physical: System::physical_core_count(),
            disks: Disks::new_with_refreshed_list(),
            sensors: Components::new_with_refreshed_list(),
            users: Users::new_with_refreshed_list(),
            looked: Instant::now(),
            last: None,
            cards: graphics::Cards::default(),
            energy: Energy::default(),
            identify,
            apps: HashMap::new(),
        }
    }

    /// Speeds are since the last time, and nothing the first time.
    pub fn read(&mut self) -> Reading {
        let looks = self.looked.elapsed() >= SELDOM;
        if looks {
            self.looked = Instant::now();
            self.users.refresh();
        }
        let system = &mut self.system;
        system.refresh_cpu_specifics(CpuRefreshKind::everything());
        system.refresh_memory_specifics(MemoryRefreshKind::everything());
        let wanted = ProcessRefreshKind::nothing()
            .with_cpu()
            .with_memory()
            .with_disk_usage()
            .with_exe(UpdateKind::OnlyIfNotSet)
            .with_cmd(UpdateKind::OnlyIfNotSet)
            .with_user(UpdateKind::OnlyIfNotSet);
        system.refresh_processes_specifics(ProcessesToUpdate::All, true, wanted.without_tasks());
        self.disks.refresh_specifics(looks, DiskRefreshKind::everything());
        self.sensors.refresh(looks);
        let seconds = self.last.replace(Instant::now()).map(|last| last.elapsed().as_secs_f64());

        let programs = self.programs(seconds);
        let system = &self.system;
        let load = System::load_average();
        let processor = Processor {
            name: system.cpus().first().map(|core| core.brand().trim().to_string()).unwrap_or_default(),
            used: system.global_cpu_usage(),
            cores: system.cpus().iter().map(|core| (core.cpu_usage(), core.frequency())).collect(),
            physical: self.physical,
            celsius: heat(self.sensors.iter().filter_map(|part| Some((part.label(), part.temperature()?)))),
            load: (!cfg!(windows)).then_some([load.one, load.five, load.fifteen]),
            watts: self.energy.watts(),
        };
        let memory = Memory {
            total: system.total_memory(),
            used: system.used_memory(),
            available: system.available_memory(),
            cached: cached(),
            free: system.free_memory(),
            swap_total: system.total_swap(),
            swap_used: system.used_swap(),
        };
        Reading {
            processor,
            memory,
            disks: self.disks(seconds),
            battery: battery::read(),
            cards: self.cards.read(),
            programs,
            ports: Ports::new(),
            uptime: System::uptime(),
        }
    }

    fn programs(&mut self, seconds: Option<f64>) -> Vec<Program> {
        let speed = |bytes: u64| seconds.map_or(0.0, |seconds| bytes as f64 / seconds.max(0.001));
        let mut apps = HashMap::with_capacity(self.apps.len());
        let mut programs = Vec::with_capacity(self.system.processes().len());
        for (id, process) in self.system.processes() {
            let (id, started) = (id.as_u32(), process.start_time());
            if process.thread_kind().is_some_and(|kind| kind == sysinfo::ThreadKind::Userland) {
                continue; // a thread is no program
            }
            let name = process.name().to_string_lossy().into_owned();
            let file = process.exe().map(Path::to_path_buf).unwrap_or_default();
            let parent = process.parent().map(sysinfo::Pid::as_u32);
            let app = self.apps.remove(&(id, started)).unwrap_or_else(|| {
                // On Linux those of the kernel are the children of number 2.
                if cfg!(target_os = "linux") && (id == 2 || parent == Some(2)) {
                    return App { id: "kernel".into(), name: "Kernel".into(), ..App::default() };
                }
                (self.identify)(id, &file, &name)
            });
            apps.insert((id, started), app.clone());
            let disk = process.disk_usage();
            programs.push(Program {
                id,
                parent,
                command: command(process),
                user: process
                    .user_id()
                    .map(|user| {
                        let known = self.users.get_user_by_id(user).map(|user| user.name().to_string());
                        known.unwrap_or_else(|| user.to_string())
                    })
                    .unwrap_or_default(),
                processor: process.cpu_usage(),
                memory: process.memory(),
                read: speed(disk.read_bytes),
                written: speed(disk.written_bytes),
                state: state(process),
                started,
                name,
                file,
                app,
            });
        }
        self.apps = apps;
        programs
    }

    fn disks(&self, seconds: Option<f64>) -> Vec<Disk> {
        let speed = |bytes: u64| seconds.map_or(0.0, |seconds| bytes as f64 / seconds.max(0.001));
        let disks = self.disks.list().iter().map(|disk| Disk {
            name: disk.name().to_string_lossy().into_owned(),
            place: disk.mount_point().to_string_lossy().into_owned(),
            kind: disk.file_system().to_string_lossy().into_owned(),
            total: disk.total_space(),
            free: disk.available_space(),
            read: speed(disk.usage().read_bytes),
            written: speed(disk.usage().written_bytes),
        });
        once(disks.collect())
    }
}

/// The same disk may be at several places, such as the parts of one with btrfs. The shortest place is the main one.
fn once(mut disks: Vec<Disk>) -> Vec<Disk> {
    disks.retain(|disk| disk.total > 0);
    disks.sort_by_key(|disk| (disk.place.len(), disk.place.clone()));
    let mut seen: Vec<String> = Vec::new();
    disks.retain(|disk| {
        let is_new = !seen.contains(&disk.name);
        if is_new && !disk.name.is_empty() {
            seen.push(disk.name.clone());
        }
        is_new
    });
    disks
}

fn command(process: &Process) -> String {
    let parts: Vec<_> = process.cmd().iter().map(|part| part.to_string_lossy()).collect();
    // One may be as long as a book.
    parts.join(" ").chars().take(1000).collect()
}

fn state(process: &Process) -> &'static str {
    use sysinfo::ProcessStatus as Status;
    match process.status() {
        Status::Run => "Running",
        Status::Sleep | Status::Idle | Status::Parked => "Waiting",
        Status::Stop | Status::Tracing => "Paused",
        Status::Zombie | Status::Dead => "Ended",
        Status::UninterruptibleDiskSleep => "Waiting for a disk",
        _ => "",
    }
}

/// The hottest sensor that belongs to the processor.
fn heat<'a>(sensors: impl Iterator<Item = (&'a str, f32)>) -> Option<f32> {
    const NAMES: [&str; 10] =
        ["coretemp", "k10temp", "zenpower", "tctl", "package id", "cpu", "soc", "pacc", "eacc", "tdie"];
    let of_processor = |label: &str| {
        let label = label.to_lowercase();
        NAMES.iter().any(|name| label.contains(name))
    };
    let known = sensors.filter(|(label, heat)| of_processor(label) && (1.0..150.0).contains(heat));
    known.map(|(_, heat)| heat).max_by(f32::total_cmp)
}

/// Files that are kept in memory, and given back when it is needed.
#[cfg(target_os = "linux")]
fn cached() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    let value = |key: &str| {
        let line = text.lines().find_map(|line| line.strip_prefix(key))?;
        line.split_whitespace().next()?.parse::<u64>().ok()
    };
    Some((value("Cached:")? + value("SReclaimable:").unwrap_or_default()) * 1024)
}

#[cfg(not(target_os = "linux"))]
fn cached() -> Option<u64> {
    None
}

/// What the processor needs. Linux counts it, and mostly only tells it to root.
#[derive(Default)]
struct Energy {
    #[cfg(target_os = "linux")]
    last: Option<(Instant, u64)>,
}

impl Energy {
    #[cfg(target_os = "linux")]
    fn watts(&mut self) -> Option<f64> {
        let text = std::fs::read_to_string("/sys/class/powercap/intel-rapl:0/energy_uj").ok()?;
        let (now, energy) = (Instant::now(), text.trim().parse::<u64>().ok()?);
        let (before, last) = self.last.replace((now, energy))?;
        // It starts again after a while.
        Some(energy.checked_sub(last)? as f64 / 1e6 / (now - before).as_secs_f64().max(0.001))
    }

    #[cfg(not(target_os = "linux"))]
    #[allow(clippy::unused_self, clippy::needless_pass_by_ref_mut)]
    fn watts(&mut self) -> Option<f64> {
        None
    }
}

/// By its file: on macOS the bundle that it is in, elsewhere the program itself. Linux knows more, see `vstack-linux`.
pub fn app_of(id: u32, file: &Path, name: &str) -> App {
    let path = file.to_string_lossy();
    if path.is_empty() {
        let name = if name.is_empty() { format!("Process {id}") } else { name.to_string() };
        return App { id: name.clone(), name, ..App::default() };
    }
    let path = path.find(".app/").map_or(&*path, |end| &path[..end + 4]);
    let last = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let short = last.strip_suffix(".app").or_else(|| last.strip_suffix(".exe")).unwrap_or(last);
    // macOS reports the bundle path with its original case, also in the saved network history.
    let id = if cfg!(target_os = "macos") { path.to_string() } else { path.to_lowercase() };
    App { id, name: short.to_string(), icon: path.to_string(), ..App::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_computer_can_be_read() {
        let mut monitor = Monitor::new(Box::new(app_of));
        monitor.read();
        std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
        let reading = monitor.read();
        assert!(!reading.processor.cores.is_empty());
        assert!(reading.memory.total > reading.memory.available && reading.memory.used > 0);
        let own = reading.programs.iter().find(|program| program.id == std::process::id()).unwrap();
        assert!(own.memory > 0 && own.started > 0 && !own.command.is_empty(), "{own:?}");
        assert!(reading.uptime > 0);
    }

    #[test]
    fn a_disk_is_shown_once() {
        let disk = |name: &str, place: &str, total| Disk {
            name: name.into(),
            place: place.into(),
            total,
            ..Disk::default()
        };
        let all = vec![
            disk("/dev/sda2", "/home", 9),
            disk("/dev/sda2", "/", 9),
            disk("/dev/sda1", "/boot", 1),
            disk("x", "/empty", 0),
        ];
        let places: Vec<String> = once(all).into_iter().map(|disk| disk.place).collect();
        assert_eq!(places, ["/", "/boot"]);
    }

    #[test]
    fn heat_is_that_of_the_processor() {
        let all = [
            ("acpitz temp1", 90.0),
            ("coretemp Core 0", 51.0),
            ("coretemp Package id 0", 53.0),
            ("k10temp", 0.0),
        ];
        assert_eq!(heat(all.into_iter()), Some(53.0));
        assert_eq!(heat([("nvme", 40.0)].into_iter()), None);
    }

    #[test]
    fn an_app_is_known_by_its_file() {
        let name = |file: &str| app_of(5, Path::new(file), "x").name;
        assert_eq!(name("/Applications/Safari.app/Contents/Helpers/Web"), "Safari");
        assert_eq!(name(r"C:\Program Files\Chrome\chrome.exe"), "chrome");
        assert_eq!((name(""), app_of(5, Path::new(""), "").name), ("x".into(), "Process 5".into()));
    }
}
