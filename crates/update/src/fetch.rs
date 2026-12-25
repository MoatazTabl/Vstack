//! Gets a release and unpacks it, with the programs that both systems bring for that.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::release::{Program, Release, Version, check_file};
use crate::{FROM, SYSTEM, Waiting, key, remove};

/// Where updates come from, and whose they have to be.
#[derive(Clone, Debug)]
pub struct Source {
    pub from: String,
    pub key: String,
}

impl Default for Source {
    fn default() -> Self {
        Self { from: FROM.into(), key: key().into() }
    }
}

/// More than any `latest.json` has.
const MOST: u64 = 1 << 20;

/// Only the one of the system, whatever else is called like that.
fn tool(name: &str) -> Command {
    let mut command = if cfg!(windows) {
        let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        Command::new(PathBuf::from(system).join("System32").join(format!("{name}.exe")))
    } else {
        Command::new(Path::new("/usr/bin").join(name))
    };
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // no console window
    command.stdin(Stdio::null());
    command
}

fn run(mut command: Command, what: &str) -> Result<(), String> {
    let output = command.output().map_err(|error| format!("{what}: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    let reason = String::from_utf8_lossy(&output.stderr);
    Err(format!("{what}: {}", reason.lines().last().unwrap_or("it failed").trim()))
}

fn download(source: &Source, name: &str, most: u64, to: &Path) -> Result<(), String> {
    let mut curl = tool("curl");
    // The first line of arguments keeps out settings of the user, and everything that isn't encrypted. A `file:` address
    // can only be the one that was set while building.
    curl.args(["--disable", "--proto", "=https,file", "--proto-redir", "=https", "--tlsv1.2"])
        .args(["--fail", "--silent", "--show-error", "--location", "--user-agent", "curl"])
        // Slow is fine, but not standing still.
        .args(["--connect-timeout", "20", "--speed-limit", "500", "--speed-time", "60"])
        .args(["--max-filesize", &most.to_string(), "--output"])
        .arg(to)
        .arg(format!("{}/{name}", source.from));
    run(curl, "the update can't be downloaded")
}

fn unpack(file: &Path, to: &Path) -> Result<(), String> {
    fs::create_dir_all(to).map_err(|error| error.to_string())?;
    let mut command = if cfg!(target_os = "macos") {
        let mut ditto = tool("ditto"); // keeps the signature of the app right
        ditto.args(["-x", "-k"]).arg(file).arg(to);
        ditto
    } else {
        let mut tar = tool(if cfg!(windows) { "tar" } else { "bsdtar" });
        tar.arg("-xf").arg(file).arg("-C").arg(to);
        tar
    };
    command.current_dir(to);
    run(command, "the update can't be unpacked")
}

/// The newest version, if it is newer than this one and there is a program for this system.
pub fn look(
    source: &Source,
    waiting: &Waiting,
    current: Version,
) -> Result<Option<(Version, Program)>, String> {
    let folder = waiting.0.join("look");
    let looked = (|| {
        remove(&folder).and_then(|()| fs::create_dir_all(&folder)).map_err(|error| error.to_string())?;
        let (latest, signature) = (folder.join("latest.json"), folder.join("latest.json.minisig"));
        download(source, "latest.json", MOST, &latest)?;
        download(source, "latest.json.minisig", MOST, &signature)?;
        let text = fs::read(&latest).map_err(|error| error.to_string())?;
        let signature = fs::read_to_string(&signature).map_err(|error| error.to_string())?;
        let mut release = Release::read(&text, &signature, &source.key)?;
        let version: Version = release.version.parse()?;
        let program = release.programs.remove(SYSTEM).filter(|_| version > current);
        Ok(program.map(|program| (version, program)))
    })();
    let _ = remove(&folder);
    looked
}

/// Get a version and unpack it, so that it can be installed.
pub fn fetch(source: &Source, waiting: &Waiting, version: Version, program: &Program) -> Result<(), String> {
    let text = |error: std::io::Error| error.to_string();
    waiting.clear().map_err(text)?;
    fs::create_dir_all(&waiting.0).map_err(text)?;
    let file = waiting.0.join("download.zip");
    let fetched = (|| {
        download(source, &program.file, program.size, &file)?;
        check_file(&file, program, &source.key)?;
        unpack(&file, &waiting.unpacked())?;
        remove(&file).map_err(text)?;
        if !waiting.contents().join(crate::PROGRAM).exists() || !waiting.installer().is_file() {
            return Err("a part of the update is missing".into());
        }
        waiting.set_ready(version).map_err(text)
    })();
    if fetched.is_err() {
        let _ = waiting.clear();
    }
    fetched
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use minisign::{KeyAlgorithm, KeyPair};

    use super::*;

    /// On each system with what that has. `tests/update.rs` tries the rest.
    #[test]
    fn the_tools_of_the_system_get_and_unpack_a_release() {
        let root = std::env::temp_dir().join(format!("vstack-update-tools-{}", std::process::id()));
        let _ = remove(&root);
        let (web, waiting) = (root.join("a web"), Waiting::new(&root.join("a folder")));
        // What the release has is the same as what waits later.
        let made = Waiting::new(&root.join("made"));
        for file in [made.installer(), made.contents().join(crate::PROGRAM).join("file")] {
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, "something").unwrap();
        }
        fs::create_dir_all(&web).unwrap();
        let zip = web.join("Vstack.zip");
        let mut pack = if cfg!(target_os = "macos") {
            let mut ditto = tool("ditto");
            ditto.args(["-c", "-k"]).arg(made.unpacked()).arg(&zip);
            ditto
        } else {
            let mut tar = tool(if cfg!(windows) { "tar" } else { "bsdtar" });
            tar.args(["--format", "zip", "-cf"]).arg(&zip).arg("-C").arg(made.unpacked()).arg("Vstack");
            tar
        };
        assert!(pack.status().unwrap().success());

        let key = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
        let sign =
            |data: &[u8]| minisign::sign(None, &key.sk, Cursor::new(data), None, None).unwrap().into_string();
        let data = fs::read(&zip).unwrap();
        let program = Program { file: "Vstack.zip".into(), size: data.len() as u64, signature: sign(&data) };
        let release = Release { version: "9.0.0".into(), programs: [(SYSTEM.into(), program)].into() };
        let text = serde_json::to_string(&release).unwrap();
        fs::write(web.join("latest.json"), &text).unwrap();
        fs::write(web.join("latest.json.minisig"), sign(text.as_bytes())).unwrap();

        let address = web.display().to_string().replace('\\', "/").replace(' ', "%20");
        let from = format!("file:///{}", address.trim_start_matches('/'));
        let source = Source { from, key: key.pk.to_base64() };
        let current = "0.1.0".parse().unwrap();
        let (version, program) = look(&source, &waiting, current).unwrap().unwrap();
        fetch(&source, &waiting, version, &program).unwrap();
        assert_eq!(waiting.ready(current), Some(version));
        remove(&root).unwrap();
    }
}
