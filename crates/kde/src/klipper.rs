//! KDE's own clipboard history. It puts its latest copy back when Plasma starts again.

use std::thread;

use futures_util::StreamExt;
use zbus::{Connection, block_on, fdo};

use vstack_app::{Mailbox, News};
use vstack_linux::stop::Stop;

/// Tell whenever it went away, until `stop`.
pub fn watch(news: Mailbox, stop: Stop) {
    thread::spawn(move || {
        if let Err(error) = block_on(stop.unless(run(news))).unwrap_or(Ok(())) {
            eprintln!("vstack-kde: a restart of Plasma won't be noticed: {error}");
        }
    });
}

async fn run(news: Mailbox) -> zbus::Result<()> {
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
