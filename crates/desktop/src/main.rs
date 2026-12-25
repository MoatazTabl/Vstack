//! Vstack for Windows and macOS. What it does is in `vstack-app`, and the interface is in `ui/`. Both systems
//! use the same code here: what differs is in `ui/windows.cpp` and `ui/mac.mm`.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(any(windows, target_os = "macos"))]
mod clipboard;
#[cfg(any(windows, target_os = "macos"))]
mod desktop;
#[cfg(any(windows, target_os = "macos"))]
mod history;
#[cfg(any(windows, target_os = "macos"))]
mod programs;
#[cfg(any(windows, target_os = "macos"))]
mod qt;
#[cfg(any(windows, target_os = "macos"))]
mod shortcut;
#[cfg(any(windows, target_os = "macos"))]
mod traffic;
#[cfg(any(windows, target_os = "macos"))]
mod update;

#[cfg(any(windows, target_os = "macos"))]
fn main() -> std::process::ExitCode {
    desktop::run()
}

#[cfg(not(any(windows, target_os = "macos")))]
fn main() {
    eprintln!("This is the version for Windows and macOS. Use vstack-kde, or the extension for GNOME.");
}
