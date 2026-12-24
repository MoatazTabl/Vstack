//! Pausing: copies made meanwhile are never saved. A pause survives a restart and a logout.

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::{fs, io};

use crate::state;

const SECONDS: u64 = 10 * 60;
const UNTIL_RESUMED: u64 = u64::MAX;

pub struct Pause {
    /// In seconds since 1970, because a pause goes on while the computer sleeps.
    end: Option<u64>,
    file: Option<PathBuf>,
}

/// How long it still lasts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Left {
    Time(Duration),
    UntilResumed,
}

impl Pause {
    /// Goes on with the pause in the file, if there is one.
    pub fn open(file: Option<PathBuf>) -> Self {
        let end = match file.as_ref().map(fs::read_to_string) {
            None => None,
            Some(Err(error)) if error.kind() == io::ErrorKind::NotFound => None,
            // If in doubt, don't save anything. The popup shows it.
            Some(saved) => Some(saved.ok().and_then(|end| end.trim().parse().ok()).unwrap_or(UNTIL_RESUMED)),
        };
        Self { end, file }
    }

    /// Nothing if copies are saved.
    pub fn left(&self) -> Option<Left> {
        self.left_at(now())
    }

    fn left_at(&self, now: u64) -> Option<Left> {
        match self.end? {
            UNTIL_RESUMED => Some(Left::UntilResumed),
            // Not longer than it was at first, if the clock was set back.
            end => (end > now).then(|| Left::Time(Duration::from_secs((end - now).min(SECONDS)))),
        }
    }

    /// For 10 minutes.
    pub fn start(&mut self) {
        self.set(Some(now() + SECONDS));
    }

    pub fn keep(&mut self) {
        self.set(Some(UNTIL_RESUMED));
    }

    pub fn resume(&mut self) {
        self.set(None);
    }

    fn set(&mut self, end: Option<u64>) {
        self.end = end;
        let text = end.map_or_else(String::new, |end| end.to_string());
        if let Some(Err(error)) = self.file.as_ref().map(|file| state::write(file, &text)) {
            eprintln!("vstack-kde: the pause can't be stored: {error}");
        }
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pause_ends_by_itself_or_when_told() {
        let mut pause = Pause { end: None, file: None };
        assert_eq!(pause.left(), None);
        pause.end = Some(1000);
        assert_eq!(pause.left_at(940), Some(Left::Time(Duration::from_secs(60))));
        assert_eq!(pause.left_at(1000), None);
        assert_eq!(
            pause.left_at(0),
            Some(Left::Time(Duration::from_secs(SECONDS))),
            "the clock was set back"
        );
        pause.start();
        assert!(matches!(pause.left(), Some(Left::Time(_))));
        pause.keep();
        assert_eq!(pause.left_at(u64::MAX - 1), Some(Left::UntilResumed));
        pause.resume();
        assert_eq!(pause.left(), None);
    }

    #[test]
    fn a_pause_survives_a_restart() {
        let folder = std::env::temp_dir().join(format!("vstack-pause-{}", std::process::id()));
        let file = folder.join("paused");
        let open = || Pause::open(Some(file.clone()));
        assert_eq!(open().left(), None);
        open().keep();
        assert_eq!(open().left(), Some(Left::UntilResumed));
        open().start();
        assert!(matches!(open().left(), Some(Left::Time(_))));
        fs::write(&file, "nonsense").unwrap();
        assert_eq!(open().left(), Some(Left::UntilResumed), "better too long than too short");
        open().resume();
        assert!(!file.exists());
        fs::remove_dir_all(folder).unwrap();
    }
}
