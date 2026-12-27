//! New versions. `vstack-update` gets and installs them: this only starts it, and tells the user.

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;
use vstack_app::tr;

use vstack_app::settings::Updates;
use vstack_app::{Mailbox, News, Update, Wish, state};
use vstack_update::{Version, Waiting};

use crate::qt;

/// Not while the user logs in.
const FIRST: Duration = Duration::from_secs(60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

fn current() -> Version {
    env!("CARGO_PKG_VERSION").parse().expect("Cargo checks that")
}

/// The folder with Vstack.exe or Toolbelt.app.
fn program_folder() -> io::Result<PathBuf> {
    let program = std::env::current_exe()?;
    // Toolbelt.app/Contents/MacOS/Vstack
    let above = if cfg!(target_os = "macos") { 4 } else { 1 };
    program.ancestors().nth(above).map(Into::into).ok_or_else(|| io::ErrorKind::NotFound.into())
}

/// Start the installer. It waits until this program ends, because it hears when `stdin` closes.
fn start_installer(folder: &Path, waiting: &Waiting) -> io::Result<()> {
    let mut installer = Command::new(waiting.installer());
    installer.arg("install").arg(folder).arg(program_folder()?);
    let mut child = installer.current_dir(folder).stdin(Stdio::piped()).spawn()?;
    std::mem::forget(child.stdin.take());
    Ok(())
}

/// Whether a new version is installed now, so this one has to end. Not again if that failed before.
pub fn install_at_start(folder: &Path, updates: Updates) -> bool {
    let waiting = Waiting::new(folder);
    vstack_update::is_on()
        && updates != Updates::Off
        && waiting.ready(current()).is_some_and(|version| waiting.failed(version).is_none())
        && start_installer(folder, &waiting)
            .inspect_err(|error| eprintln!("vstack: the update can't be installed: {error}"))
            .is_ok()
}

/// Nothing if this build has no updates.
pub fn start(folder: PathBuf, updates: Updates, news: Mailbox) -> Option<Sender<Wish>> {
    let (wishes, wished) = mpsc::channel();
    let updater = Updater { waiting: Waiting::new(&folder), folder, updates, news };
    vstack_update::is_on().then(|| {
        thread::spawn(move || updater.run(&wished));
        wishes
    })
}

struct Updater {
    /// Of the history.
    folder: PathBuf,
    waiting: Waiting,
    updates: Updates,
    news: Mailbox,
}

impl Updater {
    fn run(mut self, wishes: &Receiver<Wish>) {
        match self.waiting.ready(current()) {
            None => {
                // It was installed, or there is none. The installer may still run for some seconds.
                thread::sleep(Duration::from_secs(15));
                let tidied = program_folder().and_then(|program| self.waiting.tidy(&program));
                if let Err(error) = tidied {
                    eprintln!("vstack: what the update left can't be deleted: {error}");
                }
            }
            Some(version) => match self.waiting.failed(version) {
                Some(reason) => self.failed(version, reason),
                None => self.ready(version),
            },
        }
        let mut wait = FIRST;
        loop {
            match wishes.recv_timeout(wait) {
                Ok(Wish::Choose(updates)) => {
                    self.updates = updates;
                    if updates == Updates::Off {
                        continue;
                    }
                    self.look();
                }
                Ok(Wish::Look) => self.look(),
                Ok(Wish::Get) => self.get(),
                Ok(Wish::Install) => self.install(),
                Err(RecvTimeoutError::Timeout) if self.updates == Updates::Off => {}
                Err(RecvTimeoutError::Timeout) => self.look(),
                Err(RecvTimeoutError::Disconnected) => return,
            }
            wait = DAY;
        }
    }

    fn show(&self, update: Update) {
        let offer = match &update {
            Update::Ready { version } => tr!("Restart to update to %1", version),
            Update::Available { version } => tr!("Update to %1", version),
            _ => String::new(),
        };
        qt::show_update(&offer);
        self.news.send(News::Update(update));
    }

    /// Nothing was installed. The next look may go better.
    fn trouble(&self, reason: String) {
        self.show(Update::Failed { version: String::new(), reason });
    }

    /// Only once, also if Vstack starts again.
    fn tell(&self, what: &str, version: Version, text: &str) {
        let (file, about) = (self.folder.join("update-told"), format!("{what} {version}"));
        if std::fs::read_to_string(&file).is_ok_and(|told| told == about) {
            return;
        }
        qt::notify(text);
        if let Err(error) = state::write(&file, &about) {
            eprintln!("vstack: the state can't be saved: {error}");
        }
    }

    /// Returns the version that `vstack-update` found.
    fn ask(&self, what: &str) -> Result<Option<Version>, String> {
        let program = std::env::current_exe().map_err(|error| error.to_string())?;
        let updater = program.with_file_name(format!("vstack-update{}", std::env::consts::EXE_SUFFIX));
        let output = Command::new(updater).arg(what).arg(&self.folder).stdin(Stdio::null()).output();
        let output = output.map_err(|error| error.to_string())?;
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim().to_string();
        if !output.status.success() {
            return Err(text(&output.stderr));
        }
        let version = text(&output.stdout);
        if version.is_empty() { Ok(None) } else { version.parse().map(Some) }
    }

    fn look(&self) {
        self.show(Update::Looking);
        match self.ask("look") {
            Ok(None) => self.show(Update::Newest),
            Ok(Some(version)) => {
                if let Some(reason) = self.waiting.failed(version) {
                    self.failed(version, reason);
                } else if self.updates == Updates::Install || self.waiting.ready(current()) == Some(version) {
                    if self.fetch(version) {
                        self.ready(version);
                    }
                } else {
                    self.show(Update::Available { version: version.to_string() });
                    let text = tr!(
                        "Vstack %1 is available. Get it in the menu of this icon, or in the settings.",
                        version
                    );
                    self.tell("available", version, &text);
                }
            }
            // Probably there is no network, so nobody has to know unless they look.
            Err(reason) => self.trouble(reason),
        }
    }

    /// Returns whether it can be installed now.
    fn fetch(&self, version: Version) -> bool {
        self.show(Update::Loading { version: version.to_string() });
        match self.ask("fetch") {
            Ok(_) if self.waiting.ready(current()).is_some() => true,
            Ok(_) => {
                self.show(Update::Newest); // it was withdrawn
                false
            }
            Err(reason) => {
                self.trouble(reason);
                false
            }
        }
    }

    /// The user wants it, so also if it failed before.
    fn get(&self) {
        self.show(Update::Looking);
        match self.ask("look") {
            Ok(Some(version)) => {
                if self.waiting.failed(version).is_some()
                    && let Err(error) = self.waiting.clear()
                {
                    return self.trouble(error.to_string());
                }
                if self.fetch(version) {
                    self.install();
                }
            }
            Ok(None) => self.show(Update::Newest),
            Err(reason) => self.trouble(reason),
        }
    }

    fn ready(&self, version: Version) {
        self.show(Update::Ready { version: version.to_string() });
        let text = tr!(
            "Vstack %1 is ready. It is installed when Vstack starts again, or now in the menu of this icon.",
            version
        );
        self.tell("ready", version, &text);
    }

    fn failed(&self, version: Version, reason: String) {
        let text =
            tr!("Vstack %1 could not be installed, so you still have the old one: %2", version, reason);
        self.show(Update::Failed { version: version.to_string(), reason });
        self.tell("failed", version, &text);
    }

    fn install(&self) {
        // macOS runs a downloaded app from a place that can't be changed until the user moves it.
        if program_folder().is_ok_and(|folder| folder.to_string_lossy().contains("/AppTranslocation/")) {
            let reason = tr!("Move Vstack to your Applications folder first, and open it there.").to_string();
            qt::notify(&reason);
            return self.trouble(reason);
        }
        match start_installer(&self.folder, &self.waiting) {
            Ok(()) => qt::quit(),
            Err(error) => self.trouble(error.to_string()),
        }
    }
}
