//! What the versions for KDE and GNOME share: the installed apps, the network and what D-Bus offers everywhere.
#![cfg(target_os = "linux")]

pub mod apps;
pub mod folders;
pub mod history;
pub mod offer;
pub mod session;
pub mod speed;
pub mod stop;
pub mod traffic;

/// The app that a program belongs to, for the system page. The same as on the network page.
pub fn identify() -> vstack_app::system::Identify {
    Box::new(|number, _, known| {
        let vstack_app::traffic::Used { id, name, icon, .. } = traffic::app_of(number);
        // Linux hides the files of programs of other users, but not their names.
        if name == format!("Process {number}") && !known.is_empty() {
            return vstack_app::system::App { id: known.into(), name: known.into(), icon };
        }
        vstack_app::system::App { id, name, icon }
    })
}
