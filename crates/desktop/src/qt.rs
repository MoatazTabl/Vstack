//! What Qt and the system do for us. See `ui/desktop.cpp`. Only `notify`, `open`,
//! `programs`, `show_update`, `quit` and those about traffic work from any thread.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;

type Sink = extern "C" fn(*mut c_void, *const c_char, isize);

/// Called on the thread of the interface.
#[repr(C)]
pub struct Calls {
    pub copied: extern "C" fn(*const c_char),
    pub shortcut: extern "C" fn(),
    pub picked: extern "C" fn(c_int),
    pub pasted: extern "C" fn(u64),
    pub replaced: extern "C" fn(u64),
}

unsafe extern "C" {
    fn desktop_is_first(file: *const c_char) -> bool;
    fn desktop_start(calls: *const Calls);
    fn desktop_watch(watch: bool);
    fn desktop_show_pause(paused: bool, forever: bool);
    fn desktop_show_update(text: *const c_char);
    fn desktop_quit();
    fn desktop_has_tray() -> bool;
    fn desktop_notify(text: *const c_char);
    fn desktop_open(address: *const c_char);
    fn desktop_show_files(paths: *const c_char);
    fn desktop_is_light() -> bool;
    fn desktop_is_calm() -> bool;
    fn desktop_is_covered() -> bool;
    fn desktop_mouse(x: *mut f64, y: *mut f64);
    fn desktop_programs(to: *mut c_void, sink: Sink);
    fn desktop_installed(to: *mut c_void, sink: Sink);
    fn desktop_types(to: *mut c_void, sink: Sink);
    fn desktop_read(mime: *const c_char, limit: isize, to: *mut c_void, sink: Sink);
    fn desktop_image() -> *mut c_void;
    fn desktop_encode(image: *const c_void, to: *mut c_void, sink: Sink);
    fn desktop_free_image(image: *mut c_void);
    fn desktop_prepare(number: u64);
    fn desktop_add(mime: *const c_char, bytes: *const c_char, size: isize);
    fn desktop_offer(secret: bool);
    fn desktop_remember();
    fn desktop_restore();
    fn desktop_window() -> c_int;
    fn desktop_paste();
    fn desktop_may_paste() -> bool;
    fn desktop_shortcut(keys: c_int, force: bool) -> c_int;
    fn desktop_release_shortcut();
    fn desktop_shelf_shortcut(keys: c_int);
    fn desktop_start_traffic();
    fn desktop_read_traffic(to: *mut c_void, sink: Sink);
    fn desktop_stop_traffic();
    fn desktop_later(milliseconds: c_int, call: extern "C" fn());
}

extern "C" fn append(to: *mut c_void, bytes: *const c_char, size: isize) {
    let size = usize::try_from(size).unwrap_or_default();
    if size > 0 {
        // SAFETY: `to` is the list of `collect`, and Qt has so many bytes there.
        unsafe { (*to.cast::<Vec<u8>>()).extend_from_slice(std::slice::from_raw_parts(bytes.cast(), size)) }
    }
}

fn collect(fill: impl FnOnce(*mut c_void, Sink)) -> Vec<u8> {
    let mut bytes: Vec<u8> = Vec::new();
    fill((&raw mut bytes).cast(), append);
    bytes
}

/// Without what C can't have.
fn text(text: &str) -> CString {
    CString::new(text.replace('\0', "")).unwrap_or_default()
}

/// The text that Qt gave to one of the `Calls`.
pub fn received(text: *const c_char) -> String {
    // SAFETY: it ends with a zero, and stays there during the call.
    unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned()
}

/// Whether no other Vstack runs with this file.
pub fn is_first(file: &Path) -> bool {
    // SAFETY: Qt copies the text.
    unsafe { desktop_is_first(text(&file.to_string_lossy()).as_ptr()) }
}

pub fn start(calls: &Calls) {
    // SAFETY: Qt copies them.
    unsafe { desktop_start(calls) }
}

/// Notice copies, and have entries for the clipboard in the menu of the tray. Or stop both.
pub fn watch(watch: bool) {
    // SAFETY: only a number.
    unsafe { desktop_watch(watch) }
}

pub fn show_pause(paused: bool, forever: bool) {
    // SAFETY: only numbers.
    unsafe { desktop_show_pause(paused, forever) }
}

/// Offer in the menu of the tray to install an update, or not with an empty text.
pub fn show_update(offer: &str) {
    // SAFETY: Qt copies the text.
    unsafe { desktop_show_update(text(offer).as_ptr()) }
}

pub fn quit() {
    // SAFETY: nothing is passed.
    unsafe { desktop_quit() }
}

pub fn has_tray() -> bool {
    // SAFETY: nothing is passed.
    unsafe { desktop_has_tray() }
}

pub fn notify(message: &str) {
    eprintln!("vstack: notice: {message}");
    // SAFETY: Qt copies the text.
    unsafe { desktop_notify(text(message).as_ptr()) }
}

/// With the program that the user has for it.
pub fn open(address: &str) {
    // SAFETY: Qt copies the text.
    unsafe { desktop_open(text(address).as_ptr()) }
}

pub fn show_files(paths: &[String]) {
    let json = serde_json::to_string(paths).unwrap_or_default();
    // SAFETY: Qt copies the text before returning.
    unsafe { desktop_show_files(text(&json).as_ptr()) }
}

pub fn is_light() -> bool {
    // SAFETY: nothing is passed.
    unsafe { desktop_is_light() }
}

pub fn is_calm() -> bool {
    // SAFETY: nothing is passed.
    unsafe { desktop_is_calm() }
}

/// Whether something fills the screen, such as a game or a video.
pub fn is_covered() -> bool {
    // SAFETY: nothing is passed.
    unsafe { desktop_is_covered() }
}

pub fn mouse() -> (f64, f64) {
    let (mut x, mut y) = (0.0, 0.0);
    // SAFETY: both are there during the call.
    unsafe { desktop_mouse(&mut x, &mut y) };
    (x, y)
}

/// The apps that have a window, as JSON.
pub fn programs() -> Vec<u8> {
    // SAFETY: Qt only uses these during the call. The same goes for the others with `collect`.
    collect(|to, sink| unsafe { desktop_programs(to, sink) })
}

/// Apps in the Start menu or Applications folders. Only the picker needs this scan.
pub fn installed() -> Vec<u8> {
    // SAFETY: see `programs`.
    collect(|to, sink| unsafe { desktop_installed(to, sink) })
}

/// The types of what is on the clipboard.
pub fn types() -> Vec<String> {
    // SAFETY: see `programs`.
    let types = collect(|to, sink| unsafe { desktop_types(to, sink) });
    String::from_utf8_lossy(&types).lines().map(Into::into).collect()
}

pub fn read(mime: &str) -> Vec<u8> {
    // One extra byte lets the shared reader reject oversized copies instead of saving a truncated image.
    let limit = vstack_ipc::MAX_BYTES as isize + 1;
    // SAFETY: see `programs`.
    collect(|to, sink| unsafe { desktop_read(text(mime).as_ptr(), limit, to, sink) })
}

/// An image from the clipboard. Making a file of it takes long, so any thread can do that.
pub struct Image(*mut c_void);
// SAFETY: images of Qt can be read from every thread, and this one is never changed.
unsafe impl Send for Image {}

impl Image {
    pub fn take() -> Option<Self> {
        // SAFETY: nothing is passed. What comes back is ours.
        let image = unsafe { desktop_image() };
        (!image.is_null()).then_some(Self(image))
    }

    pub fn png(&self) -> Vec<u8> {
        // SAFETY: see `programs`. The image lives as long as this.
        collect(|to, sink| unsafe { desktop_encode(self.0, to, sink) })
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        // SAFETY: nobody else has it.
        unsafe { desktop_free_image(self.0) }
    }
}

/// Put this on the clipboard. With a number, `pasted` and `replaced` tell what becomes of it.
pub fn offer(formats: &[(String, Vec<u8>)], number: u64, secret: bool) {
    // SAFETY: Qt copies all of it.
    unsafe {
        desktop_prepare(number);
        for (mime, bytes) in formats {
            desktop_add(text(mime).as_ptr(), bytes.as_ptr().cast(), bytes.len() as isize);
        }
        desktop_offer(secret);
    }
}

pub fn remember() {
    // SAFETY: nothing is passed.
    unsafe { desktop_remember() }
}

pub fn restore() {
    // SAFETY: nothing is passed.
    unsafe { desktop_restore() }
}

/// The window that is remembered.
pub enum Window {
    Unknown,
    Closed,
    Unfocused,
    Focused,
}

pub fn window() -> Window {
    // SAFETY: nothing is passed.
    match unsafe { desktop_window() } {
        1 => Window::Closed,
        2 => Window::Unfocused,
        3 => Window::Focused,
        _ => Window::Unknown,
    }
}

pub fn paste() {
    // SAFETY: nothing is passed.
    unsafe { desktop_paste() }
}

pub fn may_paste() -> bool {
    // SAFETY: nothing is passed.
    unsafe { desktop_may_paste() }
}

/// What became of the wish for a shortcut.
#[derive(PartialEq)]
pub enum Wish {
    Set,
    Taken,
    Failed,
}

pub fn shortcut(keys: i32, force: bool) -> Wish {
    // SAFETY: only numbers.
    match unsafe { desktop_shortcut(keys, force) } {
        0 => Wish::Set,
        1 => Wish::Taken,
        _ => Wish::Failed,
    }
}

/// Give the keys back to other programs.
pub fn release_shortcut() {
    // SAFETY: nothing is passed.
    unsafe { desktop_release_shortcut() }
}

/// Listen for the shelf's shortcut, or stop.
pub fn shelf_shortcut(on: bool) {
    // SAFETY: only a number.
    unsafe { desktop_shelf_shortcut(if on { vstack_app::shortcut::SHELF } else { 0 }) }
}

/// Begin to count what each app sends and receives.
pub fn start_traffic() {
    // SAFETY: nothing is passed.
    unsafe { desktop_start_traffic() }
}

/// As JSON.
pub fn read_traffic() -> Vec<u8> {
    // SAFETY: see `programs`.
    collect(|to, sink| unsafe { desktop_read_traffic(to, sink) })
}

pub fn stop_traffic() {
    // SAFETY: nothing is passed.
    unsafe { desktop_stop_traffic() }
}

/// Call this after so many milliseconds.
pub fn later(milliseconds: i32, call: extern "C" fn()) {
    // SAFETY: a function never goes away.
    unsafe { desktop_later(milliseconds, call) }
}
