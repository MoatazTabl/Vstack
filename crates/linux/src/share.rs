//! Starts `vstack-net share`, which systemd does because this program may not use the network. Both talk through a
//! socket in the folder of the session, where nobody else can connect.

use std::io;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use vstack_app::share::{self, Link};
use zbus::{Connection, block_on};

use crate::session::SystemdProxy;
use crate::speed::has_no_systemd;

const PATIENCE: Duration = Duration::from_secs(10);

pub fn start() -> Result<Link, String> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let folder = std::env::var_os("XDG_RUNTIME_DIR").ok_or("there is no folder for this session")?;
    // Another name each time, so that one that just ends is never in the way of the next.
    let instance = format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
    // See the file of the service.
    let path = Path::new(&folder).join(format!("vstack-share-{instance}"));
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path).map_err(|error| error.to_string())?;
    let result = match block_on(start_unit(&format!("vstack-share@{instance}.service"))) {
        Ok(()) => accept(&listener).and_then(link).map_err(|error| error.to_string()),
        // A session without systemd has no such limits either.
        Err(error) if has_no_systemd(&error) => share::run().map_err(|error| error.to_string()),
        Err(error) => Err(error.to_string()),
    };
    let _ = std::fs::remove_file(&path);
    result
}

async fn start_unit(name: &str) -> zbus::Result<()> {
    SystemdProxy::new(&Connection::session().await?).await?.start_unit(name, "replace").await.map(drop)
}

/// If it can't start, nobody ever connects.
fn accept(listener: &UnixListener) -> io::Result<UnixStream> {
    let patience = Timespec { tv_sec: PATIENCE.as_secs() as i64, tv_nsec: 0 };
    if poll(&mut [PollFd::new(listener, PollFlags::IN)], Some(&patience))? == 0 {
        return Err(io::ErrorKind::TimedOut.into());
    }
    listener.accept().map(|(socket, _)| socket)
}

fn link(socket: UnixStream) -> io::Result<Link> {
    let (from, end) = (socket.try_clone()?, socket.try_clone()?);
    // What reads still has it, so it has to be told.
    let close = move || drop(end.shutdown(std::net::Shutdown::Write));
    Ok(Link { from: Box::new(from), to: Box::new(socket), close: Box::new(close) })
}
