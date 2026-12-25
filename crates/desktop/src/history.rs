//! The history, in this program. On Linux it is one of its own, because the extension for GNOME can't store it.

use std::fs::File;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use vstack_app::history::{History, Result, Trouble};
use vstack_app::kind::Tab;
use vstack_app::large::{Files, is_image};
use vstack_app::list::{Origin, Secrets};
use vstack_app::queue::{Change, Lasting};
use vstack_app::{Hides, Limits, Mailbox, News, lock};
use vstack_ipc::{Item, Match};
use vstack_service::{Error, Event, Service};

/// Opened when it is needed, and again if that failed.
pub struct Saved {
    folder: PathBuf,
    news: Mailbox,
    service: Mutex<Option<Arc<Service>>>,
}

fn trouble(error: Error) -> Trouble {
    match error {
        Error::Invalid(text) | Error::Failed(text) => Trouble::Refused(text),
        Error::Newer => Trouble::Newer,
    }
}

impl Saved {
    pub fn new(folder: PathBuf, news: Mailbox) -> Arc<Self> {
        Arc::new(Self { folder, news, service: Mutex::default() })
    }

    fn ask<T>(&self, question: impl FnOnce(&Service) -> vstack_service::Result<T>) -> Result<T> {
        let service = {
            let mut service = lock(&self.service);
            match &*service {
                Some(service) => service.clone(),
                None => {
                    let news = self.news.clone();
                    let tell = move |event| match event {
                        Event::Expired(ids) => news.send(News::Expired(ids)),
                        Event::Damaged => {} // `damaged_file` tells
                    };
                    let started = Service::start(&self.folder, tell);
                    let started = started.map_err(|error| Trouble::Away(trouble(error).to_string()))?;
                    service.insert(started).clone()
                }
            }
        };
        question(&service).map_err(trouble)
    }

    pub fn thumbnail(&self, id: &str) -> Option<Vec<u8>> {
        self.ask(|service| service.thumbnail(id)).ok().flatten()
    }

    pub fn image(&self, id: &str) -> Option<(String, File)> {
        let files = self.ask(|service| service.open_large(id));
        let files = files.inspect_err(|error| eprintln!("vstack: an image can't be loaded: {error}")).ok()?;
        files.into_iter().find(|(mime, _)| is_image(mime))
    }
}

/// See `vstack_app::history`.
pub struct Here(pub Arc<Saved>);

impl History for Here {
    fn apply(&self, change: &Change) -> Result<(bool, String)> {
        self.0.ask(|service| {
            match change {
                Change::Add(item, files) => {
                    let Item { id, text, pinned, formats, .. } = item.clone();
                    if files.is_empty() {
                        return Ok((service.add(id, text, pinned, formats)?, String::new()));
                    }
                    let files = files.iter().map(|(mime, file)| Ok((mime.clone(), file.try_clone()?)));
                    let files = files.collect::<std::io::Result<_>>();
                    let files = files.map_err(|error| Error::Failed(error.to_string()))?;
                    return service.add_large(id, text, pinned, formats, files);
                }
                Change::Touch(id) => service.touch(id)?,
                Change::Paste { id, at } => service.pasted(id, *at)?,
                Change::App { id, app, source } => service.set_app(id, app, source)?,
                Change::Lasting(Lasting::Secret { id, secret }) => service.set_secret(id, *secret)?,
                Change::Lasting(Lasting::Remove { id }) => service.remove(id)?,
                Change::Lasting(Lasting::Pin { id, pinned }) => service.set_pinned(id, *pinned)?,
                Change::Lasting(Lasting::Clear { number }) => service.clear_as(*number)?,
                Change::Lasting(Lasting::Restore { id }) => service.restore(id)?,
                Change::Lasting(Lasting::Unclear { number }) => service.restore_clear(*number)?,
            }
            Ok((false, String::new()))
        })
    }

    fn recent(&self, offset: u32, limit: u32) -> Result<Vec<Item>> {
        self.0.ask(|service| service.recent(offset, limit))
    }

    fn pinned(&self, offset: u32, limit: u32) -> Result<Vec<Item>> {
        self.0.ask(|service| service.pinned(offset, limit))
    }

    fn older(&self, id: &str, limit: u32) -> Result<Vec<Item>> {
        self.0.ask(|service| service.older(id, limit))
    }

    fn find(&self, query: &str, tab: Tab, limit: u32) -> Result<Vec<(Match, String, u8)>> {
        self.0.ask(|service| service.find(query, tab, limit))
    }

    fn load(&self, id: &str) -> Result<Option<(Item, Files)>> {
        self.0.ask(|service| {
            let Some(item) = service.get(id)?.pop() else { return Ok(None) };
            let large = if item.large.is_empty() { Vec::new() } else { service.open_large(id)? };
            Ok(Some((item, large.into_iter().map(|(mime, file)| (mime, Arc::new(file))).collect())))
        })
    }

    fn origins(&self, ids: &[&str]) -> Result<Vec<Origin>> {
        self.0.ask(|service| service.origins(ids.iter().map(ToString::to_string).collect()))
    }

    fn secrets(&self) -> Result<Secrets> {
        let (certain, guessed) = self.0.ask(Service::secrets)?;
        Ok((certain.into_iter().collect(), guessed.into_iter().collect()))
    }

    fn limits(&self) -> Result<(Limits, (u32, u64), Hides)> {
        self.0.ask(|service| {
            let hides = Hides { secrets: service.hide_secrets(), codes: service.hide_codes() };
            Ok((service.limits(), service.usage()?, hides))
        })
    }

    fn set_limits(&self, (items, days, megabytes): Limits) -> Result<()> {
        self.0.ask(|service| service.set_limits(items, days, megabytes))
    }

    fn hide_secrets(&self, hide: bool) -> Result<()> {
        self.0.ask(|service| service.set_hide_secrets(hide))
    }

    fn hide_codes(&self, hide: bool) -> Result<()> {
        self.0.ask(|service| service.set_hide_codes(hide))
    }

    fn keep_thumbnail(&self, id: &str, picture: &[u8]) -> Result<()> {
        self.0.ask(|service| service.keep_thumbnail(id, picture))
    }

    fn close(&self) -> Result<()> {
        self.0.ask(Service::close)
    }

    fn damaged_file(&self) -> Result<String> {
        self.0.ask(|service| Ok(service.damaged_file()))
    }
}
