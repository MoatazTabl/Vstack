//! Moves the mouse and presses keys, for tests: `press move 100,200 key 125+42+47 click wait 300`.

use smithay_client_toolkit::reexports::client::globals::{GlobalListContents, registry_queue_init};
use smithay_client_toolkit::reexports::client::protocol::wl_registry::{self, WlRegistry};
use smithay_client_toolkit::reexports::client::{Connection, Dispatch, QueueHandle, delegate_noop};
use wayland_protocols_plasma::fake_input::client::org_kde_kwin_fake_input::OrgKdeKwinFakeInput;

const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;

struct Press;

impl Dispatch<WlRegistry, GlobalListContents> for Press {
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
delegate_noop!(Press: ignore OrgKdeKwinFakeInput);

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Press>(&conn)?;
    let input: OrgKdeKwinFakeInput = globals.bind(&queue.handle(), 4..=5, ())?;
    input.authenticate("press".into(), "test".into());
    let mut words = std::env::args().skip(1);
    while let Some(word) = words.next() {
        let mut value = || words.next().ok_or("a value is missing");
        match word.as_str() {
            "move" => {
                let place = value()?;
                let (x, y) = place.split_once(',').ok_or("not x,y")?;
                input.pointer_motion_absolute(x.parse()?, y.parse()?);
            }
            "click" => [1, 0].iter().for_each(|&state| input.button(BTN_LEFT, state)),
            "hold" => input.button(BTN_LEFT, 1),
            "release" => input.button(BTN_LEFT, 0),
            "menu" => [1, 0].iter().for_each(|&state| input.button(BTN_RIGHT, state)),
            "scroll" => input.axis(0, value()?.parse()?),
            "wait" => {
                queue.roundtrip(&mut Press)?;
                std::thread::sleep(std::time::Duration::from_millis(value()?.parse()?));
            }
            "key" => {
                let keys = value()?.split('+').map(str::parse).collect::<Result<Vec<u32>, _>>()?;
                keys.iter().for_each(|&key| input.keyboard_key(key, 1));
                keys.iter().rev().for_each(|&key| input.keyboard_key(key, 0));
            }
            "down" => input.keyboard_key(value()?.parse()?, 1),
            "up" => input.keyboard_key(value()?.parse()?, 0),
            _ => return Err(format!("unknown: {word}").into()),
        }
    }
    queue.roundtrip(&mut Press)?;
    Ok(())
}
