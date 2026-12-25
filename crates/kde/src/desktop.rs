//! What only a Wayland client can do: watch the clipboard, fill it, and press the paste keys. It has a
//! connection and a thread of its own, next to those of Qt.

use std::collections::HashSet;
use std::error::Error;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use smithay_client_toolkit::delegate_dispatch2;
use smithay_client_toolkit::dispatch2::Dispatch2;
use smithay_client_toolkit::reexports::calloop::channel::{self, Event, Sender};
use smithay_client_toolkit::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay_client_toolkit::reexports::calloop::{EventLoop, LoopHandle};
use smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::reexports::client::globals::{GlobalListContents, registry_queue_init};
use smithay_client_toolkit::reexports::client::protocol::wl_registry::{self, WlRegistry};
use smithay_client_toolkit::reexports::client::protocol::wl_seat::WlSeat;
use smithay_client_toolkit::reexports::client::{Connection, Dispatch, Proxy, QueueHandle};
use vstack_ipc::Item;

use crate::Mailbox;
use crate::bus::News;
use crate::clipboard::Clipboard;
use crate::large::Files;
use crate::paste::{Paster, Step};
use crate::pause::Pause;

/// The popup is gone by then, for KDE too.
const CLOSE_DELAY: Duration = Duration::from_millis(10);
/// How often to look whether the app has the focus again.
const LOOK: Duration = Duration::from_millis(10);

pub enum Order {
    /// Put this on the clipboard, or only its text. The last one is whether it is secret.
    Offer(Item, Files, bool, bool),
    /// Put this on the clipboard, and tell when the offer with this number was pasted.
    OfferNext(Item, Files, u64),
    /// Remember which window has the focus, before the popup takes it.
    Remember,
    /// Give it back.
    Restore,
    /// Press the paste keys once the window with the remembered focus has it again.
    Paste,
    /// KDE's own clipboard went away.
    ExpectPutBack,
    /// Don't save copies from the apps with these ids.
    Exclude(HashSet<String>),
    /// Tell which apps have a window.
    Running,
}

pub struct Desktop {
    pub clipboard: Clipboard,
    pub paster: Paster,
    pub pause: Arc<Mutex<Pause>>,
    /// The ids of the apps whose copies are never saved.
    pub excluded: HashSet<String>,
    news: Mailbox,
}

/// Returns once it is ready, or tells why it isn't.
pub fn start(
    pause: Arc<Mutex<Pause>>,
    excluded: HashSet<String>,
    news: Mailbox,
) -> Result<Sender<Order>, String> {
    let (started, starts) = mpsc::channel();
    thread::spawn(move || {
        let ready = started.clone();
        if let Err(error) = run(pause, excluded, news, &ready)
            && started.send(Err(error.to_string())).is_err()
        {
            eprintln!("vstack-kde: the connection to KDE ended: {error}");
            std::process::exit(1); // systemd starts it again
        }
    });
    starts.recv().map_err(|error| error.to_string())?
}

fn run(
    pause: Arc<Mutex<Pause>>,
    excluded: HashSet<String>,
    news: Mailbox,
    ready: &mpsc::Sender<Result<Sender<Order>, String>>,
) -> Result<(), Box<dyn Error>> {
    let conn = Connection::connect_to_env()?;
    let (globals, queue) = registry_queue_init(&conn)?;
    let qh = queue.handle();
    let mut events: EventLoop<Desktop> = EventLoop::try_new()?;
    WaylandSource::new(conn, queue).insert(events.handle())?;
    let (copies, copied) = channel::channel();
    let mut clipboard = Clipboard::new(&globals, &qh, copies)?;
    let seat: WlSeat = globals.bind(&qh, 1..=1, Quiet)?;
    clipboard.watch(&seat, &qh);
    let mut desktop = Desktop { clipboard, paster: Paster::new(&globals, &qh), pause, excluded, news };
    events.handle().insert_source(copied, |event, (), desktop| {
        if let Event::Msg(copied) = event {
            desktop.news.send(News::Copied(copied));
        }
    })?;
    let (orders, ordered) = channel::channel();
    let handle = events.handle();
    events.handle().insert_source(ordered, move |event, (), desktop| {
        if let Event::Msg(order) = event {
            desktop.follow(order, &qh, &handle);
        }
    })?;
    ready.send(Ok(orders))?;
    events.run(None, &mut desktop, |_| {})?;
    Ok(())
}

impl Desktop {
    fn follow(&mut self, order: Order, qh: &QueueHandle<Self>, events: &LoopHandle<'static, Self>) {
        match order {
            Order::Offer(item, files, plain, secret) => {
                self.clipboard.offer(&item, &files, plain, secret, qh);
            }
            Order::OfferNext(item, files, number) => {
                self.clipboard.offer_next(&item, &files, number, self.news.clone(), qh);
            }
            Order::ExpectPutBack => self.clipboard.expect_put_back(),
            Order::Exclude(apps) => self.excluded = apps,
            Order::Running => self.news.send(News::Running(self.paster.running())),
            Order::Remember => self.paster.remember(),
            Order::Restore => {
                let _ = events.insert_source(Timer::from_duration(CLOSE_DELAY), |_, (), desktop| {
                    desktop.paster.restore();
                    TimeoutAction::Drop
                });
            }
            Order::Paste => {
                self.paster.wait();
                let _ = events.insert_source(Timer::from_duration(LOOK), |_, (), desktop| {
                    match desktop.paster.step(Instant::now()) {
                        Step::Wait => return TimeoutAction::ToDuration(LOOK),
                        Step::Press => desktop.paster.press(),
                        Step::GiveUp => desktop.news.send(News::NotPasted),
                    }
                    TimeoutAction::Drop
                });
            }
        }
    }
}

/// For objects whose events don't matter here.
pub struct Quiet;

impl<I: Proxy> Dispatch2<I, Desktop> for Quiet {
    fn event(&self, _: &mut Desktop, _: &I, _: I::Event, _: &Connection, _: &QueueHandle<Desktop>) {}
}

impl Dispatch<WlRegistry, GlobalListContents> for Desktop {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_dispatch2!(Desktop);
