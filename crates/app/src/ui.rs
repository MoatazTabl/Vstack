//! The interface in `ui/`, which is made with Qt. It says what the user does, and is told what to show.
//! Everything is JSON, so both sides can change without changing what is between them.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::{CStr, CString, c_char, c_int};

use serde_json::Value;

use crate::app::App;

// See `ui/ui.cpp`.
unsafe extern "C" {
    fn ui_init(resources: *const u8) -> bool;
    fn ui_run() -> c_int;
    fn ui_send(json: *const c_char);
    fn ui_wake();
    fn ui_today() -> i64;
    fn ui_system_is_arabic() -> bool;
}

/// Qt reads numbers from it in place.
#[repr(C, align(8))]
struct Aligned<T: ?Sized>(T);
static RESOURCES: &Aligned<[u8]> = &Aligned(*include_bytes!(concat!(env!("OUT_DIR"), "/ui.rcc")));

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static OUTBOX: Outbox = const { Outbox { messages: RefCell::new(VecDeque::new()), is_sending: Cell::new(false) } };
}

/// Load it. Nothing is visible yet.
pub fn init() -> bool {
    // SAFETY: the resources are never freed.
    unsafe { ui_init(RESOURCES.0.as_ptr()) }
}

/// Runs until the program ends.
pub fn run(app: App) -> i32 {
    APP.set(Some(app));
    vstack_wake();
    // SAFETY: `init` was called before.
    unsafe { ui_run() }
}

/// Have `App::news` called on the thread of the interface. After `init`, from any thread.
pub fn wake() {
    // SAFETY: it only posts an event.
    unsafe { ui_wake() }
}

/// What the interface still has to be told.
struct Outbox {
    messages: RefCell<VecDeque<Value>>,
    is_sending: Cell<bool>,
}

impl Outbox {
    /// A message may make the interface call the app, which then has more to tell. That waits until the earlier ones
    /// have arrived: a change of the list says nothing without the one before it.
    fn send(&self, messages: Vec<Value>, tell: impl Fn(Value)) {
        self.messages.borrow_mut().extend(messages);
        if self.is_sending.replace(true) {
            return;
        }
        loop {
            let Some(message) = self.messages.borrow_mut().pop_front() else { break };
            tell(message);
        }
        self.is_sending.set(false);
    }
}

/// Do something with the app, and then tell the interface what that changed. It may answer with a
/// call of its own, so the app isn't borrowed any more by then.
fn with_app(action: impl FnOnce(&mut App) -> Value) -> Value {
    let (reply, messages) = APP.with_borrow_mut(|app| match app {
        Some(app) => (action(app), app.take_messages()),
        None => (Value::Null, Vec::new()),
    });
    OUTBOX.with(|outbox| {
        outbox.send(messages, |message| {
            if let Ok(message) = CString::new(message.to_string()) {
                // SAFETY: we are on the thread of the interface, which copies the text.
                unsafe { ui_send(message.as_ptr()) }
            }
        });
    });
    reply
}

/// The number of this day where the user is. It grows by one each day.
pub fn today() -> i64 {
    // SAFETY: only a number, and Qt allows this on any thread.
    unsafe { ui_today() }
}

/// Whether the user has the system in Arabic.
pub fn system_is_arabic() -> bool {
    // SAFETY: it only reads the settings of the system.
    unsafe { ui_system_is_arabic() }
}

#[unsafe(no_mangle)]
extern "C" fn vstack_wake() {
    with_app(|app| {
        app.news();
        Value::Null
    });
}

/// The answer has to be given back to `vstack_free`.
///
/// # Safety
/// `request` ends with a zero.
#[unsafe(no_mangle)]
unsafe extern "C" fn vstack_call(request: *const c_char) -> *mut c_char {
    // SAFETY: the caller promises that.
    let request = unsafe { CStr::from_ptr(request) };
    let request: Value = serde_json::from_slice(request.to_bytes()).unwrap_or_default();
    let reply = with_app(|app| app.call(&request));
    CString::new(reply.to_string()).unwrap_or_default().into_raw()
}

/// # Safety
/// `text` came from `vstack_call`, and is freed only once.
#[unsafe(no_mangle)]
unsafe extern "C" fn vstack_free(text: *mut c_char) {
    // SAFETY: the caller promises that.
    drop(unsafe { CString::from_raw(text) });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_interface_hears_everything_in_order() {
        let outbox = Outbox { messages: RefCell::default(), is_sending: Cell::default() };
        let heard = RefCell::new(Vec::new());
        let hear = |message: Value| heard.borrow_mut().push(message);
        outbox.send(vec![1.into(), 2.into()], |message| {
            if message == 1 {
                outbox.send(vec![3.into()], hear); // what the call that answers it changed
            }
            hear(message);
        });
        outbox.send(vec![4.into()], hear);
        assert_eq!(*heard.borrow(), [1, 2, 3, 4]);
    }
}
