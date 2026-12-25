//! When to press the paste keys: only once the window from before the popup has the focus again.

use std::time::{Duration, Instant};

/// Qt apps ignore shortcuts that arrive together with the focus.
const SETTLE: Duration = Duration::from_millis(40);
/// The system gives the focus back at once, unless something else took it or the window is gone.
const PATIENCE: Duration = Duration::from_millis(1500);

/// What to do about a paste that waits.
#[derive(Debug, PartialEq)]
pub enum Step {
    Wait,
    Press,
    /// Another window would get the keys.
    GiveUp,
}

/// The window that is pasted into.
pub enum Target {
    /// None had the focus, only something like the desktop or a search bar. KDE tells nothing about those.
    Unknown,
    Closed,
    Unfocused,
    /// Since then.
    Focused(Instant),
}

pub fn step(target: Target, waiting: Instant, now: Instant) -> Step {
    let press = |since: Instant| if now >= since + SETTLE { Step::Press } else { Step::Wait };
    match target {
        Target::Unknown => press(waiting),
        Target::Closed => Step::GiveUp,
        Target::Unfocused => {
            if now >= waiting + PATIENCE {
                Step::GiveUp
            } else {
                Step::Wait
            }
        }
        // It may have it since before the popup opened, if KDE never took it away.
        Target::Focused(since) => press(since.max(waiting)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_only_pressed_in_the_window_from_before() {
        let start = Instant::now();
        let at = |milliseconds| start + Duration::from_millis(milliseconds);
        let step = |target, now| step(target, start, at(now));
        assert_eq!(step(Target::Unfocused, 1000), Step::Wait, "a slow computer");
        assert_eq!(step(Target::Unfocused, 1500), Step::GiveUp);
        assert_eq!(step(Target::Closed, 0), Step::GiveUp);
        assert_eq!(step(Target::Focused(at(1000)), 1010), Step::Wait, "the app has to notice");
        assert_eq!(step(Target::Focused(at(1000)), 1040), Step::Press);
        assert_eq!(step(Target::Focused(at(1490)), 1530), Step::Press, "just in time");
        assert_eq!((step(Target::Unknown, 10), step(Target::Unknown, 40)), (Step::Wait, Step::Press));
        let before = start.checked_sub(Duration::from_secs(1)).unwrap();
        assert_eq!(
            (step(Target::Focused(before), 10), step(Target::Focused(before), 40)),
            (Step::Wait, Step::Press)
        );
    }
}
