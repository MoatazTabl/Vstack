//! What every desktop on Linux has on D-Bus: services, notifications and links.

use std::collections::HashMap;
use std::fmt::Write;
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

/// ShowItems selects the files, including when they are in different folders.
pub fn show_files(paths: Vec<String>, token: String) {
    thread::spawn(move || {
        let uris: Vec<_> = paths.iter().map(|path| file_uri(path)).collect();
        let shown = block_on(async {
            let name = "org.freedesktop.FileManager1";
            Connection::session()
                .await?
                .call_method(
                    Some(name),
                    "/org/freedesktop/FileManager1",
                    Some(name),
                    "ShowItems",
                    &(uris, token),
                )
                .await
        });
        if shown.is_err() {
            notify(tr!("The file manager could not show these files."));
        }
    });
}

fn file_uri(path: &str) -> String {
    let mut uri = String::from("file://");
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            let _ = write!(uri, "%{byte:02X}");
        }
    }
    uri
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_urls_keep_special_characters_in_the_name() {
        let path = "/tmp/صورة #1?%\n.png";
        let uri = file_uri(path);
        assert_eq!(uri, "file:///tmp/%D8%B5%D9%88%D8%B1%D8%A9%20%231%3F%25%0A.png");
        assert_eq!(vstack_app::files::path(&uri), path);
    }
}
