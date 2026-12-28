//! Services and login items reported by the operating system.

use std::io;
use std::process::Command;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use vstack_logic::tr;

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Task {
    Enable,
    Disable,
    Start,
    Stop,
}

#[derive(Serialize)]
struct Entry {
    id: String,
    name: String,
    scope: &'static str,
    enabled: Option<bool>,
    running: Option<bool>,
    can_toggle: bool,
    can_run: bool,
    login: bool,
}

pub fn autostart(action: Option<(String, Task)>) -> Value {
    let (mut entries, partial) = read();
    let error = action.and_then(|(id, task)| {
        let Some(entry) = entries.iter().find(|entry| entry.id == id) else {
            return Some(tr!("That item is no longer available.").to_string());
        };
        let allowed = match task {
            Task::Enable | Task::Disable => entry.can_toggle,
            Task::Start | Task::Stop => entry.can_run,
        };
        if !allowed {
            return Some(tr!("This action is unavailable.").to_string());
        }
        let result = perform(entry, task);
        entries = read().0;
        result.err().map(|error| error.to_string())
    });
    entries.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.id.cmp(&b.id)));
    json!({"rows": entries, "partial": partial, "error": error})
}

fn checked(command: &mut Command) -> io::Result<String> {
    let output = command.output()?;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        let message = error.trim();
        return Err(io::Error::other(if message.is_empty() {
            tr!("The system could not complete the action.").to_string()
        } else {
            message.chars().take(600).collect()
        }));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(target_os = "linux")]
fn systemctl(user: bool) -> Command {
    let mut command = Command::new("/usr/bin/systemctl");
    command.args(["--no-pager", "--plain", "--no-legend"]).env("LC_ALL", "C");
    if user {
        command.arg("--user");
    }
    command
}

#[cfg(target_os = "linux")]
fn login_folders() -> (Option<std::path::PathBuf>, Vec<std::path::PathBuf>) {
    use std::path::PathBuf;
    let user = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .map(|path| path.join("autostart"));
    let other = std::env::var_os("XDG_CONFIG_DIRS").unwrap_or_else(|| "/etc/xdg".into());
    let folders = std::env::split_paths(&other)
        .filter(|path| path.is_absolute())
        .map(|path| path.join("autostart"))
        .collect();
    (user, folders)
}

#[cfg(target_os = "linux")]
fn desktop_value<'a>(data: &'a str, key: &str) -> Option<&'a str> {
    let mut lines = data.lines().skip_while(|line| line.trim() != "[Desktop Entry]");
    lines.next()?;
    lines.take_while(|line| !line.trim_start().starts_with('[')).find_map(|line| {
        let (name, value) = line.split_once('=')?;
        (name.trim() == key).then_some(value.trim())
    })
}

#[cfg(target_os = "linux")]
fn login_items() -> Vec<Entry> {
    use std::{collections::HashSet, fs};
    let (user, folders) = login_folders();
    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    let session = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let this_desktop = |names: &str| {
        session.split(':').any(|current| !current.is_empty() && names.split(';').any(|name| name == current))
    };
    for folder in user.as_ref().into_iter().chain(folders.iter()) {
        for path in fs::read_dir(folder).into_iter().flatten().flatten().map(|item| item.path()) {
            let Some(id) =
                path.file_name().and_then(|name| name.to_str()).filter(|id| id.ends_with(".desktop"))
            else {
                continue;
            };
            if !seen.insert(id.to_string()) {
                continue;
            }
            let Ok(data) = fs::read_to_string(&path) else { continue };
            let Some(name) = desktop_value(&data, "Name").or_else(|| id.strip_suffix(".desktop")) else {
                continue;
            };
            if desktop_value(&data, "OnlyShowIn").is_some_and(|names| !this_desktop(names))
                || desktop_value(&data, "NotShowIn").is_some_and(this_desktop)
            {
                continue;
            }
            entries.push(Entry {
                id: format!("login:{id}"),
                name: name.to_string(),
                scope: "user",
                enabled: Some(
                    desktop_value(&data, "Hidden") != Some("true")
                        && desktop_value(&data, "X-GNOME-Autostart-enabled") != Some("false"),
                ),
                running: None,
                can_toggle: user.is_some(),
                can_run: false,
                login: true,
            });
        }
    }
    entries
}

#[cfg(target_os = "linux")]
fn read() -> (Vec<Entry>, bool) {
    use std::collections::HashMap;

    let mut rows = login_items();
    let mut partial = false;
    for (user, scope) in [(true, "user"), (false, "system")] {
        let files = checked(systemctl(user).args(["list-unit-files", "--type=service"]));
        let state = checked(systemctl(user).args(["list-units", "--all", "--type=service"]));
        partial |= state.is_err() || files.is_err();
        let state = state.unwrap_or_default();
        let running: HashMap<_, _> = state
            .lines()
            .filter_map(|line| {
                let mut fields = line.split_whitespace();
                Some((fields.next()?, fields.nth(1)? == "active"))
            })
            .collect();
        let files = files.unwrap_or_default();
        for line in files.lines() {
            let mut fields = line.split_whitespace();
            let (Some(name), Some(status)) = (fields.next(), fields.next()) else { continue };
            if !name.ends_with(".service") || name.ends_with("@.service") || status == "alias" {
                continue;
            }
            let enabled = match status {
                "enabled" | "enabled-runtime" => Some(true),
                "disabled" => Some(false),
                _ => None,
            };
            rows.push(Entry {
                id: format!("{scope}:{name}"),
                name: name.into(),
                scope,
                enabled,
                running: Some(running.get(name).copied().unwrap_or_default()),
                can_toggle: enabled.is_some() && !name.starts_with("vstack"),
                can_run: !status.starts_with("masked") && !name.starts_with("vstack"),
                login: false,
            });
        }
    }
    (rows, partial)
}

#[cfg(target_os = "linux")]
fn perform(entry: &Entry, task: Task) -> io::Result<()> {
    use std::fs;
    let (_, id) = entry.id.split_once(':').ok_or(io::ErrorKind::InvalidInput)?;
    if !entry.login {
        let verb = match task {
            Task::Enable => "enable",
            Task::Disable => "disable",
            Task::Start => "start",
            Task::Stop => "stop",
        };
        // systemd's authorization agent handles protected system services.
        return checked(systemctl(entry.scope == "user").args([verb, "--", id])).map(drop);
    }
    let (user, folders) = login_folders();
    let user = user.ok_or(io::ErrorKind::NotFound)?;
    let destination = user.join(id);
    let data = fs::read_to_string(&destination).or_else(|error| {
        if error.kind() != io::ErrorKind::NotFound {
            return Err(error);
        }
        folders.iter().find_map(|folder| fs::read_to_string(folder.join(id)).ok()).ok_or(error)
    })?;
    let mut lines: Vec<_> = data.lines().map(str::to_owned).collect();
    let first =
        lines.iter().position(|line| line.trim() == "[Desktop Entry]").ok_or(io::ErrorKind::InvalidData)? + 1;
    let last = lines[first..]
        .iter()
        .position(|line| line.trim_start().starts_with('['))
        .map_or(lines.len(), |at| first + at);
    let enabled = matches!(task, Task::Enable);
    for index in (first..last).rev() {
        if lines[index]
            .split_once('=')
            .is_some_and(|(key, _)| matches!(key.trim(), "Hidden" | "X-GNOME-Autostart-enabled"))
        {
            lines.remove(index);
        }
    }
    lines.insert(first, format!("Hidden={}", !enabled));
    fs::create_dir_all(&user)?;
    // Replace the user's entry atomically, and never edit a system file or a symlink target.
    let temporary = user.join(format!(".vstack-{}-{}.tmp", std::process::id(), id));
    let mut file = fs::File::create_new(&temporary)?;
    let result = (|| {
        use std::io::Write;
        writeln!(file, "{}", lines.join("\n"))?;
        file.sync_all()?;
        fs::rename(&temporary, &destination)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}

#[cfg(target_os = "macos")]
fn user_domain() -> String {
    // SAFETY: getuid has no arguments or side effects.
    format!("gui/{}", unsafe { libc::getuid() })
}

#[cfg(target_os = "macos")]
fn read() -> (Vec<Entry>, bool) {
    use std::{collections::HashMap, fs, path::PathBuf};
    let output = checked(Command::new("/bin/launchctl").arg("list"));
    let mut partial = output.is_err();
    let output = output.unwrap_or_default();
    let domain = user_domain();
    let disabled = checked(Command::new("/bin/launchctl").args(["print-disabled", &domain]));
    partial |= disabled.is_err();
    let disabled = disabled.unwrap_or_default();
    let disabled: HashMap<_, _> = disabled
        .lines()
        .filter_map(|line| {
            let (label, state) = line.trim().split_once("=>")?;
            Some((label.trim().trim_matches('"'), state.trim() == "disabled"))
        })
        .collect();
    let mut rows = Vec::new();
    for line in output.lines().skip(1) {
        let mut fields = line.split_whitespace();
        let (Some(pid), Some(label)) = (fields.next(), fields.nth(1)) else { continue };
        rows.push(Entry {
            id: format!("service:{label}"),
            name: label.into(),
            scope: "user",
            enabled: disabled.get(label).map(|disabled| !disabled),
            running: Some(pid != "-"),
            can_toggle: false,
            can_run: pid != "-" && !label.starts_with("com.apple."),
            login: false,
        });
    }
    if let Some(home) = std::env::var_os("HOME") {
        let folder = PathBuf::from(home).join("Library/LaunchAgents");
        for path in fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path()) {
            if path.extension().and_then(|extension| extension.to_str()) != Some("plist") {
                continue;
            }
            let Some(path) = path.to_str() else { continue };
            let label = checked(
                Command::new("/usr/bin/plutil").args(["-extract", "Label", "raw", "-o", "-", "--", path]),
            );
            let Ok(label) = label else {
                partial = true;
                continue;
            };
            let label = label.trim();
            if label.is_empty() || label.contains('/') {
                continue;
            }
            rows.push(Entry {
                id: format!("login:{label}"),
                name: label.into(),
                scope: "user",
                enabled: Some(!disabled.get(label).copied().unwrap_or_default()),
                running: None,
                can_toggle: true,
                can_run: false,
                login: true,
            });
        }
    }
    (rows, partial)
}

#[cfg(target_os = "macos")]
fn perform(entry: &Entry, task: Task) -> io::Result<()> {
    let (_, id) = entry.id.split_once(':').ok_or(io::ErrorKind::InvalidInput)?;
    let target = format!("{}/{id}", user_domain());
    let mut command = Command::new("/bin/launchctl");
    match task {
        Task::Start => command.args(["kickstart", &target]),
        Task::Stop => command.args(["kill", "SIGTERM", &target]),
        Task::Enable => command.args(["enable", &target]),
        Task::Disable => command.args(["disable", &target]),
    };
    checked(&mut command).map(drop)
}

#[cfg(windows)]
fn powershell(script: &str) -> Command {
    use std::os::windows::process::CommandExt;
    use std::path::PathBuf;
    let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let mut command =
        Command::new(PathBuf::from(system).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"));
    command.args(["-NoProfile", "-NonInteractive", "-Command", script]).creation_flags(0x0800_0000);
    command
}

#[cfg(windows)]
fn disabled_startup() -> Option<std::path::PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(|folder| std::path::PathBuf::from(folder).join("Vstack/disabled-startup"))
}

#[cfg(windows)]
fn shortcuts(folder: &std::path::Path, enabled: bool) -> Vec<Entry> {
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let name = path.file_name()?.to_str()?;
            if !entry.file_type().ok()?.is_file() || !path.extension()?.to_str()?.eq_ignore_ascii_case("lnk")
            {
                return None;
            }
            Some(Entry {
                id: format!("shortcut:{name}"),
                name: path.file_stem()?.to_str()?.into(),
                scope: "user",
                enabled: Some(enabled),
                running: None,
                can_toggle: true,
                can_run: false,
                login: true,
            })
        })
        .collect()
}

#[cfg(windows)]
fn read() -> (Vec<Entry>, bool) {
    let output = checked(&mut powershell(
        r#"
        [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
        $ErrorActionPreference = 'Stop'
        $data = @{
            services = @(Get-CimInstance Win32_Service -OperationTimeoutSec 8 | Select-Object Name,DisplayName,State,StartMode)
            login = @(Get-CimInstance Win32_StartupCommand -OperationTimeoutSec 8 | Select-Object Name,Location)
            startup = [Environment]::GetFolderPath('Startup')
        }
        ConvertTo-Json -InputObject $data -Depth 4 -Compress
    "#,
    ));
    let Ok(output) = output else { return (Vec::new(), true) };
    let Ok(value) = serde_json::from_str::<Value>(&output) else { return (Vec::new(), true) };
    let mut rows = Vec::new();
    for row in value["services"].as_array().into_iter().flatten() {
        let Some(id) = row["Name"].as_str() else { continue };
        let mode = row["StartMode"].as_str().unwrap_or_default();
        rows.push(Entry {
            id: format!("service:{id}"),
            name: row["DisplayName"].as_str().unwrap_or(id).into(),
            scope: "system",
            enabled: Some(mode == "Auto"),
            running: Some(row["State"] == "Running"),
            can_toggle: matches!(mode, "Auto" | "Manual"),
            can_run: mode != "Disabled",
            login: false,
        });
    }
    for (index, row) in value["login"].as_array().into_iter().flatten().enumerate() {
        let Some(name) = row["Name"].as_str() else { continue };
        if row["Location"] == "Startup" {
            continue; // The per-user shortcuts are read below.
        }
        rows.push(Entry {
            id: format!("login:{index}"),
            name: name.into(),
            scope: "user",
            enabled: None,
            running: None,
            can_toggle: false,
            can_run: false,
            login: true,
        });
    }
    if let (Some(folder), Some(backup)) =
        (value["startup"].as_str().filter(|path| !path.is_empty()), disabled_startup())
    {
        let startup = std::path::Path::new(folder);
        rows.extend(shortcuts(startup, true));
        rows.extend(shortcuts(&backup, false));
    }
    (rows, false)
}

#[cfg(windows)]
fn perform(entry: &Entry, task: Task) -> io::Result<()> {
    let (_, id) = entry.id.split_once(':').ok_or(io::ErrorKind::InvalidInput)?;
    if entry.login {
        use std::os::windows::ffi::OsStrExt;
        use std::path::Path;
        use windows_sys::Win32::Storage::FileSystem::MoveFileW;
        let startup = checked(&mut powershell("[Environment]::GetFolderPath('Startup')"))?;
        let startup = Path::new(startup.trim());
        let backup = disabled_startup().ok_or(io::ErrorKind::NotFound)?;
        if !startup.is_absolute() || !backup.is_absolute() {
            return Err(io::ErrorKind::NotFound.into());
        }
        let (from, to) = match task {
            Task::Enable => (backup.join(id), startup.join(id)),
            Task::Disable => (startup.join(id), backup.join(id)),
            _ => return Err(io::ErrorKind::InvalidInput.into()),
        };
        if !from.symlink_metadata()?.file_type().is_file() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        std::fs::create_dir_all(to.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        let wide = |path: &Path| path.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
        // SAFETY: both paths are null terminated. MoveFileW fails if the destination exists.
        let moved = unsafe { MoveFileW(wide(&from).as_ptr(), wide(&to).as_ptr()) };
        return if moved == 0 { Err(io::Error::last_os_error()) } else { Ok(()) };
    }
    let verb = match task {
        Task::Enable => "enable",
        Task::Disable => "disable",
        Task::Start => "start",
        Task::Stop => "stop",
    };
    // Pass the exact service name as data. Never pass it through a shell expression or a wildcard.
    checked(
        powershell(
            r#"
        $ErrorActionPreference = 'Stop'
        $service = Get-Service | Where-Object { $_.Name -ceq $env:VSTACK_SERVICE_NAME }
        if (-not $service) { throw 'Service no longer exists.' }
        switch ($env:VSTACK_SERVICE_ACTION) {
            'enable' { $service | Set-Service -StartupType Automatic }
            'disable' { $service | Set-Service -StartupType Manual }
            'start' { $service | Start-Service }
            'stop' { $service | Stop-Service }
        }
    "#,
        )
        .env("VSTACK_SERVICE_NAME", id)
        .env("VSTACK_SERVICE_ACTION", verb),
    )
    .map(drop)
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn only_the_main_desktop_group_is_read() {
    assert_eq!(
        desktop_value(
            "[Desktop Entry]\nName=Tool\nHidden=false\n[Desktop Action run]\nHidden=true",
            "Hidden"
        ),
        Some("false")
    );
    assert_eq!(
        desktop_value("[Desktop Entry]\nName=Tool\n[Desktop Action run]\nHidden=true", "Hidden"),
        None
    );
}
