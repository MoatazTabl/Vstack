//! What every desktop on Linux has on D-Bus: services, notifications and links.

use std::collections::HashMap;
use std::thread;
use vstack_app::tr;

use zbus::{Connection, OwnedObjectPath, Variant, block_on, proxy};

/// Starts and stops the programs of the session.
#[proxy(
    interface = "org.freedesktop.systemd1.Manager",
    default_service = "org.freedesktop.systemd1",
    default_path = "/org/freedesktop/systemd1"
)]
pub trait Systemd {
    /// Read the files of all units again. An update may have changed ours.
    fn reload(&self) -> zbus::Result<()>;
    fn start_unit(&self, name: &str, mode: &str) -> zbus::Result<OwnedObjectPath>;
    fn restart_unit(&self, name: &str, mode: &str) -> zbus::Result<OwnedObjectPath>;
    fn stop_unit(&self, name: &str, mode: &str) -> zbus::Result<OwnedObjectPath>;
}

/// Show a notification.
pub fn notify(text: impl Into<String>) {
    let text = text.into();
    thread::spawn(move || {
        let (actions, hints): (&[&str], HashMap<&str, Variant>) = (&[], HashMap::new());
        let body =
            ("Vstack", 0u32, "io.github.MoatazTabl.Vstack", "Vstack", text.as_str(), actions, hints, -1i32);
        let sent = block_on(async {
            let (name, path) = ("org.freedesktop.Notifications", "/org/freedesktop/Notifications");
            Connection::session().await?.call_method(Some(name), path, Some(name), "Notify", &body).await
        });
        if sent.is_err() {
            eprintln!("vstack: a notice can't be shown: {text}");
        }
    });
}

/// Open a web page in the user's browser. The desktop starts it: what we start ourselves would have no
/// network, like us.
pub fn open_link(address: String, token: String) {
    thread::spawn(move || {
        let options = HashMap::from([("activation_token", Variant::from(token.as_str()))]);
        let opened = block_on(async {
            let (name, path) = ("org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop");
            let interface = "org.freedesktop.portal.OpenURI";
            let body = ("", address.as_str(), options);
            Connection::session()
                .await?
                .call_method(Some(name), path, Some(interface), "OpenURI", &body)
                .await
        });
        if let Err(error) = opened {
            eprintln!("vstack: a link can't be opened: {error}");
            notify(tr!("That link could not be opened."));
        }
    });
}
