//! The interface in `ui/`, which is made with Qt. It says what the user does, and is told what to show.
//! Everything is JSON, so both sides can change without changing what is between them.

use std::cell::RefCell;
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

/// Do something with the app, and then tell the interface what that changed. It may answer with a
/// call of its own, so the app isn't borrowed any more by then.
fn with_app(action: impl FnOnce(&mut App) -> Value) -> Value {
    let (reply, messages) = APP.with_borrow_mut(|app| match app {
        Some(app) => (action(app), app.take_messages()),
        None => (Value::Null, Vec::new()),
    });
    for message in messages {
        if let Ok(message) = CString::new(message.to_string()) {
            // SAFETY: we are on the thread of the interface, which copies the text.
            unsafe { ui_send(message.as_ptr()) }
        }
    }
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
