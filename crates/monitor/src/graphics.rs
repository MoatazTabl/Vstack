//! The graphics cards. Each maker and each system tells about them in its own way, and none needs special rights.

#[cfg(target_os = "linux")]
pub use linux::Cards;
#[cfg(target_os = "macos")]
pub use mac::Cards;
#[cfg(windows)]
pub use windows::Cards;

/// Whatever is known about one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub name: String,
    /// In percent.
    pub used: Option<f64>,
    /// In bytes, used and all.
    pub memory: Option<(u64, u64)>,
    pub celsius: Option<f64>,
    pub watts: Option<f64>,
    pub megahertz: Option<u64>,
    /// It is turned off to save power, and asking it would turn it on.
    pub asleep: bool,
    /// The use is only that of the programs of this user.
    pub is_partly: bool,
}

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::HashMap;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    use super::Card;
    use super::nvidia::Nvidia;

    /// How long a card that can sleep is left alone once it does nothing.
    const REST: Duration = Duration::from_secs(30);
    /// After so many looks without work.
    const IDLE: u32 = 3;
    /// Finding the programs that draw takes the most time.
    const SELDOM: Duration = Duration::from_secs(10);

    #[derive(Default)]
    pub struct Cards {
        nvidia: Option<Nvidia>,
        /// How often it did nothing, and until when it isn't asked.
        idle: u32,
        rests: Option<Instant>,
        users: Users,
    }

    impl Cards {
        pub fn read(&mut self) -> Vec<Card> {
            let mut cards = Vec::new();
            let mut has_nvidia = false;
            for folder in folders() {
                let device = folder.join("device");
                match text(&device.join("vendor")).as_deref() {
                    // Its library tells about all of them at once.
                    Some("0x10de") if !has_nvidia => {
                        has_nvidia = true;
                        cards.extend(self.nvidia(&device));
                    }
                    Some("0x1002") => cards.push(amd(&device)),
                    Some("0x8086") => cards.push(self.intel(&folder, &device)),
                    _ => {}
                }
            }
            cards
        }

        fn nvidia(&mut self, device: &Path) -> Vec<Card> {
            let asleep = || vec![Card { name: "NVIDIA".into(), asleep: true, ..Card::default() }];
            let may_sleep = text(&device.join("power/control")).as_deref() == Some("auto");
            let rests = self.rests.is_some_and(|end| Instant::now() < end);
            if is_asleep(device) || rests {
                self.nvidia = None;
                return asleep();
            }
            self.rests = None;
            if self.nvidia.is_none() {
                self.nvidia = Nvidia::load();
            }
            let Some(nvidia) = &self.nvidia else { return Vec::new() };
            let cards = nvidia.read();
            let is_idle = cards.iter().all(|card| card.used == Some(0.0));
            self.idle = if is_idle && may_sleep { self.idle + 1 } else { 0 };
            if self.idle >= IDLE {
                // Asking it again and again would keep it awake.
                (self.idle, self.nvidia, self.rests) = (0, None, Some(Instant::now() + REST));
            }
            cards
        }

        fn intel(&mut self, folder: &Path, device: &Path) -> Card {
            let megahertz = ["gt_cur_freq_mhz", "device/tile0/gt0/freq0/cur_freq"]
                .iter()
                .find_map(|file| number(&folder.join(file)));
            let place = fs::canonicalize(device).ok();
            let place = place.as_deref().and_then(Path::file_name).and_then(|name| name.to_str());
            let used = place.and_then(|place| self.users.used(place));
            Card { name: "Intel".into(), used, megahertz, is_partly: true, ..Card::default() }
        }
    }

    /// `card0` and so on, without their screens.
    fn folders() -> Vec<PathBuf> {
        let all = fs::read_dir("/sys/class/drm").into_iter().flatten().flatten();
        let is_card = |name: &str| {
            name.strip_prefix("card").is_some_and(|number| number.bytes().all(|byte| byte.is_ascii_digit()))
        };
        let mut cards: Vec<PathBuf> = all
            .filter(|entry| entry.file_name().to_str().is_some_and(is_card))
            .map(|entry| entry.path())
            .collect();
        cards.sort();
        cards
    }

    fn text(file: &Path) -> Option<String> {
        fs::read_to_string(file).ok().map(|text| text.trim().to_string())
    }

    fn number(file: &Path) -> Option<u64> {
        text(file)?.parse().ok()
    }

    fn is_asleep(device: &Path) -> bool {
        text(&device.join("power/runtime_status")).as_deref() == Some("suspended")
    }

    fn amd(device: &Path) -> Card {
        let name = "AMD".to_string();
        if is_asleep(device) {
            return Card { name, asleep: true, ..Card::default() };
        }
        let file = |name: &str| number(&device.join(name));
        let sensors =
            fs::read_dir(device.join("hwmon")).ok().and_then(|mut all| Some(all.next()?.ok()?.path()));
        let sensor = |name: &str| number(&sensors.as_ref()?.join(name));
        Card {
            name,
            used: file("gpu_busy_percent").map(|used| used as f64),
            memory: file("mem_info_vram_used").zip(file("mem_info_vram_total")),
            celsius: sensor("temp1_input").map(|heat| heat as f64 / 1e3),
            watts: sensor("power1_average")
                .or_else(|| sensor("power1_input"))
                .map(|power| power as f64 / 1e6),
            megahertz: sensor("freq1_input").map(|speed| speed / 1_000_000),
            ..Card::default()
        }
    }

    /// Intel only tells administrators how busy a card is, but everybody how long their own programs used it.
    #[derive(Default)]
    pub struct Users {
        looked: Option<Instant>,
        /// The files of programs that have a card open.
        files: Vec<PathBuf>,
        /// When it was read, and the nanoseconds of each client on each engine.
        last: Option<(Instant, Clients)>,
    }

    /// By the number of the client and the name of the engine.
    type Clients = HashMap<(String, String), u64>;

    impl Users {
        fn used(&mut self, place: &str) -> Option<f64> {
            if self.looked.is_none_or(|looked| looked.elapsed() >= SELDOM) {
                (self.looked, self.files) = (Some(Instant::now()), find());
            }
            let (now, mut clients) = (Instant::now(), Clients::new());
            for file in &self.files {
                clients.extend(
                    fs::read_to_string(file)
                        .ok()
                        .and_then(|text| engines(&text, place))
                        .into_iter()
                        .flatten(),
                );
            }
            let (before, last) = self.last.replace((now, clients.clone()))?;
            Some(busiest(&last, &clients, (now - before).as_nanos() as f64))
        }
    }

    fn find() -> Vec<PathBuf> {
        let mut found = Vec::new();
        for process in fs::read_dir("/proc").into_iter().flatten().flatten() {
            if !process
                .file_name()
                .to_str()
                .is_some_and(|name| name.bytes().all(|byte| byte.is_ascii_digit()))
            {
                continue;
            }
            // Not allowed for those of other users.
            for file in fs::read_dir(process.path().join("fd")).into_iter().flatten().flatten() {
                if fs::read_link(file.path()).is_ok_and(|target| target.starts_with("/dev/dri")) {
                    found.push(process.path().join("fdinfo").join(file.file_name()));
                }
            }
        }
        found
    }

    /// See "DRM client usage stats" in the documentation of the kernel.
    pub fn engines(text: &str, place: &str) -> Option<Vec<((String, String), u64)>> {
        let value = |key: &str| text.lines().find_map(|line| line.strip_prefix(key)).map(str::trim);
        if value("drm-pdev:")? != place {
            return None;
        }
        let client = value("drm-client-id:")?;
        let engines = text.lines().filter_map(|line| {
            let (name, time) = line.strip_prefix("drm-engine-")?.split_once(':')?;
            let time = time.trim().strip_suffix(" ns")?.parse().ok()?;
            Some(((client.to_string(), name.to_string()), time))
        });
        Some(engines.collect())
    }

    /// The use of the engine that works the most, in percent.
    pub fn busiest(last: &Clients, now: &Clients, nanoseconds: f64) -> f64 {
        let mut engines: HashMap<&str, u64> = HashMap::new();
        for (key, time) in now {
            // What a new client did before isn't known to be of now.
            let more = last.get(key).map_or(0, |last| time.saturating_sub(*last));
            *engines.entry(&key.1).or_default() += more;
        }
        let most = engines.into_values().max().unwrap_or_default();
        (most as f64 / nanoseconds.max(1.0) * 100.0).min(100.0)
    }
}

/// NVIDIA's own library, which comes with its driver. It is loaded when it is needed, because most computers have none.
#[cfg(target_os = "linux")]
mod nvidia {
    use std::ffi::{CStr, c_char, c_int, c_uint, c_void};
    use std::mem::transmute;

    use super::Card;

    type Device = *mut c_void;
    type Number = unsafe extern "C" fn(Device, *mut c_uint) -> c_int;
    type NumberOf = unsafe extern "C" fn(Device, c_int, *mut c_uint) -> c_int;

    #[repr(C)]
    #[derive(Default)]
    struct Utilization {
        card: c_uint,
        memory: c_uint,
    }

    #[repr(C)]
    #[derive(Default)]
    struct Memory {
        total: u64,
        free: u64,
        used: u64,
    }

    pub struct Nvidia {
        library: *mut c_void,
        shutdown: unsafe extern "C" fn() -> c_int,
        count: unsafe extern "C" fn(*mut c_uint) -> c_int,
        device: unsafe extern "C" fn(c_uint, *mut Device) -> c_int,
        name: unsafe extern "C" fn(Device, *mut c_char, c_uint) -> c_int,
        utilization: unsafe extern "C" fn(Device, *mut Utilization) -> c_int,
        memory: unsafe extern "C" fn(Device, *mut Memory) -> c_int,
        temperature: NumberOf,
        clock: NumberOf,
        power: Number,
    }

    // SAFETY: the library may be used from any thread, and only one has this.
    unsafe impl Send for Nvidia {}

    impl Nvidia {
        pub fn load() -> Option<Self> {
            // SAFETY: the types are those of `nvml.h`, whose functions never change under these names. Each is checked.
            unsafe {
                let library = libc::dlopen(c"libnvidia-ml.so.1".as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
                if library.is_null() {
                    return None;
                }
                let loaded = Self::find(library);
                if loaded.is_none() {
                    libc::dlclose(library);
                }
                loaded
            }
        }

        /// # Safety
        /// `library` is NVIDIA's.
        unsafe fn find(library: *mut c_void) -> Option<Self> {
            let find = |name: &CStr| {
                // SAFETY: the caller promises that it is a library.
                let found = unsafe { libc::dlsym(library, name.as_ptr()) };
                (!found.is_null()).then_some(found)
            };
            // SAFETY: see `load`.
            unsafe {
                let init: unsafe extern "C" fn() -> c_int = transmute(find(c"nvmlInit_v2")?);
                let nvidia = Self {
                    library,
                    shutdown: transmute::<*mut c_void, unsafe extern "C" fn() -> c_int>(find(
                        c"nvmlShutdown",
                    )?),
                    count: transmute::<*mut c_void, unsafe extern "C" fn(*mut c_uint) -> c_int>(find(
                        c"nvmlDeviceGetCount_v2",
                    )?),
                    device: transmute::<*mut c_void, unsafe extern "C" fn(c_uint, *mut Device) -> c_int>(
                        find(c"nvmlDeviceGetHandleByIndex_v2")?,
                    ),
                    name: transmute::<*mut c_void, unsafe extern "C" fn(Device, *mut c_char, c_uint) -> c_int>(
                        find(c"nvmlDeviceGetName")?,
                    ),
                    utilization: transmute::<
                        *mut c_void,
                        unsafe extern "C" fn(Device, *mut Utilization) -> c_int,
                    >(find(c"nvmlDeviceGetUtilizationRates")?),
                    memory: transmute::<*mut c_void, unsafe extern "C" fn(Device, *mut Memory) -> c_int>(
                        find(c"nvmlDeviceGetMemoryInfo")?,
                    ),
                    temperature: transmute::<*mut c_void, NumberOf>(find(c"nvmlDeviceGetTemperature")?),
                    clock: transmute::<*mut c_void, NumberOf>(find(c"nvmlDeviceGetClockInfo")?),
                    power: transmute::<*mut c_void, Number>(find(c"nvmlDeviceGetPowerUsage")?),
                };
                if init() == 0 {
                    return Some(nvidia);
                }
                std::mem::forget(nvidia); // it never began, so there is nothing to end
                None
            }
        }

        pub fn read(&self) -> Vec<Card> {
            let mut count = 0;
            // SAFETY: the functions were found, and fill in what they get. 0 means that they did.
            unsafe {
                if (self.count)(&raw mut count) != 0 {
                    return Vec::new();
                }
                (0..count).filter_map(|index| self.card(index)).collect()
            }
        }

        /// # Safety
        /// There is a card with this number.
        unsafe fn card(&self, index: c_uint) -> Option<Card> {
            // SAFETY: as above. Old cards don't tell everything.
            unsafe {
                let mut device: Device = std::ptr::null_mut();
                if (self.device)(index, &raw mut device) != 0 {
                    return None;
                }
                let mut name = [0; 96];
                let is_named = (self.name)(device, name.as_mut_ptr(), name.len() as c_uint) == 0;
                name[95] = 0;
                let name = CStr::from_ptr(name.as_ptr()).to_string_lossy().into_owned();
                let (mut used, mut memory) = (Utilization::default(), Memory::default());
                let number = |ask: &dyn Fn(*mut c_uint) -> c_int| {
                    let mut number = 0;
                    (ask(&raw mut number) == 0).then_some(number)
                };
                Some(Card {
                    name: if is_named { name } else { "NVIDIA".into() },
                    used: ((self.utilization)(device, &raw mut used) == 0).then_some(f64::from(used.card)),
                    memory: ((self.memory)(device, &raw mut memory) == 0)
                        .then_some((memory.used, memory.total)),
                    celsius: number(&|to| (self.temperature)(device, 0, to)).map(f64::from),
                    watts: number(&|to| (self.power)(device, to))
                        .map(|milliwatts| f64::from(milliwatts) / 1e3),
                    megahertz: number(&|to| (self.clock)(device, 0, to)).map(u64::from),
                    ..Card::default()
                })
            }
        }
    }

    impl Drop for Nvidia {
        fn drop(&mut self) {
            // SAFETY: nothing of it is used after this.
            unsafe {
                (self.shutdown)();
                libc::dlclose(self.library);
            }
        }
    }
}

/// Windows counts how long each engine of a card worked for each program, as its Task Manager shows it.
#[cfg(windows)]
mod windows {
    use std::ptr::null_mut;

    use windows_sys::Win32::System::Performance as pdh;
    use windows_sys::core::w;

    use super::Card;

    pub struct Cards {
        query: pdh::PDH_HQUERY,
        used: pdh::PDH_HCOUNTER,
        memory: pdh::PDH_HCOUNTER,
        is_ready: bool,
    }

    // SAFETY: a query may be used from any thread, and only one has this.
    unsafe impl Send for Cards {}

    impl Default for Cards {
        fn default() -> Self {
            let mut cards = Self { query: null_mut(), used: null_mut(), memory: null_mut(), is_ready: false };
            // SAFETY: each fills in its handle, and is only used if all before it worked.
            unsafe {
                cards.is_ready = pdh::PdhOpenQueryW(null_mut(), 0, &raw mut cards.query) == 0
                    && pdh::PdhAddEnglishCounterW(
                        cards.query,
                        w!(r"\GPU Engine(*)\Utilization Percentage"),
                        0,
                        &raw mut cards.used,
                    ) == 0
                    && pdh::PdhAddEnglishCounterW(
                        cards.query,
                        w!(r"\GPU Adapter Memory(*)\Dedicated Usage"),
                        0,
                        &raw mut cards.memory,
                    ) == 0;
            }
            cards
        }
    }

    impl Drop for Cards {
        fn drop(&mut self) {
            if !self.query.is_null() {
                // SAFETY: it was opened, and nothing uses it after this.
                unsafe { pdh::PdhCloseQuery(self.query) };
            }
        }
    }

    impl Cards {
        pub fn read(&mut self) -> Vec<Card> {
            // SAFETY: the query is open.
            if !self.is_ready || unsafe { pdh::PdhCollectQueryData(self.query) } != 0 {
                return Vec::new();
            }
            super::sum(&values(self.used), &values(self.memory))
        }
    }

    /// The name and the value of everything that a counter counts.
    fn values(counter: pdh::PDH_HCOUNTER) -> Vec<(String, f64)> {
        let (mut size, mut count) = (0, 0);
        // SAFETY: the first call only tells the size. The buffer is that large, and aligned for what is in it.
        unsafe {
            let ask = |size: *mut u32, count: *mut u32, items| {
                pdh::PdhGetFormattedCounterArrayW(counter, pdh::PDH_FMT_DOUBLE, size, count, items)
            };
            ask(&raw mut size, &raw mut count, null_mut());
            let mut buffer = vec![0_u64; (size as usize).div_ceil(8)];
            let items = buffer.as_mut_ptr().cast::<pdh::PDH_FMT_COUNTERVALUE_ITEM_W>();
            if size == 0 || ask(&raw mut size, &raw mut count, items) != 0 {
                return Vec::new();
            }
            let items = std::slice::from_raw_parts(items, count as usize);
            let read = |item: &pdh::PDH_FMT_COUNTERVALUE_ITEM_W| {
                let length = (0..).take_while(|at| *item.szName.add(*at) != 0).count();
                let name = String::from_utf16_lossy(std::slice::from_raw_parts(item.szName, length));
                (name, item.FmtValue.Anonymous.doubleValue)
            };
            items.iter().map(read).collect()
        }
    }
}

/// Names are such as `pid_4_luid_0x0_0xE1B2_phys_0_eng_0_engtype_3D` and `luid_0x0_0xE1B2_phys_0`.
#[cfg(any(windows, test))]
fn sum(engines: &[(String, f64)], memory: &[(String, f64)]) -> Vec<Card> {
    use std::collections::BTreeMap;
    let card_of = |name: &str| {
        let start = name.find("luid_")?;
        let end = name[start..].find("_phys_").map(|end| start + end)?;
        Some(name[start..end].to_string())
    };
    let mut cards: BTreeMap<String, (BTreeMap<String, f64>, f64)> = BTreeMap::new();
    for (name, used) in engines {
        if let (Some(card), Some(engine)) = (card_of(name), name.find("_eng_")) {
            *cards.entry(card).or_default().0.entry(name[engine..].to_string()).or_default() += used;
        }
    }
    for (name, bytes) in memory {
        if let Some(card) = card_of(name) {
            cards.entry(card).or_default().1 += bytes;
        }
    }
    // One that never has any engine at work is Windows' own, which draws with the processor.
    let real = cards.into_values().filter(|(engines, _)| !engines.is_empty());
    let cards = real.enumerate().map(|(index, (engines, bytes))| Card {
        name: format!("Graphics card {}", index + 1),
        used: engines.into_values().max_by(f64::total_cmp).map(|used| used.min(100.0)),
        memory: (bytes > 0.0).then_some((bytes as u64, 0)),
        ..Card::default()
    });
    cards.collect()
}

#[cfg(target_os = "macos")]
mod mac {
    use super::Card;

    #[derive(Default)]
    pub struct Cards(());

    impl Cards {
        #[allow(clippy::unused_self, clippy::needless_pass_by_ref_mut)]
        pub fn read(&mut self) -> Vec<Card> {
            let mut command = std::process::Command::new("/usr/sbin/ioreg");
            let output = command.args(["-r", "-d", "1", "-w", "0", "-c", "IOAccelerator"]).output();
            output
                .map(|output| super::from_ioreg(&String::from_utf8_lossy(&output.stdout)))
                .unwrap_or_default()
        }
    }
}

/// Each card begins with `+-o`, and has `"PerformanceStatistics" = {"Device Utilization %"=7,...}`.
#[cfg(any(target_os = "macos", test))]
fn from_ioreg(text: &str) -> Vec<Card> {
    let card = |part: &str| {
        let number = |key: &str| {
            let (_, rest) = part.split_once(&format!("\"{key}\"="))?;
            let end = rest.find(|letter: char| !letter.is_ascii_digit()).unwrap_or(rest.len());
            rest[..end].parse::<u64>().ok()
        };
        let name = part.split_once("\"model\" = ").and_then(|(_, rest)| rest.lines().next());
        let name = name.map(|name| name.trim_matches(|letter| "<>\"".contains(letter)).to_string());
        let used = number("Device Utilization %")?;
        Some(Card {
            name: name.unwrap_or_else(|| "Graphics".into()),
            used: Some(used as f64),
            memory: number("In use system memory").map(|bytes| (bytes, 0)),
            ..Card::default()
        })
    };
    text.split("+-o ").skip(1).filter_map(card).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(target_os = "linux")]
    fn own_programs_tell_how_busy_a_card_is() {
        let text = "pos:\t0\ndrm-driver:\ti915\ndrm-client-id:\t7\ndrm-pdev:\t0000:00:02.0\ndrm-engine-render:\t5000 ns\ndrm-engine-video:\t100 ns\ndrm-engine-capacity-video:\t2\n";
        let found = linux::engines(text, "0000:00:02.0").unwrap();
        assert_eq!(found.len(), 2);
        assert!(linux::engines(text, "0000:01:00.0").is_none());
        let key = |client: &str, engine: &str| (client.to_string(), engine.to_string());
        let last = [(key("7", "render"), 1000), (key("8", "render"), 0)].into();
        let now = [(key("7", "render"), 5000), (key("8", "render"), 1000), (key("9", "video"), 9000)].into();
        assert!((linux::busiest(&last, &now, 10_000.0) - 50.0).abs() < 0.01);
    }

    #[test]
    fn cards_of_windows_add_up() {
        let engine = |program, card, engine, used| {
            (format!("pid_{program}_luid_0x00000000_0x0000{card}_phys_0_eng_{engine}"), used)
        };
        let engines = [
            engine(4, "E1B2", "0_engtype_3D", 20.0),
            engine(9, "E1B2", "0_engtype_3D", 15.0),
            engine(9, "E1B2", "1_engtype_Copy", 3.0),
            engine(9, "F000", "0_engtype_3D", 0.0),
        ];
        let memory =
            [("luid_0x00000000_0x0000E1B2_phys_0".to_string(), 5e8), ("luid_0x0_0x1_phys_0".into(), 0.0)];
        let cards = sum(&engines, &memory);
        assert_eq!(cards.len(), 2);
        assert_eq!((cards[0].used, cards[0].memory), (Some(35.0), Some((500_000_000, 0))));
        assert_eq!((cards[1].used, cards[1].memory), (Some(0.0), None));
    }

    #[test]
    fn a_card_of_macos() {
        let text = "+-o AGXAcceleratorG14G  <class AGXAcceleratorG14G>\n  {\n    \"model\" = \"Apple M2\"\n    \"PerformanceStatistics\" = {\"In use system memory\"=1000,\"Device Utilization %\"=7,\"Tiler Utilization %\"=5}\n  }\n";
        let cards = from_ioreg(text);
        assert_eq!(cards.len(), 1);
        assert_eq!(
            (cards[0].name.as_str(), cards[0].used, cards[0].memory),
            ("Apple M2", Some(7.0), Some((1000, 0)))
        );
        assert!(from_ioreg("").is_empty());
    }
}
