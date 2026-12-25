//! Asks KDE where the mouse is. Wayland only tells that to the window below it, but KWin runs small
//! scripts that may know.

use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::{env, path::PathBuf};

use zbus::{Connection, interface, proxy};

use vstack_app::{Mailbox, News};

use crate::state;

const PATH: &str = "/io/github/MoatazTabl/Vstack/Pointer";
const NAME: &str = "vstack-pointer";

#[proxy(interface = "org.kde.kwin.Scripting", default_service = "org.kde.KWin", default_path = "/Scripting")]
trait Scripting {
    #[zbus(name = "loadScript")]
    fn load(&self, file: &str, name: &str) -> zbus::Result<i32>;
    #[zbus(name = "unloadScript")]
    fn unload(&self, name: &str) -> zbus::Result<bool>;
}

#[proxy(interface = "org.kde.kwin.Script", default_service = "org.kde.KWin")]
trait Script {
    #[zbus(name = "run")]
    fn run(&self) -> zbus::Result<()>;
}

struct Pointer(Mailbox);

#[interface(name = "io.github.MoatazTabl.Vstack.Pointer1")]
impl Pointer {
    /// Called by our script, with a place on the whole desktop.
    fn at(&self, place: &str) {
        if let Some((x, y)) = parse(place) {
            self.0.send(News::Pointer(x, y));
        }
    }
}

fn parse(place: &str) -> Option<(f64, f64)> {
    let (x, y) = place.split_once(',')?;
    let (x, y): (f64, f64) = (x.parse().ok()?, y.parse().ok()?);
    (x.is_finite() && y.is_finite()).then_some((x, y))
}

/// Send something to get a `News::Pointer`.
pub fn start(news: Mailbox) -> Sender<()> {
    let (ask, asked) = mpsc::channel();
    thread::spawn(move || {
        if let Err(error) = zbus::block_on(answer(asked, news)) {
            eprintln!("vstack-kde: copies are saved without a sign: {error}");
        }
    });
    ask
}

async fn answer(asked: Receiver<()>, news: Mailbox) -> Result<(), Box<dyn std::error::Error>> {
    let bus = Connection::session().await?;
    bus.object_server().at(PATH, Pointer(news)).await?;
    let me = bus.unique_name().ok_or("no name on the session bus")?;
    let folder = env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).ok_or("no XDG_RUNTIME_DIR")?;
    let file = folder.join("vstack/pointer.js");
    let script = format!(
        "callDBus(\"{me}\", \"{PATH}\", \"io.github.MoatazTabl.Vstack.Pointer1\", \"At\", \
         workspace.cursorPos.x + \",\" + workspace.cursorPos.y);\n"
    );
    state::write(&file, &script)?;
    let file = file.to_str().ok_or("XDG_RUNTIME_DIR is not text")?;
    let scripting = ScriptingProxy::new(&bus).await?;
    while asked.recv().is_ok() {
        while asked.try_recv().is_ok() {} // one answer is enough for all of them
        if let Err(error) = ask(&bus, &scripting, file).await {
            eprintln!("vstack-kde: KDE doesn't tell where the mouse is: {error}");
        }
    }
    Ok(())
}

async fn ask(bus: &Connection, scripting: &ScriptingProxy<'_>, file: &str) -> zbus::Result<()> {
    scripting.unload(NAME).await?; // left behind if we were stopped in between
    let id = scripting.load(file, NAME).await?;
    let script = ScriptProxy::builder(bus).path(format!("/Scripting/Script{id}")).build().await?;
    let done = script.run().await;
    scripting.unload(NAME).await?;
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_places_are_accepted() {
        assert_eq!(parse("1700,333.5"), Some((1700.0, 333.5)));
        assert_eq!((parse("1700"), parse("NaN,1"), parse("a,b")), (None, None, None));
    }
}
