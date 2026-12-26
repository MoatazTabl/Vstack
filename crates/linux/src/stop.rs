//! Ends what would wait for signals of the session bus forever.

use std::future::poll_fn;
use std::pin::pin;
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};

use vstack_app::lock;

#[derive(Clone, Default)]
pub struct Stop(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    stopped: bool,
    waiting: Vec<Waker>,
}

impl Stop {
    pub fn now(&self) {
        let mut state = lock(&self.0);
        state.stopped = true;
        state.waiting.drain(..).for_each(Waker::wake);
    }

    /// Do this until it is done, or until `now` is called: then nothing comes back.
    pub async fn unless<T>(&self, work: impl Future<Output = T>) -> Option<T> {
        let mut work = pin!(work);
        poll_fn(|context| {
            {
                let mut state = lock(&self.0);
                if state.stopped {
                    return Poll::Ready(None);
                }
                if !state.waiting.iter().any(|waker| waker.will_wake(context.waker())) {
                    state.waiting.push(context.waker().clone());
                }
            }
            work.as_mut().poll(context).map(Some)
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use std::future::{pending, ready};
    use std::thread;
    use std::time::Duration;

    use super::*;

    #[test]
    fn waiting_can_be_ended() {
        let stop = Stop::default();
        assert_eq!(zbus::block_on(stop.unless(ready(1))), Some(1));
        let other = stop.clone();
        let waits = thread::spawn(move || zbus::block_on(other.unless(pending::<()>())));
        thread::sleep(Duration::from_millis(50));
        assert!(!waits.is_finished());
        stop.now();
        assert_eq!(waits.join().unwrap(), None);
        assert_eq!(zbus::block_on(stop.unless(ready(1))), None, "also what begins later");
    }
}
