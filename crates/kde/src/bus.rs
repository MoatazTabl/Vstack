//! The daemon with the full history, and other programs on the session bus. In threads of their own, so the
//! popup never waits for them.

use std::collections::HashMap;
use std::fs::File;
use std::sync::atomic::AtomicU64;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use vstack_ipc::{APP_ID, BUILD, Item, Match, OBJECT_PATH};
use zbus::{Connection, Variant, block_on, fdo, proxy};
use zbus::{Fd, OwnedFd, OwnedObjectPath};

use vstack_app::history::{self, History, Result, Trouble};
use vstack_app::kind::Tab;
use vstack_app::large::{self, Files};
use vstack_app::list::{Origin, Secrets};
use vstack_app::queue::{Change, Lasting, Queue};
use vstack_app::{Hides, Limits, Mailbox, News, Request, lock};

use crate::state;
use crate::stop::Stop;

/// How long a new daemon may need to start.
const RESTART: Duration = Duration::from_secs(5);

#[proxy(interface = "io.github.MoatazTabl.Vstack1")]
trait Daemon {
    fn add(&self, id: &str, text: &str, pinned: bool, formats: &[(String, Vec<u8>)]) -> zbus::Result<bool>;
    fn add_large(
        &self,
        id: &str,
        text: &str,
        pinned: bool,
        formats: &[(String, Vec<u8>)],
        large: &[(&str, Fd<'_>)],
    ) -> zbus::Result<(bool, String)>;
    fn open_large(&self, id: &str) -> zbus::Result<Vec<(String, OwnedFd)>>;
    fn thumbnail(&self, id: &str) -> zbus::Result<Vec<u8>>;
    fn keep_thumbnail(&self, id: &str, picture: &[u8]) -> zbus::Result<()>;
    fn touch(&self, id: &str) -> zbus::Result<()>;
    fn pasted(&self, id: &str, at: i64) -> zbus::Result<()>;
    fn remove(&self, id: &str) -> zbus::Result<()>;
    fn restore(&self, id: &str) -> zbus::Result<()>;
    fn set_pinned(&self, id: &str, pinned: bool) -> zbus::Result<()>;
    fn set_app(&self, id: &str, app: &str, source: &str) -> zbus::Result<()>;
    fn set_secret(&self, id: &str, secret: bool) -> zbus::Result<()>;
    fn origins(&self, ids: &[&str]) -> zbus::Result<Vec<Origin>>;
    fn clear(&self) -> zbus::Result<()>;
    fn restore_cleared(&self) -> zbus::Result<()>;
    fn clear_as(&self, number: i64) -> zbus::Result<()>;
    fn restore_clear(&self, number: i64) -> zbus::Result<()>;
    fn recent(&self, offset: u32, limit: u32) -> zbus::Result<Vec<Item>>;
    fn pinned(&self, offset: u32, limit: u32) -> zbus::Result<Vec<Item>>;
    fn get(&self, id: &str) -> zbus::Result<Vec<Item>>;
    fn older(&self, id: &str, limit: u32) -> zbus::Result<Vec<Item>>;
    fn limits(&self) -> zbus::Result<Limits>;
    fn set_limits(&self, items: u32, days: u32, megabytes: u32) -> zbus::Result<()>;
    fn usage(&self) -> zbus::Result<(u32, u64)>;
    fn search(&self, query: &str, limit: u32) -> zbus::Result<Vec<Match>>;
    fn find(&self, query: &str, tab: &str, limit: u32) -> zbus::Result<Vec<(Match, String, u8)>>;
    fn secrets(&self) -> zbus::Result<Secrets>;
    #[zbus(property(emits_changed_signal = "false"))]
    fn hide_secrets(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn set_hide_secrets(&self, hide: bool) -> zbus::Result<()>;
    #[zbus(property(emits_changed_signal = "false"))]
    fn hide_codes(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn set_hide_codes(&self, hide: bool) -> zbus::Result<()>;
    fn close(&self) -> zbus::Result<()>;
    #[zbus(signal)]
    fn expired(&self, ids: Vec<String>) -> zbus::Result<()>;
    // Asked for after every change instead: the daemon only finds damage while it does something.
    #[zbus(property(emits_changed_signal = "false"))]
    fn build(&self) -> zbus::Result<String>;
    #[zbus(property(emits_changed_signal = "false"))]
    fn damaged_file(&self) -> zbus::Result<String>;
}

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

/// Until nobody sends requests any more, and until `stop`. Begins once the thread from `before` has ended. Returns
/// the one that ends last.
pub fn start(
    requests: Receiver<Request>,
    latest_search: Arc<AtomicU64>,
    news: Mailbox,
    stop: &Stop,
    before: Option<JoinHandle<()>>,
) -> JoinHandle<()> {
    let (klipper, expired) = (news.clone(), news.clone());
    let (stop_klipper, stop_expired) = (stop.clone(), stop.clone());
    thread::spawn(move || {
        if let Err(error) = block_on(stop_expired.unless(watch_expired(expired))).unwrap_or(Ok(())) {
            eprintln!("vstack-kde: removed copies stay in the list until the next login: {error}");
        }
    });
    thread::spawn(move || {
        if let Err(error) = block_on(stop_klipper.unless(watch_klipper(klipper))).unwrap_or(Ok(())) {
            eprintln!("vstack-kde: a restart of Plasma won't be noticed: {error}");
        }
    });
    thread::spawn(move || {
        // Two at once would write the same file.
        if let Some(before) = before {
            let _ = before.join();
        }
        if let Err(error) = sync(&requests, &latest_search, &news) {
            eprintln!("vstack-kde: no saved history: {error}");
            notify("The history can't be saved. Log out and back in to try again.");
        }
    })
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
            eprintln!("vstack-kde: {text}");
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
            eprintln!("vstack-kde: a link can't be opened: {error}");
            notify("That link could not be opened.");
        }
    });
}

async fn watch_expired(news: Mailbox) -> zbus::Result<()> {
    let bus = Connection::session().await?;
    let history = DaemonProxy::builder(&bus).destination(APP_ID).path(OBJECT_PATH).build().await?;
    let mut signals = history.receive_expired().await?;
    while let Some(signal) = signals.next().await {
        if let Ok(args) = signal.args() {
            news.send(News::Expired(args.ids));
        }
    }
    Ok(())
}

async fn watch_klipper(news: Mailbox) -> zbus::Result<()> {
    let bus = Connection::session().await?;
    let names = fdo::DBusProxy::new(&bus).await?;
    let mut changes = names.receive_name_owner_changed_with_args(&[(0, "org.kde.klipper")]).await?;
    while let Some(change) = changes.next().await {
        if change.args().is_ok_and(|args| args.old_owner.is_some()) {
            news.send(News::KlipperGone);
        }
    }
    Ok(())
}

/// An item with all its contents.
async fn load(history: &DaemonProxy<'_>, id: &str) -> zbus::Result<Option<(Item, Files)>> {
    let Some(item) = history.get(id).await?.pop() else { return Ok(None) };
    let large = if item.large.is_empty() { Vec::new() } else { history.open_large(id).await? };
    let files = large.into_iter().map(|(mime, file)| (mime, Arc::new(file_of(file))));
    Ok(Some((item, files.collect())))
}

fn file_of(file: OwnedFd) -> File {
    std::os::fd::OwnedFd::from(file).into()
}

/// For the thread that reads images, from the first one on.
static IMAGES: Mutex<Option<Connection>> = Mutex::new(None);

/// The daemon, for the thread that reads images.
async fn images() -> zbus::Result<DaemonProxy<'static>> {
    let known = lock(&IMAGES).clone();
    let bus = match known {
        Some(bus) => bus,
        None => {
            let bus = Connection::session().await?;
            lock(&IMAGES).insert(bus).clone()
        }
    };
    DaemonProxy::builder(&bus).destination(APP_ID).path(OBJECT_PATH).build().await
}

/// The small picture of an item, from the daemon. One from before that has none.
pub fn thumbnail(id: &str) -> Option<Vec<u8>> {
    block_on(async { images().await?.thumbnail(id).await }).ok().filter(|picture| !picture.is_empty())
}

/// The image of an item and its type, from the daemon.
pub fn image(id: &str) -> Option<(String, File)> {
    let opened = block_on(async { images().await?.open_large(id).await });
    let files =
        opened.inspect_err(|error| eprintln!("vstack-kde: an image can't be loaded: {error}")).ok()?;
    files.into_iter().find(|(mime, _)| large::is_image(mime)).map(|(mime, file)| (mime, file_of(file)))
}

fn sync(requests: &Receiver<Request>, latest_search: &AtomicU64, news: &Mailbox) -> zbus::Result<()> {
    let bus = block_on(Connection::session())?;
    let proxy = block_on(DaemonProxy::builder(&bus).destination(APP_ID).path(OBJECT_PATH).build())?;
    let queue = Queue::open(state::file("pending.json"));
    history::run(Daemon { bus: &bus, proxy }, queue, requests, latest_search, news);
    // The module is off, so nobody needs the daemon. D-Bus starts it again.
    *lock(&IMAGES) = None;
    let stopped = block_on(async {
        SystemdProxy::new(&bus).await?.stop_unit("vstack-daemon.service", "replace").await
    });
    if let Err(error) = stopped {
        eprintln!("vstack-kde: the daemon still runs: {error}");
    }
    Ok(())
}

struct Daemon<'a> {
    bus: &'a Connection,
    proxy: DaemonProxy<'a>,
}

fn ask<T>(answer: impl Future<Output = zbus::Result<T>>) -> Result<T> {
    block_on(answer).map_err(|error| {
        if matches!(&error, zbus::Error::FDO(error) if matches!(**error, fdo::Error::NotSupported(_))) {
            Trouble::Newer
        } else if is_refusal(&error) {
            Trouble::Refused(error.to_string())
        } else {
            Trouble::Away(error.to_string())
        }
    })
}

impl History for Daemon<'_> {
    fn apply(&self, change: &Change) -> Result<(bool, String)> {
        ask(apply(&self.proxy, change))
    }

    fn recent(&self, offset: u32, limit: u32) -> Result<Vec<Item>> {
        ask(self.proxy.recent(offset, limit))
    }

    fn pinned(&self, offset: u32, limit: u32) -> Result<Vec<Item>> {
        ask(self.proxy.pinned(offset, limit))
    }

    fn older(&self, id: &str, limit: u32) -> Result<Vec<Item>> {
        ask(self.proxy.older(id, limit))
    }

    fn find(&self, query: &str, tab: Tab, limit: u32) -> Result<Vec<(Match, String, u8)>> {
        ask(async {
            match self.proxy.find(query, tab.name(), limit).await {
                // It is from before that.
                Err(error) if is_unknown(&error) => {
                    let found = self.proxy.search(query, limit).await?;
                    Ok(found.into_iter().map(|found| (found, String::new(), u8::MAX)).collect())
                }
                found => found,
            }
        })
    }

    fn load(&self, id: &str) -> Result<Option<(Item, Files)>> {
        ask(load(&self.proxy, id))
    }

    fn origins(&self, ids: &[&str]) -> Result<Vec<Origin>> {
        ask(self.proxy.origins(ids))
    }

    fn secrets(&self) -> Result<Secrets> {
        ask(self.proxy.secrets())
    }

    fn limits(&self) -> Result<(Limits, (u32, u64), Hides)> {
        ask(async {
            let codes = match self.proxy.hide_codes().await {
                Err(error) if is_unknown(&error) => false, // it is from before that
                codes => codes?,
            };
            let hides = Hides { secrets: self.proxy.hide_secrets().await?, codes };
            Ok((self.proxy.limits().await?, self.proxy.usage().await?, hides))
        })
    }

    fn set_limits(&self, (items, days, megabytes): Limits) -> Result<()> {
        ask(self.proxy.set_limits(items, days, megabytes))
    }

    fn hide_secrets(&self, hide: bool) -> Result<()> {
        ask(self.proxy.set_hide_secrets(hide))
    }

    fn hide_codes(&self, hide: bool) -> Result<()> {
        ask(self.proxy.set_hide_codes(hide))
    }

    fn keep_thumbnail(&self, id: &str, picture: &[u8]) -> Result<()> {
        ask(self.proxy.keep_thumbnail(id, picture))
    }

    fn close(&self) -> Result<()> {
        ask(self.proxy.close())
    }

    fn damaged_file(&self) -> Result<String> {
        ask(self.proxy.damaged_file())
    }

    fn other_build(&self) -> Result<Option<String>> {
        let build = match block_on(self.proxy.build()) {
            // The first versions can't tell.
            Err(error) if is_unknown(&error) => String::new(),
            build => ask(async { build })?,
        };
        Ok(Some(build).filter(|build| build != BUILD))
    }

    fn restart(&self) -> std::result::Result<(), String> {
        let restart = async {
            let names = fdo::DBusProxy::new(self.bus).await?;
            let before = names.get_name_owner(APP_ID.try_into()?).await.ok();
            let systemd = SystemdProxy::new(self.bus).await?;
            systemd.reload().await?;
            systemd.restart_unit("vstack-daemon.service", "replace").await?;
            let start = Instant::now();
            while start.elapsed() < RESTART {
                thread::sleep(Duration::from_millis(50));
                let now = names.get_name_owner(APP_ID.try_into()?).await.ok();
                if now.is_some() && now != before {
                    break;
                }
            }
            Ok::<_, zbus::Error>(())
        };
        block_on(restart).map_err(|error| error.to_string())
    }

    fn restart_us(&self) -> std::result::Result<(), String> {
        let restart =
            async { SystemdProxy::new(self.bus).await?.restart_unit("vstack-kde.service", "replace").await };
        block_on(restart).map(drop).map_err(|error| error.to_string())
    }
}

/// Whether the daemon itself said no. Other errors mean that it isn't there.
fn is_refusal(error: &zbus::Error) -> bool {
    let zbus::Error::FDO(error) = error else { return false };
    matches!(**error, fdo::Error::Failed(_) | fdo::Error::InvalidArgs(_))
}

/// Whether the daemon doesn't know what it was asked for.
fn is_unknown(error: &zbus::Error) -> bool {
    use fdo::Error::{InvalidArgs, UnknownInterface, UnknownMethod, UnknownProperty};
    let zbus::Error::FDO(error) = error else { return false };
    matches!(**error, UnknownProperty(_) | UnknownMethod(_) | UnknownInterface(_) | InvalidArgs(_))
}

/// Returns whether an added item is pinned: an identical older one may have been. If that had large
/// contents, its id comes second.
async fn apply(history: &DaemonProxy<'_>, change: &Change) -> zbus::Result<(bool, String)> {
    match change {
        Change::Add(item, files) if files.is_empty() => {
            let pinned = history.add(&item.id, &item.text, item.pinned, &item.formats).await?;
            return Ok((pinned, String::new()));
        }
        Change::Add(item, files) => {
            let files: Vec<_> = files.iter().map(|(mime, file)| (mime.as_str(), Fd::from(&**file))).collect();
            return history.add_large(&item.id, &item.text, item.pinned, &item.formats, &files).await;
        }
        Change::Touch(id) => history.touch(id).await?,
        Change::Paste { id, at } => match history.pasted(id, *at).await {
            Err(error) if is_unknown(&error) => history.touch(id).await?,
            result => result?,
        },
        Change::App { id, app, source } => history.set_app(id, app, source).await?,
        Change::Lasting(Lasting::Secret { id, secret }) => history.set_secret(id, *secret).await?,
        Change::Lasting(Lasting::Remove { id }) => history.remove(id).await?,
        Change::Lasting(Lasting::Pin { id, pinned }) => history.set_pinned(id, *pinned).await?,
        Change::Lasting(Lasting::Clear { number }) => match history.clear_as(*number).await {
            Err(error) if is_unknown(&error) => history.clear().await?, // it, or the file, is from before that
            result => result?,
        },
        Change::Lasting(Lasting::Restore { id }) => history.restore(id).await?,
        Change::Lasting(Lasting::Unclear { number }) => match history.restore_clear(*number).await {
            Err(error) if is_unknown(&error) => history.restore_cleared().await?,
            result => result?,
        },
    }
    Ok((false, String::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_daemon_itself_refuses() {
        let error = |error| zbus::Error::FDO(Box::new(error));
        assert!(is_refusal(&error(fdo::Error::Failed("database: disk is full".into()))));
        assert!(!is_refusal(&error(fdo::Error::ServiceUnknown("not activatable".into()))));
        assert!(!is_refusal(&error(fdo::Error::NoReply("crashed".into()))));
        assert!(is_unknown(&error(fdo::Error::UnknownProperty("Build".into()))));
        assert!(!is_unknown(&error(fdo::Error::NoReply("crashed".into()))));
    }
}
