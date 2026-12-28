//! What the user does to programs: end them, send them a signal, and change how important they are.

use serde::Deserialize;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Act {
    /// Ask it to end, so that it can save.
    Quit,
    /// Quit an explicitly reviewed tree, checked again by the monitor.
    QuitTree,
    ForceTree,
    /// End it at once.
    Force,
    /// Not on Windows, which has none.
    Signal(i32),
    /// From -20 for the most important to 19. Only root may make one more important.
    Priority(i32),
}

/// Do that to these programs, by number and start. The first trouble is told, after trying all.
pub fn act(what: Act, programs: &[(u32, u64)]) -> Result<(), String> {
    let mut system = System::new();
    let ids: Vec<Pid> = programs.iter().map(|(id, _)| Pid::from_u32(*id)).collect();
    system.refresh_processes_specifics(ProcessesToUpdate::Some(&ids), true, ProcessRefreshKind::nothing());
    let mut trouble = None;
    for (id, started) in programs {
        // Its number may belong to another one by now. Then it is gone, which is fine.
        if system.process(Pid::from_u32(*id)).is_none_or(|process| process.start_time() != *started) {
            continue;
        }
        // 0 and below would mean many programs at once, and 1 starts all others.
        let result = if *id <= 1 || *id > i32::MAX as u32 {
            Err("The system needs this program.".to_string())
        } else if *id == std::process::id() {
            Err("That is this window. Close it instead.".into())
        } else {
            one(what, *id)
        };
        trouble = trouble.or(result.err());
    }
    trouble.map_or(Ok(()), Err)
}

#[cfg(unix)]
fn one(what: Act, id: u32) -> Result<(), String> {
    let signal = |signal| {
        // SAFETY: only numbers. The caller made sure that it means one program.
        check(unsafe { libc::kill(id as libc::pid_t, signal) })
    };
    match what {
        Act::Quit => signal(libc::SIGTERM),
        Act::QuitTree | Act::ForceTree => Err("Review the process tree first.".into()),
        Act::Force => signal(libc::SIGKILL),
        Act::Signal(number @ 1..=64) => signal(number),
        Act::Signal(_) => Err("There is no such signal.".into()),
        // SAFETY: only numbers.
        Act::Priority(nice) => {
            check(unsafe { libc::setpriority(libc::PRIO_PROCESS, id, nice.clamp(-20, 19)) })
        }
    }
}

#[cfg(unix)]
fn check(result: libc::c_int) -> Result<(), String> {
    if result == 0 {
        return Ok(());
    }
    let error = std::io::Error::last_os_error();
    match error.raw_os_error() {
        Some(libc::ESRCH) => Ok(()), // it ended by itself
        Some(libc::EPERM | libc::EACCES) => Err("Only an administrator may do that.".into()),
        _ => Err(error.to_string()),
    }
}

#[cfg(windows)]
fn one(what: Act, id: u32) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading as threads;

    let class = match what {
        Act::QuitTree | Act::ForceTree => return Err("Review the process tree first.".into()),
        Act::Signal(_) => return Err("Windows has no signals.".into()),
        Act::Quit | Act::Force => {
            // It asks the windows of the program to close, or ends it.
            let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
            let mut command =
                std::process::Command::new(std::path::Path::new(&system).join(r"System32\taskkill.exe"));
            command.args(["/PID", &id.to_string()]).creation_flags(0x0800_0000); // no console window
            if what == Act::Force {
                command.arg("/F");
            }
            let output = command.output().map_err(|error| error.to_string())?;
            let reason = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return if output.status.success() { Ok(()) } else { Err(reason) };
        }
        Act::Priority(..=-10) => threads::HIGH_PRIORITY_CLASS,
        Act::Priority(-9..=-1) => threads::ABOVE_NORMAL_PRIORITY_CLASS,
        Act::Priority(0) => threads::NORMAL_PRIORITY_CLASS,
        Act::Priority(1..=10) => threads::BELOW_NORMAL_PRIORITY_CLASS,
        Act::Priority(_) => threads::IDLE_PRIORITY_CLASS,
    };
    // SAFETY: the handle is checked, and closed once.
    let is_done = unsafe {
        let process = threads::OpenProcess(threads::PROCESS_SET_INFORMATION, 0, id);
        !process.is_null() && {
            let is_done = threads::SetPriorityClass(process, class) != 0;
            CloseHandle(process);
            is_done
        }
    };
    if is_done { Ok(()) } else { Err(std::io::Error::last_os_error().to_string()) }
}

/// The priority of a program, from -20 to 19.
#[cfg(unix)]
pub fn priority(id: u32) -> Option<i32> {
    // SAFETY: only numbers. -1 is also an answer, so a trouble can't be told from it.
    Some(unsafe { libc::getpriority(libc::PRIO_PROCESS, id) })
}

#[cfg(windows)]
pub fn priority(id: u32) -> Option<i32> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading as threads;
    // SAFETY: the handle is checked, and closed once.
    let class = unsafe {
        let process = threads::OpenProcess(threads::PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if process.is_null() {
            return None;
        }
        let class = threads::GetPriorityClass(process);
        CloseHandle(process);
        class
    };
    Some(match class {
        threads::HIGH_PRIORITY_CLASS | threads::REALTIME_PRIORITY_CLASS => -10,
        threads::ABOVE_NORMAL_PRIORITY_CLASS => -5,
        threads::BELOW_NORMAL_PRIORITY_CLASS => 5,
        threads::IDLE_PRIORITY_CLASS => 19,
        _ => 0,
    })
}

#[cfg(all(test, unix))]
mod tests {
    use std::process::{Child, Command};

    use super::*;

    fn begin() -> (Child, u32, u64) {
        let child = Command::new("sleep").arg("30").spawn().unwrap();
        let id = child.id();
        let mut system = System::new();
        let pid = Pid::from_u32(id);
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[pid]),
            true,
            ProcessRefreshKind::nothing(),
        );
        let started = system.process(pid).unwrap().start_time();
        (child, id, started)
    }

    #[test]
    fn only_the_program_that_was_meant_ends() {
        let (mut child, id, started) = begin();
        // Another one that had this number before.
        assert_eq!(act(Act::Force, &[(id, started - 5)]), Ok(()));
        assert!(child.try_wait().unwrap().is_none(), "it still runs");
        assert_eq!(act(Act::Priority(5), &[(id, started)]), Ok(()));
        assert_eq!(priority(id), Some(5));
        assert_eq!(act(Act::Signal(99), &[(id, started)]), Err("There is no such signal.".into()));
        assert_eq!(act(Act::Quit, &[(id, started)]), Ok(()));
        assert!(!child.wait().unwrap().success());
    }

    #[test]
    fn some_are_never_ended() {
        let mut system = System::new();
        let ids = [Pid::from_u32(1), Pid::from_u32(std::process::id())];
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&ids),
            true,
            ProcessRefreshKind::nothing(),
        );
        for id in ids {
            let started = system.process(id).unwrap().start_time();
            assert!(act(Act::Force, &[(id.as_u32(), started)]).is_err());
        }
        assert_eq!(act(Act::Force, &[(0, 0), (u32::MAX, 0)]), Ok(()), "there are no such programs");
    }
}
