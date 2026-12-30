//! Our extension of GNOME Shell. It does what GNOME allows no other program: see every copy, know which window has the
//! focus and where the mouse is, open the popup with a shortcut, and press the paste keys. See `extension/extension.js`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::{CStr, CString, c_char, c_double, c_int};
use std::io::{self, Read};
use std::os::fd::AsFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use vstack_app::tr;

use futures_util::StreamExt;
use futures_util::stream::select;
use rustix::fs::{OFlags, fcntl_setfl};
use vstack_app::copy::{self, Copied, Origin};
use vstack_app::pause::{Left, Pause};
use vstack_app::{Mailbox, News, Order, Picked, lock};
use vstack_linux::apps;
use vstack_linux::offer::{Patient, capture, formats};
use vstack_linux::session::notify;
use vstack_linux::stop::Stop;
use zbus::{Connection, Fd, block_on, fdo, proxy};

use crate::offers::Offers;
use crate::shortcut;

pub const NAME: &str = "io.github.MoatazTabl.Vstack.Shell";
/// GNOME may have to start Xwayland first.
const ARRIVAL: Duration = Duration::from_secs(3);

type Area = (i32, i32, i32, i32, i32, i32);

/// Its signals are read in `State::hear`.
#[proxy(
    interface = "io.github.MoatazTabl.Vstack.Shell1",
    default_service = "io.github.MoatazTabl.Vstack.Shell",
    default_path = "/io/github/MoatazTabl/Vstack/Shell"
)]
pub trait Shell {
    /// Take the shortcut, and tell about copies from now on, until we are gone. The number is for `show_pause`. Returns
    /// whether the user turned animations off, and whether windows are light.
    fn attach(&self, pause: i32) -> zbus::Result<(bool, bool)>;
    fn detach(&self) -> zbus::Result<()>;
    /// For the icon in the top bar: how many seconds are left, 0 if it lasts until the user resumes, below 0 if copies
    /// are saved.
    fn show_pause(&self, pause: i32) -> zbus::Result<()>;
    /// Write what is on the clipboard into a pipe. Nothing if there is something else by now.
    fn read(&self, number: u32, mime: &str, to: Fd<'_>) -> zbus::Result<()>;
    /// Put a text on the clipboard, for a GNOME without Xwayland.
    fn offer_text(&self, text: &str) -> zbus::Result<()>;
    /// The screen with the mouse, and the place on that.
    fn pointer(&self) -> zbus::Result<(String, f64, f64)>;
    /// Whether a window fills the screen with the mouse, such as a game or a video.
    fn covered(&self) -> zbus::Result<bool>;
    /// The texts of the icon in the top bar in another language, by those in English.
    fn show_words(&self, words: HashMap<&str, &str>) -> zbus::Result<()>;
    /// Whether it can blur what is behind our windows.
    fn can_blur(&self) -> zbus::Result<bool>;
    /// Blur what is behind these parts of the window with this title: x, y, width, height, the radius of the corners,
    /// and how far the edge bends it.
    /// The popup has no title here.
    fn blur(&self, title: &str, areas: &[Area]) -> zbus::Result<()>;
    /// Listen for the shortcut of the shelf.
    fn watch_shelf(&self, keys: bool) -> zbus::Result<()>;
    /// Give the focus back to the window from before the popup.
    fn restore(&self) -> zbus::Result<()>;
    /// The same, and then press the paste keys. Returns whether that worked.
    fn paste(&self) -> zbus::Result<bool>;
    /// Handle Ctrl+V for just this offer, or release it with zero.
    fn watch_paste(&self, number: u64) -> zbus::Result<()>;
    /// The ids of the apps that have a window.
    fn running(&self) -> zbus::Result<Vec<String>>;
    /// Lets a program come to the front.
    fn token(&self) -> zbus::Result<String>;
    /// The next keys: what the key gives, its place, and what is held. All 0 if the user gave up.
    fn record(&self) -> zbus::Result<(u32, u32, u32)>;
    fn stop_recording(&self) -> zbus::Result<()>;
    fn shortcut(&self) -> zbus::Result<String>;
    /// Returns "changed", "taken" with the apps and actions that have it, or "failed".
    fn set_shortcut(&self, keys: &str, force: bool) -> zbus::Result<(String, Vec<(String, String)>)>;
}

// See ui/gnome.cpp.
unsafe extern "C" {
    fn vstack_gnome_connect(ask: Option<unsafe extern "C" fn(*const c_char)>);
    fn vstack_gnome_blurs(blurs: bool);
    fn vstack_gnome_mouse(screen: *const c_char, x: c_double, y: c_double);
    fn vstack_gnome_token(token: *const c_char);
    fn vstack_gnome_recorded(key: c_int);
}

/// What the user chose in GNOME's settings.
#[derive(Default)]
pub struct Looks {
    pub is_known: AtomicBool,
    pub calm: AtomicBool,
    pub light: AtomicBool,
}

impl Looks {
    fn set(&self, calm: bool, light: bool) {
        self.calm.store(calm, Ordering::Relaxed);
        self.light.store(light, Ordering::Relaxed);
        self.is_known.store(true, Ordering::Relaxed);
    }
}

/// The clipboard, while its module is on.
pub struct Clipboard {
    pub orders: Sender<Order>,
    pub stop: Stop,
    pub listener: JoinHandle<()>,
}

struct State {
    news: Mailbox,
    pause: Arc<Mutex<Pause>>,
    looks: Arc<Looks>,
    /// What the windows of the apps say whose copies are never saved.
    excluded: Mutex<HashSet<String>>,
    offers: Offers,
    /// The latest offer is on the clipboard.
    arrived: Sender<()>,
}

/// `before` listened for the last one, and has to say goodbye first.
pub fn start(
    pause: Arc<Mutex<Pause>>,
    looks: Arc<Looks>,
    excluded: &[String],
    news: Mailbox,
    before: Option<JoinHandle<()>>,
) -> Clipboard {
    let (orders, ordered) = mpsc::channel();
    let (arrived, arrivals) = mpsc::channel();
    let stop = Stop::default();
    let state = Arc::new(State {
        offers: Offers::new(news.clone()),
        excluded: Mutex::new(apps::windows_of(excluded)),
        news,
        pause,
        looks,
        arrived,
    });
    let (listening, stopped) = (state.clone(), stop.clone());
    let listener = thread::spawn(move || {
        if let Some(before) = before {
            let _ = before.join();
        }
        if let Err(error) = block_on(stopped.unless(listen(&listening))).unwrap_or(Ok(())) {
            eprintln!("vstack: the connection to GNOME ended: {error}");
            std::process::exit(1); // systemd starts it again
        }
        disconnect();
        let _ = block_on(async { shell().await?.detach().await });
    });
    thread::spawn(move || {
        while let Ok(order) = ordered.recv() {
            state.follow(order, &arrivals);
        }
    });
    Clipboard { orders, stop, listener }
}

/// Whether to listen for the shelf's shortcut. The extension forgets it, like the rest.
static SHELF: Mutex<bool> = Mutex::new(false);

/// The extension only does that while the clipboard is on, which is when it is attached.
pub fn watch_shelf(keys: bool) {
    *lock(&SHELF) = keys;
    thread::spawn(move || block_on(async { shell().await?.watch_shelf(keys).await }));
}

/// The connection that has our name, by which the extension knows us. All threads share it, and none blocks another:
/// zbus reads on a thread of its own.
static BUS: OnceLock<Connection> = OnceLock::new();

/// Before anything else here.
pub fn use_bus(bus: Connection) {
    let _ = BUS.set(bus);
}

fn bus() -> zbus::Result<&'static Connection> {
    BUS.get().ok_or_else(|| zbus::Error::Failure("not connected yet".into()))
}

/// The extension.
pub async fn shell() -> zbus::Result<ShellProxy<'static>> {
    ShellProxy::new(bus()?).await
}

/// Whether GNOME runs our extension.
pub fn is_there() -> bool {
    block_on(async {
        fdo::DBusProxy::new(bus()?).await?.name_has_owner(NAME.try_into()?).await.map_err(zbus::Error::from)
    })
    .unwrap_or(false)
}

pub fn seconds(pause: &Mutex<Pause>) -> i32 {
    match lock(pause).left() {
        None => -1,
        Some(Left::UntilResumed) => 0,
        Some(Left::Time(left)) => left.as_secs().max(1) as i32,
    }
}

fn connect() {
    // SAFETY: `ask` can be called for as long as the program runs.
    unsafe { vstack_gnome_connect(Some(ask)) }
}

fn disconnect() {
    // SAFETY: that is allowed.
    unsafe { vstack_gnome_connect(None) }
}

/// Something that only the extension knows. Qt doesn't wait for the answer.
unsafe extern "C" fn ask(what: *const c_char) {
    // SAFETY: Qt gives us a text.
    let what = unsafe { CStr::from_ptr(what) }.to_bytes().to_vec();
    if let Some(order) = what.strip_prefix(b"blur\n") {
        return blur(&String::from_utf8_lossy(order));
    }
    thread::spawn(move || {
        block_on(async {
            match what.as_slice() {
                b"token" => {
                    let token = async { shell().await?.token().await }.await.unwrap_or_default();
                    let token = CString::new(token).unwrap_or_default();
                    // SAFETY: it copies the text.
                    unsafe { vstack_gnome_token(token.as_ptr()) }
                }
                b"record" => {
                    let keys = async { shell().await?.record().await }.await.unwrap_or_default();
                    // SAFETY: only a number.
                    unsafe { vstack_gnome_recorded(shortcut::qt_key(keys).unwrap_or(0)) }
                }
                _ => {
                    let _ = async { shell().await?.stop_recording().await }.await;
                }
            }
        });
    });
}

/// What to blur, by the title of the window. The extension forgets it whenever GNOME turns that off.
static AREAS: Mutex<BTreeMap<String, Vec<Area>>> = Mutex::new(BTreeMap::new());

/// Tell the extension, one after the other: the popup may close again right after it opened.
fn blur(order: &str) {
    static CHANGED: OnceLock<Sender<String>> = OnceLock::new();
    let mut lines = order.split('\n');
    let title = lines.next().unwrap_or_default().to_owned();
    lock(&AREAS).insert(title.clone(), lines.filter_map(area).collect());
    let changed = CHANGED.get_or_init(|| {
        let (changed, changes) = mpsc::channel::<String>();
        thread::spawn(move || {
            while let Ok(title) = changes.recv() {
                let areas = lock(&AREAS).get(&title).cloned().unwrap_or_default();
                let _ = block_on(async { shell().await?.blur(&title, &areas).await });
            }
        });
        changed
    });
    let _ = changed.send(title);
}

fn area(line: &str) -> Option<Area> {
    let mut values = line.split(',').map(|value| value.parse().ok());
    let mut next = || values.next().flatten();
    Some((next()?, next()?, next()?, next()?, next()?, next()?))
}

/// The extension is new, or on again.
async fn start_blur(shell: &ShellProxy<'_>) {
    // The one from before an update can't do that.
    let blurs = shell.can_blur().await.unwrap_or_default();
    if blurs {
        let all = lock(&AREAS).clone();
        for (title, areas) in all {
            let _ = shell.blur(&title, &areas).await;
        }
    }
    // SAFETY: only a value.
    unsafe { vstack_gnome_blurs(blurs) }
}

fn set_mouse(screen: &str, x: f64, y: f64) {
    let Ok(screen) = CString::new(screen) else { return };
    // SAFETY: it copies the text.
    unsafe { vstack_gnome_mouse(screen.as_ptr(), x, y) }
}

/// Have the icon in the top bar in the language of the user.
pub async fn show_words(shell: &ShellProxy<'_>) -> zbus::Result<()> {
    let words = [
        tr!("Open Vstack"),
        tr!("Open Toolbelt"),
        tr!("Open shelf"),
        tr!("Pause for 10 minutes"),
        tr!("Keep paused"),
        tr!("Resume"),
        tr!("Clear all"),
        tr!("Delete everything that isn't pinned"),
        tr!("Settings…"),
        tr!("Paused, not saving copies"),
    ];
    let english = [
        "Open Vstack",
        "Open Toolbelt",
        "Open shelf",
        "Pause for 10 minutes",
        "Keep paused",
        "Resume",
        "Clear all",
        "Delete everything that isn't pinned",
        "Settings…",
        "Paused, not saving copies",
    ];
    shell.show_words(english.into_iter().zip(words).collect()).await
}

/// Tell where the mouse is.
pub fn find_pointer(news: Mailbox) {
    thread::spawn(move || {
        let ask = async {
            let shell = shell().await?;
            // The extension from before an update doesn't know that. It stays until the next login.
            let is_covered = shell.covered().await.unwrap_or_default();
            shell.pointer().await.map(|place| (place, is_covered))
        };
        if let Ok(((screen, x, y), is_covered)) = block_on(ask) {
            set_mouse(&screen, x, y);
            news.send(News::Pointer(x, y, is_covered)); // the interface asks for the place on the whole desktop
        }
    });
}

/// Until the end. The extension comes and goes: GNOME turns it off while the screen is locked.
async fn listen(state: &Arc<State>) -> zbus::Result<()> {
    enum Heard {
        Owner(bool),
        Signal(zbus::Message),
    }
    let shell = shell().await?;
    let names = fdo::DBusProxy::new(shell.inner().connection()).await?;
    let owners = names.receive_name_owner_changed_with_args(&[(0, NAME)]).await?;
    let owners = owners.filter_map(|change| async move {
        change.args().ok().map(|change| Heard::Owner(change.new_owner.is_some()))
    });
    let signals = shell.inner().receive_all_signals().await?.map(Heard::Signal);
    let mut heard = select(Box::pin(owners), Box::pin(signals));
    if names.name_has_owner(NAME.try_into()?).await? {
        state.attach(&shell).await;
    }
    while let Some(heard) = heard.next().await {
        match heard {
            Heard::Owner(true) => state.attach(&shell).await,
            Heard::Owner(false) => disconnect(),
            Heard::Signal(message) => state.hear(&message),
        }
    }
    Ok(())
}

impl State {
    async fn attach(&self, shell: &ShellProxy<'_>) {
        match shell.attach(seconds(&self.pause)).await {
            Ok((calm, light)) => {
                self.looks.set(calm, light);
                start_blur(shell).await;
                connect();
                let _ = show_words(shell).await;
                let keys = *lock(&SHELF);
                // The extension from before an update doesn't know that. It stays until the next login.
                let _ = shell.watch_shelf(keys).await;
                self.news.send(News::Shortcut(shortcut::current(shell).await));
            }
            Err(error) => eprintln!("vstack: the extension doesn't answer: {error}"),
        }
    }

    fn hear(self: &Arc<Self>, message: &zbus::Message) {
        let header = message.header();
        let Some(member) = header.member() else { return };
        let body = message.body();
        match member.as_str() {
            "Pressed" => {
                if let Ok((screen, x, y)) = body.deserialize::<(&str, f64, f64)>() {
                    set_mouse(screen, x, y);
                    vstack_app::pressed(&self.news);
                }
            }
            "Copied" => {
                if let Ok((number, mimes, app, ids)) =
                    body.deserialize::<(u32, Vec<String>, String, Vec<String>)>()
                {
                    self.copied(number, mimes, app, &ids);
                }
            }
            "Offered" => {
                let _ = self.arrived.send(());
            }
            "OrderedPaste" => {
                // The extension from before an update doesn't tell the time. It stays until the next login.
                let told = body.deserialize::<(u64, bool, i64)>();
                let told =
                    told.or_else(|_| body.deserialize().map(|(number, pasted)| (number, pasted, i64::MAX)));
                if let Ok((number, pasted, since)) = told {
                    if pasted {
                        self.offers.pasting(number, since);
                    } else {
                        self.news.send(News::Replaced(number));
                    }
                }
            }
            "Picked" => {
                if let Ok((what, token)) = body.deserialize::<(&str, String)>() {
                    let picked = match what {
                        "pause" => Picked::Pause,
                        "keep" => Picked::Keep,
                        "resume" => Picked::Resume,
                        "clear" => Picked::Clear,
                        "settings" => Picked::Settings,
                        "shelf" => Picked::Shelf,
                        _ => Picked::Home,
                    };
                    let news = self.news.clone();
                    // A thread, to ask where the mouse is first: the shelf opens on that screen.
                    thread::spawn(move || {
                        let pointer = async { shell().await?.pointer().await };
                        if matches!(picked, Picked::Shelf)
                            && let Ok((screen, x, y)) = block_on(pointer)
                        {
                            set_mouse(&screen, x, y);
                        }
                        news.send(News::Tray(picked, token));
                    });
                }
            }
            "Looks" => {
                if let Ok((calm, light)) = body.deserialize::<(bool, bool)>() {
                    self.looks.set(calm, light);
                }
            }
            _ => {}
        }
    }

    fn copied(self: &Arc<Self>, number: u32, mimes: Vec<String>, name: String, ids: &[String]) {
        let is_excluded = ids.iter().any(|id| lock(&self.excluded).contains(&id.to_lowercase()));
        if is_excluded || lock(&self.pause).left().is_some() {
            return;
        }
        let mut app = Origin { name, id: ids.join(" ") };
        let news = self.news.clone();
        // A thread, because the other app decides how long this takes.
        thread::spawn(move || match capture(&Asked { number, mimes }, &mut app) {
            Ok(Some((item, files))) => {
                news.send(News::Copied(Copied { number: number.into(), item, files, app }));
            }
            Ok(None) => {}
            Err(error) => eprintln!("vstack: could not read a copy: {error}"),
        });
    }

    fn follow(&self, order: Order, arrivals: &Receiver<()>) {
        while arrivals.try_recv().is_ok() {} // of earlier offers
        match order {
            Order::Offer(item, files, plain, secret) => {
                let offered = formats(&item, &files, plain, secret);
                if let Err(error) = self.offers.offer(&offered, None) {
                    eprintln!("vstack: only the text can be pasted, without Xwayland: {error}");
                    let text = item.text.clone();
                    if let Err(error) = block_on(async { shell().await?.offer_text(&text).await }) {
                        eprintln!("vstack: nothing can be offered: {error}");
                    }
                }
                Self::wait(arrivals);
            }
            Order::OfferNext(item, files, number) => {
                let offered = formats(&item, &files, false, true);
                if let Err(error) = self.offers.offer(&offered, Some(number)) {
                    eprintln!("vstack: pasting in order needs Xwayland: {error}");
                    notify(tr!("Pasting in order did not work. You can still paste copies one by one."));
                    return self.news.send(News::Replaced(number));
                }
                Self::wait(arrivals);
                if let Err(error) = block_on(async { shell().await?.watch_paste(number).await }) {
                    eprintln!("vstack: couldn't watch for Ctrl+V: {error}");
                    notify(tr!("Pasting in order did not work. You can still paste copies one by one."));
                    self.news.send(News::Replaced(number));
                }
            }
            Order::StopOrder => {
                let _ = block_on(async { shell().await?.watch_paste(0).await });
            }
            Order::Exclude(ids) => *lock(&self.excluded) = apps::windows_of(&ids),
            Order::Running => {
                let running = block_on(async { shell().await?.running().await });
                self.news.send(News::Running(running.unwrap_or_default()));
            }
            Order::Restore => {
                let _ = block_on(async { shell().await?.restore().await });
            }
            Order::Paste => {
                if !block_on(async { shell().await?.paste().await }).unwrap_or(false) {
                    self.news.send(News::NotPasted);
                }
            }
            // The extension knows that by itself, and GNOME puts nothing back.
            Order::Remember | Order::ExpectPutBack => {}
        }
    }

    /// Until GNOME has the offer. What comes next, such as a paste, needs it.
    fn wait(arrivals: &Receiver<()>) {
        if arrivals.recv_timeout(ARRIVAL) == Err(RecvTimeoutError::Timeout) {
            eprintln!("vstack: GNOME didn't take the copy");
        }
    }
}

/// A copy that the extension saw.
struct Asked {
    number: u32,
    mimes: Vec<String>,
}

impl copy::Offer for Asked {
    fn mimes(&self) -> Vec<String> {
        self.mimes.clone()
    }

    fn open(&self, mime: &str) -> io::Result<impl Read> {
        let (pipe, writer) = io::pipe()?;
        // GNOME must never wait for us.
        fcntl_setfl(&writer, OFlags::NONBLOCK)?;
        block_on(async { shell().await?.read(self.number, mime, Fd::from(writer.as_fd())).await })
            .map_err(io::Error::other)?;
        Ok(Patient::new(pipe))
    }
}
