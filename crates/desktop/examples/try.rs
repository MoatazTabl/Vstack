//! Tries Vstack on Windows like a user would: copies in another program, presses Win+V, and looks what is pasted.
//!     cargo run -p vstack-desktop --example try -- target/debug/vstack.exe
//! It presses keys and fills the clipboard, so don't use the computer meanwhile. The history is one of its own.

#[cfg(windows)]
mod windows {
    use std::fs::{self, File};
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command};
    use std::ptr::{null, null_mut};
    use std::thread::sleep;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
        RegisterClipboardFormatW, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
    };
    use windows_sys::Win32::System::Ole::{CF_DIB, CF_DIBV5, CF_UNICODETEXT};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_KEYBOARD, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, MapVirtualKeyW, SendInput, SetFocus,
        VK_BACK, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_LWIN, VK_RETURN,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, DispatchMessageW, ES_MULTILINE, GetForegroundWindow, GetWindowTextW,
        MSG, PM_REMOVE, PeekMessageW, SetForegroundWindow, SetWindowTextW, TranslateMessage,
        WS_OVERLAPPEDWINDOW, WS_VISIBLE,
    };

    const V: u16 = b'V' as u16;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    /// Another program's window with a field for text.
    struct Field(HWND);

    impl Field {
        fn open(title: &str) -> Self {
            let style = WS_OVERLAPPEDWINDOW | WS_VISIBLE | ES_MULTILINE as u32;
            // SAFETY: the texts stay there during the call.
            let window = unsafe {
                let (class, title) = (wide("EDIT"), wide(title));
                let (none, menu, module) = (null_mut(), null_mut(), null_mut());
                CreateWindowExW(
                    0,
                    class.as_ptr(),
                    title.as_ptr(),
                    style,
                    60,
                    60,
                    500,
                    200,
                    none,
                    menu,
                    module,
                    null(),
                )
            };
            assert!(!window.is_null(), "no window");
            let field = Self(window);
            field.clear();
            field.focus();
            field
        }

        fn focus(&self) {
            // SAFETY: the window is ours.
            unsafe {
                SetForegroundWindow(self.0);
                SetFocus(self.0);
            }
            pump(200);
        }

        fn clear(&self) {
            // SAFETY: the window is ours, and the text stays there during the call.
            unsafe { SetWindowTextW(self.0, wide("").as_ptr()) };
        }

        fn text(&self) -> String {
            let mut text = [0; 4096];
            // SAFETY: the window is ours, and the length is right.
            let length = unsafe { GetWindowTextW(self.0, text.as_mut_ptr(), text.len() as i32) };
            String::from_utf16_lossy(&text[..length as usize])
        }

        /// What is there once something is, or after a few seconds.
        fn pasted(&self) -> String {
            wait(4000, || !self.text().is_empty());
            pump(150);
            self.text()
        }
    }

    /// Let our windows work for so many milliseconds.
    fn pump(milliseconds: u64) {
        wait(milliseconds, || false);
    }

    /// Returns whether it became true in time.
    fn wait(milliseconds: u64, test: impl Fn() -> bool) -> bool {
        let start = Instant::now();
        loop {
            // SAFETY: the message is only used here.
            unsafe {
                let mut message: MSG = std::mem::zeroed();
                while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            if test() {
                return true;
            }
            if start.elapsed() > Duration::from_millis(milliseconds) {
                return false;
            }
            sleep(Duration::from_millis(5));
        }
    }

    /// Press these together.
    fn press(keys: &[u16]) {
        let event = |key: u16, flags: u32| {
            // SAFETY: zeros are a valid event.
            let mut input: INPUT = unsafe { std::mem::zeroed() };
            input.r#type = INPUT_KEYBOARD;
            input.Anonymous.ki.wVk = key;
            // SAFETY: only numbers.
            input.Anonymous.ki.wScan = unsafe { MapVirtualKeyW(key.into(), MAPVK_VK_TO_VSC) } as u16;
            input.Anonymous.ki.dwFlags = flags;
            input
        };
        let down = keys.iter().map(|&key| event(key, 0));
        let up = keys.iter().rev().map(|&key| event(key, KEYEVENTF_KEYUP));
        for input in down.chain(up) {
            // SAFETY: one event of the right size.
            unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) };
            pump(15);
        }
    }

    fn type_text(text: &str) {
        text.to_uppercase().bytes().for_each(|key| press(&[key.into()]));
    }

    fn open_clipboard(window: HWND) {
        // SAFETY: the window is ours. Others may have it open for a moment.
        assert!(wait(3000, || unsafe { OpenClipboard(window) } != 0), "the clipboard is in use");
    }

    /// Copy these formats in the window.
    fn copy(field: &Field, formats: &[(u32, &[u8])]) {
        open_clipboard(field.0);
        // SAFETY: Windows owns the memory once it is on the clipboard.
        unsafe {
            EmptyClipboard();
            for (format, bytes) in formats {
                let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
                GlobalLock(memory).cast::<u8>().copy_from(bytes.as_ptr(), bytes.len());
                GlobalUnlock(memory);
                SetClipboardData(*format, memory);
            }
            CloseClipboard();
        }
        // To compare with the log of Vstack.
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        println!("copied at {}", now.as_millis());
        pump(400);
    }

    fn text_bytes(text: &str) -> Vec<u8> {
        wide(text).into_iter().flat_map(u16::to_le_bytes).collect()
    }

    fn copy_text(field: &Field, text: &str) {
        copy(field, &[(CF_UNICODETEXT.into(), &text_bytes(text))]);
    }

    fn format(name: &str) -> u32 {
        // SAFETY: the text stays there during the call.
        unsafe { RegisterClipboardFormatW(wide(name).as_ptr()) }
    }

    /// A picture in one colour, the way that screenshots are copied.
    fn picture(width: i32, height: i32) -> Vec<u8> {
        const HEADER: i32 = 124;
        let mut bytes = Vec::new();
        for number in [HEADER, width, height, 1 | 32 << 16, 0, width * height * 4] {
            bytes.extend(number.to_le_bytes());
        }
        bytes.resize(HEADER as usize, 0);
        bytes.extend([200, 80, 40, 255].repeat((width * height) as usize));
        bytes
    }

    /// The size of the picture on the clipboard.
    fn picture_size() -> Option<(i32, i32)> {
        // SAFETY: the memory stays there while the clipboard is open.
        unsafe {
            if IsClipboardFormatAvailable(CF_DIB.into()) == 0 {
                return None;
            }
            open_clipboard(null_mut());
            let data = GetClipboardData(CF_DIB.into());
            let size = (!data.is_null() && GlobalSize(data) >= 40).then(|| {
                let numbers = GlobalLock(data).cast::<i32>();
                let size = (numbers.add(1).read_unaligned(), numbers.add(2).read_unaligned().abs());
                GlobalUnlock(data);
                size
            });
            CloseClipboard();
            size
        }
    }

    /// A picture of the whole screen.
    fn photo(file: &Path) {
        let script = format!(
            "Add-Type -AssemblyName System.Windows.Forms, System.Drawing;
            $all = [Windows.Forms.Screen]::PrimaryScreen.Bounds;
            $picture = New-Object Drawing.Bitmap $all.Width, $all.Height;
            [Drawing.Graphics]::FromImage($picture).CopyFromScreen(0, 0, 0, 0, $picture.Size);
            $picture.Save('{}')",
            std::path::absolute(file).unwrap().display()
        );
        let _ = Command::new("powershell").args(["-NoProfile", "-Command", &script]).status();
    }

    struct Vstack {
        program: PathBuf,
        folder: PathBuf,
        process: Child,
    }

    impl Vstack {
        fn start(program: &Path, folder: &Path) -> Self {
            let log = File::options().create(true).append(true).open(folder.join("log.txt")).unwrap();
            let mut command = Command::new(program);
            command.env("LOCALAPPDATA", folder).env("VSTACK_DEBUG", "1").env("QT_FORCE_STDERR_LOGGING", "1");
            let start = Instant::now();
            let process = command.stderr(log).spawn().expect("Vstack doesn't start");
            let vstack = Self { program: program.into(), folder: folder.into(), process };
            // Not a fixed time: until it has drawn everything once, it can't hear about copies, and how long that
            // takes depends on the computer.
            let before = vstack.says("program started at");
            wait(5000, || vstack.says("program started at") > before);
            let starts = vstack.says("program started at");
            let is_ready = wait(60_000, || vstack.says("warm-up ended at") >= starts);
            assert!(is_ready, "Vstack isn't ready after a minute: {}", vstack.log());
            println!("Vstack was ready after {} ms", start.elapsed().as_millis());
            pump(200);
            vstack
        }

        fn log(&self) -> String {
            String::from_utf8_lossy(&fs::read(self.folder.join("log.txt")).unwrap()).into_owned()
        }

        /// How often it says that.
        fn says(&self, text: &str) -> usize {
            self.log().matches(text).count()
        }

        /// Press Win+V, and wait until the popup is there.
        fn open(&self) -> bool {
            let before = self.says("popup drawn");
            press(&[VK_LWIN, V]);
            let is_open = wait(5000, || self.says("popup drawn") > before);
            pump(250);
            is_open
        }

        fn restart(mut self) -> Self {
            self.process.kill().unwrap();
            self.process.wait().unwrap();
            Self::start(&self.program, &self.folder)
        }
    }

    pub fn run() -> usize {
        let program = PathBuf::from(std::env::args().nth(1).expect("which program?"));
        let folder = std::env::temp_dir().join(format!("vstack-try-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder); // from one that failed
        fs::create_dir_all(folder.join("Vstack")).unwrap();
        fs::write(folder.join("Vstack/welcomed"), "1").unwrap(); // the first start only gets in the way
        let mut failed = 0;
        let mut check = |name: &str, is_right: bool, what: &str| {
            println!("{} {name}{}", if is_right { "PASS" } else { "FAIL" }, if is_right { "" } else { what });
            failed += usize::from(!is_right);
        };
        let field = Field::open("Another program");
        let vstack = Vstack::start(&program, &folder);
        let start = Instant::now();
        let has_fonts = wait(30_000, || vstack.says("fonts read at ") > 0);
        println!("The fonts were read {} ms after that", start.elapsed().as_millis());
        check("it reads the fonts by itself", has_fonts, "");
        for text in ["first copy", "zebra", "مرحبا بالعالم", "last copy"] {
            copy_text(&field, text);
        }
        // Its own fonts don't have these letters.
        let is_quick = wait(1000, || vstack.says(" listed at ") >= 4);
        check("Arabic doesn't hold it up", is_quick, "");

        let is_open = vstack.open();
        check("Win+V opens the popup", is_open, "");
        // SAFETY: nothing is passed.
        let front = unsafe { GetForegroundWindow() };
        check("the popup has the keys", front != field.0, "");
        press(&[VK_RETURN]);
        let pasted = field.pasted();
        check(
            "Enter pastes the last copy into the window from before",
            pasted == "last copy",
            &format!(": {pasted:?}"),
        );

        field.clear();
        vstack.open();
        press(&[VK_DOWN]);
        press(&[VK_RETURN]);
        let pasted = field.pasted();
        check(
            "the one below is pasted with Down, in Arabic",
            pasted == "مرحبا بالعالم",
            &format!(": {pasted:?}"),
        );

        // Something can be copied while the popup is open, or arrive late.
        let copy_while_open = |text: &str| {
            let before = vstack.says(" listed at ");
            copy_text(&field, text);
            assert!(wait(5000, || vstack.says(" listed at ") > before), "{text:?} was not saved");
            pump(100);
        };
        field.clear();
        vstack.open();
        copy_while_open("while open");
        press(&[VK_RETURN]);
        let pasted = field.pasted();
        check("a new copy is selected if nothing was", pasted == "while open", &format!(": {pasted:?}"));

        field.clear();
        vstack.open();
        press(&[VK_DOWN]);
        copy_while_open("too late");
        press(&[VK_RETURN]);
        let pasted = field.pasted();
        check(
            "a new copy doesn't take the place of what was selected",
            pasted == "مرحبا بالعالم",
            &format!(": {pasted:?}"),
        );

        field.clear();
        vstack.open();
        type_text("zebar");
        pump(500);
        press(&[VK_RETURN]);
        let pasted = field.pasted();
        check("search finds it with a typo", pasted == "zebra", &format!(": {pasted:?}"));

        field.clear();
        let secret = format("ExcludeClipboardContentFromMonitorProcessing");
        copy(&field, &[(CF_UNICODETEXT.into(), &text_bytes("a password")), (secret, &[0])]);
        let (history, no) = (format("CanIncludeInClipboardHistory"), 0u32.to_le_bytes());
        copy(&field, &[(CF_UNICODETEXT.into(), &text_bytes("another password")), (history, &no)]);
        vstack.open();
        press(&[VK_RETURN]);
        let pasted = field.pasted();
        check("copies marked as secret are not saved", pasted == "zebra", &format!(": {pasted:?}"));

        let png = include_bytes!("../../../assets/icons/vstack-1024.png");
        let pictures: [(&str, u32, &[u8], _); 2] = [
            ("a screenshot", CF_DIBV5.into(), &picture(320, 200), (320, 200)),
            ("a picture from a browser", format("PNG"), png, (1024, 1024)),
        ];
        for (name, format, bytes, size) in pictures {
            if format == u32::from(CF_DIBV5) && std::env::var_os("WINEPREFIX").is_some() {
                println!("SKIP {name}: Wine can't hand it to other programs");
                continue;
            }
            copy(&field, &[(format, bytes)]);
            copy_text(&field, &format!("after {name}"));
            pump(700);
            if format == self::format("PNG") {
                let files = fs::read_dir(folder.join("Vstack/history.files")).unwrap();
                let saved = files.flatten().any(|entry| fs::read(entry.path()).is_ok_and(|data| data == png));
                check("PNG bytes survive the copy", saved, "");
            }
            vstack.open();
            press(&[VK_DOWN]);
            press(&[VK_RETURN]);
            wait(3000, || picture_size().is_some());
            pump(300); // until it is pasted too
            let found = picture_size();
            check(
                &format!("{name} is saved and offered again"),
                found == Some(size),
                &format!(": {found:?}"),
            );
        }

        // Its window is gone when the popup closes.
        let other = Field::open("Closes too early");
        vstack.open();
        // SAFETY: the window is ours.
        unsafe { DestroyWindow(other.0) };
        field.clear();
        press(&[VK_RETURN]);
        pump(2500);
        let (told, pasted) = (vstack.says("nothing was pasted"), field.text());
        check(
            "nothing is pasted into another window",
            told == 1 && pasted.is_empty(),
            &format!(": {told}, {pasted:?}"),
        );

        field.focus();
        let before = vstack.says("popup drawn");
        vstack.open();
        press(&[VK_ESCAPE]);
        pump(500);
        type_text("x");
        let text = field.text().to_lowercase();
        check(
            "Esc gives the keys back",
            text == "x" && vstack.says("popup drawn") > before,
            &format!(": {text:?}"),
        );
        press(&[VK_BACK]);

        let second =
            Command::new(&program).env("LOCALAPPDATA", &folder).env("QT_FORCE_STDERR_LOGGING", "1").status();
        check("it only runs once", second.is_ok_and(|status| !status.success()), "");

        let vstack = vstack.restart();
        field.focus();
        field.clear();
        vstack.open();
        type_text("first");
        pump(500);
        press(&[VK_RETURN]);
        let pasted = field.pasted();
        check("the history is still there after a restart", pasted == "first copy", &format!(": {pasted:?}"));

        // What was pasted stays on the clipboard, so Ctrl+V gives it again.
        field.clear();
        press(&[VK_CONTROL, V]);
        let pasted = field.pasted();
        check("Ctrl+V pastes it again", pasted == "first copy", &format!(": {pasted:?}"));

        // Enough to know how long opening takes.
        while vstack.says("first frame") < 50 {
            let before = vstack.says("first frame");
            vstack.open();
            press(&[VK_ESCAPE]);
            pump(250);
            if vstack.says("first frame") == before {
                break;
            }
        }

        // Every design has drawings of its own, that this Qt and this graphics driver have to understand.
        let mut vstack = vstack;
        let designs = ["liquid", "minimal", "retro", "terminal", "edgerunner", "paper", "bold", "vstack"];
        let opened = vstack.says("first frame");
        for design in designs {
            let settings = format!("{{\"design\": \"{design}\", \"theme\": \"light\"}}");
            fs::write(folder.join("Vstack/settings.json"), settings).unwrap();
            vstack = vstack.restart();
            field.focus();
            field.clear();
            vstack.open();
            pump(400);
            if let Some(pictures) = std::env::args().nth(2) {
                photo(&Path::new(&pictures).join(format!("{design}.png")));
            }
            press(&[VK_RETURN]);
            let pasted = field.pasted();
            check(&format!("the design {design} works"), pasted == "first copy", &format!(": {pasted:?}"));
        }
        let log = vstack.log();
        let mistakes: Vec<&str> =
            log.lines().filter(|line| line.contains("qrc:/") || line.contains("hader")).collect();
        check("no design has a mistake", mistakes.is_empty(), &format!(": {mistakes:#?}"));
        let mut times: Vec<f64> = log
            .lines()
            .filter_map(|line| line.split_once("first frame ")?.1.split(' ').next()?.parse().ok())
            .take(opened) // with the first design
            .collect();
        times.sort_by(f64::total_cmp);
        if !times.is_empty() {
            let at = |percent: usize| times[(times.len() * percent / 100).min(times.len() - 1)];
            println!(
                "The first frame came {} ms after the shortcut (median of {}), 95% within {} ms, the slowest after {} ms",
                at(50),
                times.len(),
                at(95),
                at(100)
            );
        }
        let problems: Vec<&str> = log
            .lines()
            .filter(|line| ["Error", "error", "can't"].iter().any(|word| line.contains(word)))
            .collect();
        check("no errors in the log", problems.is_empty(), &format!(": {problems:#?}"));
        let Vstack { mut process, .. } = vstack;
        let _ = process.kill();
        let _ = process.wait();
        if failed == 0 {
            // How long each copy took, to compare with "copied at".
            let steps = [
                "program started at",
                "interface loaded at",
                "warm-up",
                "clipboard changed at",
                " noticed at",
                " taken at",
                " listed at",
                "shortcut heard at",
            ];
            log.lines()
                .filter(|line| steps.iter().any(|step| line.contains(step)))
                .for_each(|line| println!("{line}"));
            let _ = fs::remove_dir_all(&folder);
        } else {
            println!("{log}");
        }
        failed
    }
}

fn main() {
    #[cfg(windows)]
    std::process::exit(windows::run().min(1) as i32);
    #[cfg(not(windows))]
    println!("This tries the version for Windows.");
}
