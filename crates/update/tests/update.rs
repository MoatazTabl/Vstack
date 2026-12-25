//! Real releases in a folder, for programs that are only scripts.
#![cfg(target_os = "linux")]

use std::fs;
use std::io::{Cursor, empty};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use minisign::{KeyAlgorithm, KeyPair};
use vstack_update::{Program, Release, Source, Version, Waiting, fetch, install, look, swap};

struct Test {
    root: PathBuf,
    key: KeyPair,
    source: Source,
    waiting: Waiting,
}

fn version(text: &str) -> Version {
    text.parse().unwrap()
}

fn script(file: &Path, text: &str) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, format!("#!/bin/sh\n{text}\n")).unwrap();
    fs::set_permissions(file, fs::Permissions::from_mode(0o755)).unwrap();
}

fn read(file: impl AsRef<Path>) -> String {
    fs::read_to_string(file).unwrap_or_default()
}

fn names(folder: &Path) -> Vec<String> {
    let names = fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap());
    let mut names: Vec<String> = names.collect();
    names.sort();
    names
}

impl Test {
    /// With version 0.1.0 of the program.
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("vstack-update-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("web")).unwrap();
        let key = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
        let from = format!("file://{}", root.join("web").display());
        let source = Source { from, key: key.pk.to_base64() };
        let test = Self { waiting: Waiting::new(&root.join("data")), root, key, source };
        test.program(&test.root.join("app"), "0.1.0", "sleep 60");
        fs::write(test.root.join("app/mine.txt"), "of the user").unwrap();
        test
    }

    fn app(&self) -> PathBuf {
        self.root.join("app")
    }

    /// It writes down which version was started, and then does this.
    fn program(&self, folder: &Path, version: &str, then: &str) {
        script(&folder.join("Vstack"), &format!("echo {version} >> {}/started\n{then}", self.root.display()));
        fs::create_dir_all(folder.join("qml")).unwrap();
        fs::write(folder.join("qml/part"), version).unwrap();
    }

    fn sign(&self, data: &[u8]) -> String {
        minisign::sign(None, &self.key.sk, Cursor::new(data), None, None).unwrap().into_string()
    }

    fn tell(&self, release: &Release) {
        let text = serde_json::to_string(release).unwrap();
        fs::write(self.root.join("web/latest.json"), &text).unwrap();
        fs::write(self.root.join("web/latest.json.minisig"), self.sign(text.as_bytes())).unwrap();
    }

    fn release(&self, version: &str, then: &str) -> Release {
        let made = self.root.join("made");
        let _ = fs::remove_dir_all(&made);
        self.program(&made.join("Vstack"), version, then);
        symlink("part", made.join("Vstack/qml/link")).unwrap();
        fs::copy(env!("CARGO_BIN_EXE_vstack-update"), made.join("Vstack/vstack-update")).unwrap();
        let file = format!("Vstack-{version}-linux.zip");
        let zip = self.root.join("web").join(&file);
        let mut tar = Command::new("/usr/bin/bsdtar");
        assert!(
            tar.args(["--format", "zip", "-cf"])
                .arg(&zip)
                .arg("-C")
                .arg(&made)
                .arg("Vstack")
                .status()
                .unwrap()
                .success()
        );
        let data = fs::read(&zip).unwrap();
        let program = Program { file, size: data.len() as u64, signature: self.sign(&data) };
        let release = Release { version: version.into(), programs: [("linux".into(), program)].into() };
        self.tell(&release);
        release
    }

    fn look(&self) -> Result<Option<(Version, Program)>, String> {
        look(&self.source, &self.waiting, version("0.1.0"))
    }

    fn get(&self) -> Result<(), String> {
        let (version, program) = self.look()?.expect("there is a new version");
        fetch(&self.source, &self.waiting, version, &program)
    }

    fn started(&self) -> Vec<String> {
        read(self.root.join("started")).lines().map(Into::into).collect()
    }
}

impl Drop for Test {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn a_new_version_is_found_fetched_and_installed() {
    let test = Test::new("good");
    test.release("0.2.0", "exit 0");
    assert_eq!(test.look().unwrap().unwrap().0, version("0.2.0"));
    assert_eq!(test.waiting.ready(version("0.1.0")), None);
    test.get().unwrap();
    assert_eq!(test.waiting.ready(version("0.1.0")), Some(version("0.2.0")));
    assert_eq!(test.waiting.ready(version("0.2.0")), None, "it is installed already");
    assert!(test.waiting.installer().is_file());
    install(&test.waiting, version("0.2.0"), &test.app(), empty()).unwrap();
    assert_eq!(test.started(), ["0.2.0"]);
    assert_eq!(read(test.app().join("qml/part")), "0.2.0");
    assert_eq!(fs::read_link(test.app().join("qml/link")).unwrap(), Path::new("part"));
    assert_eq!(read(test.app().join("mine.txt")), "of the user");
    test.waiting.tidy(&test.app()).unwrap();
    assert_eq!(names(&test.app()), ["Vstack", "mine.txt", "qml", "vstack-update"]);
    assert!(names(&test.root.join("data")).is_empty());
}

#[test]
fn the_same_or_an_older_version_is_no_update() {
    let test = Test::new("old");
    for old in ["0.1.0", "0.0.9"] {
        test.release(old, "");
        assert!(test.look().unwrap().is_none(), "{old}");
    }
    // Nothing for this system.
    test.tell(&Release { version: "9.0.0".into(), ..Release::default() });
    assert!(test.look().unwrap().is_none());
}

#[test]
fn only_what_is_signed_with_the_key_is_used() {
    let test = Test::new("signed");
    let web = test.root.join("web");
    let release = test.release("0.2.0", "");
    let zip = web.join("Vstack-0.2.0-linux.zip");
    let good = fs::read(&zip).unwrap();
    let is_refused = |what: &str| {
        let error = test.get().unwrap_err();
        assert_eq!(test.waiting.ready(version("0.1.0")), None, "{what}");
        assert!(!test.waiting.contents().exists(), "{what}: it was unpacked");
        error
    };

    // One changed byte, and then another size.
    let mut bad = good.clone();
    *bad.last_mut().unwrap() ^= 1;
    fs::write(&zip, &bad).unwrap();
    assert!(is_refused("changed").contains("signature"));
    fs::write(&zip, &good[1..]).unwrap();
    is_refused("shorter");
    fs::write(&zip, [&good[..], b"x"].concat()).unwrap();
    is_refused("longer");
    fs::remove_file(&zip).unwrap();
    is_refused("missing");
    fs::write(&zip, &good).unwrap();

    // Someone else's signature.
    let other = Test::new("other");
    let mut fake = release.clone();
    fake.programs.get_mut("linux").unwrap().signature = other.sign(&good);
    test.tell(&fake);
    assert!(is_refused("by someone else").contains("signature"));

    // The same for latest.json.
    test.tell(&release);
    let text = read(web.join("latest.json"));
    fs::write(web.join("latest.json"), text.replace("\"0.2.0\"", "\"0.3.0\"")).unwrap();
    assert!(test.look().unwrap_err().contains("signature"));
    fs::write(web.join("latest.json.minisig"), other.sign(read(web.join("latest.json")).as_bytes())).unwrap();
    assert!(test.look().unwrap_err().contains("signature"));
    fs::remove_file(web.join("latest.json.minisig")).unwrap();
    assert!(test.look().is_err());

    // A signed name that leads elsewhere.
    for name in ["../web/Vstack-0.2.0-linux.zip", "a/b", "", ".hidden", "a?b", "a b"] {
        let mut fake = release.clone();
        fake.programs.get_mut("linux").unwrap().file = name.into();
        test.tell(&fake);
        assert!(test.look().is_err(), "{name}");
    }
    test.tell(&release);
    test.get().unwrap();
}

#[test]
fn a_version_that_crashes_is_taken_back() {
    let test = Test::new("crash");
    test.program(&test.app(), "0.1.0", "exit 0");
    test.release("0.2.0", "exit 1");
    test.get().unwrap();
    let error = install(&test.waiting, version("0.2.0"), &test.app(), empty()).unwrap_err();
    assert!(error.contains("crashed"), "{error}");
    assert_eq!(test.started(), ["0.2.0", "0.1.0"]);
    assert_eq!(test.waiting.failed(version("0.2.0")), Some(error));
    assert_eq!(test.waiting.failed(version("0.3.0")), None);
    assert_eq!(read(test.app().join("qml/part")), "0.1.0");
    assert_eq!(names(&test.app()), ["Vstack", "mine.txt", "qml"], "what only the new one had is gone");
}

#[test]
fn nothing_changes_if_a_file_cannot_be_replaced() {
    let test = Test::new("locked");
    let new = test.root.join("new");
    test.program(&new, "0.2.0", "");
    let part = test.app().join("qml");
    fs::set_permissions(test.app(), fs::Permissions::from_mode(0o555)).unwrap();
    assert!(swap(&new, &test.app()).is_err());
    fs::set_permissions(test.app(), fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(read(part.join("part")), "0.1.0");
    assert_eq!(names(&test.app()), ["Vstack", "mine.txt", "qml"]);

    // Some names were moved already when one fails: a folder that can't be written can't be moved either.
    fs::set_permissions(&part, fs::Permissions::from_mode(0o555)).unwrap();
    let result = swap(&new, &test.app());
    fs::set_permissions(&part, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(result.is_err());
    assert_eq!(read(part.join("part")), "0.1.0");
    assert!(read(test.app().join("Vstack")).contains("0.1.0"));
    assert_eq!(names(&test.app()), ["Vstack", "mine.txt", "qml"]);
}

#[test]
fn the_new_installer_waits_until_the_old_version_ends() {
    let test = Test::new("waits");
    // Its version is the one that it was built with, so it can only tell that it failed for that one.
    test.release("0.2.0", "exit 0");
    test.get().unwrap();
    let mut old = Command::new("/usr/bin/sleep").arg("60").stdout(Stdio::piped()).spawn().unwrap();
    let mut installer = Command::new(test.waiting.installer())
        .arg("install")
        .arg(test.root.join("data"))
        .arg(test.app())
        .stdin(old.stdout.take().unwrap())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(400));
    assert!(installer.try_wait().unwrap().is_none());
    assert_eq!(read(test.app().join("qml/part")), "0.1.0", "the old one still runs");
    let since = Instant::now();
    old.kill().unwrap();
    old.wait().unwrap();
    assert!(installer.wait().unwrap().success());
    assert!(since.elapsed() < Duration::from_secs(5));
    assert_eq!(read(test.app().join("qml/part")), "0.2.0");
    assert_eq!(test.started(), ["0.2.0"]);
}
