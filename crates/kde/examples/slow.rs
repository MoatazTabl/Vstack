//! Copies a text the way a slow app does, for tests: `slow 5 200 hello` hands it over in 5 parts, 200 ms
//! apart. With 0 parts it never answers. `secret` or `emptysecret` at the end also offers the mark of a
//! password manager, the second one without an answer. It ends once something else is copied, but hands
//! over what it began.

use std::fs::File;
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use smithay_client_toolkit::reexports::client::globals::{GlobalListContents, registry_queue_init};
use smithay_client_toolkit::reexports::client::protocol::wl_registry::{self, WlRegistry};
use smithay_client_toolkit::reexports::client::protocol::wl_seat::WlSeat;
use smithay_client_toolkit::reexports::client::{
    Connection, Dispatch, QueueHandle, delegate_noop, event_created_child,
};
use smithay_client_toolkit::reexports::protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1::{self, ExtDataControlDeviceV1},
    ext_data_control_manager_v1::ExtDataControlManagerV1,
    ext_data_control_offer_v1::ExtDataControlOfferV1,
    ext_data_control_source_v1::{self, ExtDataControlSourceV1},
};

const HINT: &str = "x-kde-passwordManagerHint";
static WRITING: AtomicUsize = AtomicUsize::new(0);

struct Slow {
    parts: usize,
    pause: Duration,
    text: String,
    hint: &'static [u8],
    replaced: bool,
}

impl Dispatch<WlRegistry, GlobalListContents> for Slow {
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
delegate_noop!(Slow: ignore WlSeat);
delegate_noop!(Slow: ignore ExtDataControlManagerV1);
delegate_noop!(Slow: ignore ExtDataControlOfferV1);

impl Dispatch<ExtDataControlDeviceV1, ()> for Slow {
    fn event(
        _: &mut Self,
        _: &ExtDataControlDeviceV1,
        _: ext_data_control_device_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
    event_created_child!(Slow, ExtDataControlDeviceV1, [0 => (ExtDataControlOfferV1, ())]);
}

impl Dispatch<ExtDataControlSourceV1, ()> for Slow {
    fn event(
        slow: &mut Self,
        _: &ExtDataControlSourceV1,
        event: ext_data_control_source_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_data_control_source_v1::Event::Send { mime_type, fd } => {
                let mut to = File::from(fd);
                if mime_type == HINT {
                    let _ = to.write_all(slow.hint);
                    return;
                }
                let (parts, pause, text) = (slow.parts, slow.pause, slow.text.clone());
                WRITING.fetch_add(1, Ordering::SeqCst);
                thread::spawn(move || {
                    if parts == 0 {
                        thread::sleep(Duration::from_secs(20));
                    }
                    for part in text.as_bytes().chunks(text.len().div_ceil(parts.max(1)).max(1)) {
                        thread::sleep(pause);
                        if to.write_all(part).is_err() {
                            break;
                        }
                    }
                    drop(to);
                    WRITING.fetch_sub(1, Ordering::SeqCst);
                });
            }
            ext_data_control_source_v1::Event::Cancelled => slow.replaced = true,
            _ => {}
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let [parts, pause, text, rest @ ..] = &words[..] else { return Err("parts, pause and text".into()) };
    let mark = rest.first().map(String::as_str);
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Slow>(&conn)?;
    let qh = queue.handle();
    let manager: ExtDataControlManagerV1 = globals.bind(&qh, 1..=1, ())?;
    let seat: WlSeat = globals.bind(&qh, 1..=1, ())?;
    let device = manager.get_data_device(&seat, &qh, ());
    let source = manager.create_data_source(&qh, ());
    source.offer("text/plain;charset=utf-8".into());
    if mark.is_some() {
        source.offer(HINT.into());
    }
    device.set_selection(Some(&source));
    let mut slow = Slow {
        parts: parts.parse()?,
        pause: Duration::from_millis(pause.parse()?),
        text: text.clone(),
        hint: if mark == Some("secret") { b"secret" } else { b"" },
        replaced: false,
    };
    while !slow.replaced {
        queue.blocking_dispatch(&mut slow)?;
    }
    while WRITING.load(Ordering::SeqCst) > 0 {
        thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}
