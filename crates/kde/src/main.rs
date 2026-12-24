//! Vstack for KDE Plasma on Wayland: watches the clipboard, and shows the history beside the pointer
//! when the shortcut is pressed.

mod bus;
mod clipboard;
mod draw;
mod list;
mod paste;
mod pause;
mod position;
mod queue;
mod state;

use std::collections::HashSet;
use std::error::Error;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use bus::{News, Request};
use clipboard::Clipboard;
use draw::{Painter, Target, VISIBLE, View, WIDTH};
use list::List;
use paste::Paster;
use pause::{Left, Pause};
use queue::Change;
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState};
use smithay_client_toolkit::dispatch2::Dispatch2;
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay_client_toolkit::reexports::calloop::{EventLoop, LoopHandle, channel};
use smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::reexports::client::globals::registry_queue_init;
use smithay_client_toolkit::reexports::client::protocol::{
    wl_keyboard::WlKeyboard,
    wl_output::{Transform, WlOutput},
    wl_pointer::WlPointer,
    wl_seat::WlSeat,
    wl_shm,
    wl_subsurface::WlSubsurface,
    wl_surface::WlSurface,
};
use smithay_client_toolkit::reexports::client::{Connection, Proxy, QueueHandle};
use smithay_client_toolkit::reexports::protocols::wp::{
    cursor_shape::v1::client::wp_cursor_shape_device_v1::{Shape, WpCursorShapeDeviceV1},
    fractional_scale::v1::client::{
        wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
        wp_fractional_scale_v1::{self, WpFractionalScaleV1},
    },
    single_pixel_buffer::v1::client::wp_single_pixel_buffer_manager_v1::WpSinglePixelBufferManagerV1,
    viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::seat::keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers};
use smithay_client_toolkit::seat::pointer::cursor_shape::CursorShapeManager;
use smithay_client_toolkit::seat::pointer::{BTN_LEFT, PointerEvent, PointerEventKind, PointerHandler};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure,
};
use smithay_client_toolkit::shm::{Shm, ShmHandler, slot::SlotPool};
use smithay_client_toolkit::subcompositor::SubcompositorState;
use smithay_client_toolkit::{delegate_dispatch2, delegate_registry, registry_handlers};
use vstack_ipc::Item;

/// Distance from the pointer.
const GAP: i32 = 8;
/// KDE tells where the pointer is once our window is under it. Without a pointer it never does.
const POINTER_TIMEOUT: Duration = Duration::from_millis(100);
const RELEASE_TIMEOUT: Duration = Duration::from_secs(1);
/// Qt apps ignore shortcuts that arrive together with the focus.
const FOCUS_DELAY: Duration = Duration::from_millis(50);
/// The shortcut closes an open popup, but moves it if the pointer went further away than this.
const MOVED: f64 = 24.0;
const KEY_P: u32 = 25; // evdev: the physical key, whatever the layout

struct App {
    registry: RegistryState,
    outputs: OutputState,
    seats: SeatState,
    shm: Shm,
    pool: SlotPool,
    compositor: CompositorState,
    subcompositor: SubcompositorState,
    layers: LayerShell,
    viewporter: WpViewporter,
    pixels: WpSinglePixelBufferManagerV1,
    scales: Option<WpFractionalScaleManagerV1>,
    cursors: Option<CursorShapeManager>,
    qh: QueueHandle<App>,
    events: LoopHandle<'static, App>,
    keyboard: Option<WlKeyboard>,
    pointer: Option<(WlPointer, Option<WpCursorShapeDeviceV1>)>,
    modifiers: Modifiers,
    clipboard: Clipboard,
    pause: Pause,
    paster: Paster,
    painter: Painter,
    requests: mpsc::Sender<Request>,
    /// The number of the latest search.
    searches: Arc<AtomicU64>,
    list: List,
    popup: Option<Popup>,
}

struct Popup {
    opened: Instant,
    /// Invisible, one per screen. They find the pointer and catch clicks beside the popup.
    screens: Vec<Screen>,
    panel: Option<Panel>,
    /// Where the pointer was when the panel was put beside it.
    origin: Option<Place>,
    /// Where it is now, unless it is on the panel.
    pointer: Option<Place>,
    selected: usize,
    /// The first visible item.
    top: usize,
    /// Keys that are held down.
    held: HashSet<u32>,
    /// Set once an item was chosen. Then only the held keys keep the popup from closing.
    chosen: bool,
    /// The chosen item still has to be loaded, to be pasted as plain text or not.
    loading: Option<bool>,
    /// What the mouse is on, and where its button went down.
    hover: Option<Target>,
    pressed: Option<Target>,
    /// How often a held key repeated since we last looked.
    repeats: usize,
}

/// A screen, and a point on it.
type Place = (usize, (f64, f64));

struct Screen {
    layer: LayerSurface,
    viewport: WpViewport,
    fractional: Option<WpFractionalScaleV1>,
    size: (i32, i32),
    scale: f32,
}

struct Panel {
    surface: WlSurface,
    subsurface: WlSubsurface,
    viewport: WpViewport,
    screen: usize,
    place: (i32, i32),
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.viewport.destroy();
        self.subsurface.destroy();
        self.surface.destroy();
    }
}

impl Drop for Popup {
    fn drop(&mut self) {
        self.panel = None; // before the window it belongs to
        for screen in &self.screens {
            screen.viewport.destroy();
            screen.fractional.iter().for_each(WpFractionalScaleV1::destroy);
        }
    }
}

/// Whether the pointer left the place that the panel was put beside.
fn is_away(origin: Option<Place>, (screen, (x, y)): Place) -> bool {
    origin.is_none_or(|(old, (old_x, old_y))| old != screen || (x - old_x).hypot(y - old_y) > MOVED)
}

fn main() -> Result<(), Box<dyn Error>> {
    let conn = Connection::connect_to_env()?;
    let (globals, queue) = registry_queue_init(&conn)?;
    let qh = queue.handle();
    let mut events: EventLoop<App> = EventLoop::try_new()?;
    WaylandSource::new(conn, queue).insert(events.handle())?;

    let (copies, copied) = channel::channel();
    let (news, heard) = channel::channel();
    let (requests, requested) = mpsc::channel();
    let searches = Arc::new(AtomicU64::new(0));
    let compositor = CompositorState::bind(&globals, &qh)?;
    let shm = Shm::bind(&globals, &qh)?;
    let mut app = App {
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        seats: SeatState::new(&globals, &qh),
        pool: SlotPool::new((WIDTH * draw::height(VISIBLE, None) * 4) as usize, &shm)?,
        shm,
        subcompositor: SubcompositorState::bind(compositor.wl_compositor().clone(), &globals, &qh)?,
        compositor,
        layers: LayerShell::bind(&globals, &qh)?,
        viewporter: globals.bind(&qh, 1..=1, Quiet)?,
        pixels: globals.bind(&qh, 1..=1, Quiet)?,
        scales: globals.bind(&qh, 1..=1, Quiet).ok(),
        cursors: CursorShapeManager::bind(&globals, &qh).ok(),
        keyboard: None,
        pointer: None,
        modifiers: Modifiers::default(),
        clipboard: Clipboard::new(&globals, &qh, copies)?,
        pause: Pause::open(state::file("paused")),
        paster: Paster::new(&globals, &qh),
        painter: Painter::new(),
        requests,
        searches: searches.clone(),
        list: List::default(),
        popup: None,
        events: events.handle(),
        qh,
    };
    events.handle().insert_source(copied, |event, (), app| {
        if let channel::Event::Msg(item) = event {
            app.update(|list| Some(list.add(item)));
        }
    })?;
    events.handle().insert_source(heard, |event, (), app| match event {
        channel::Event::Msg(News::Recent(items)) => app.update(|list| {
            list.load(items);
            None
        }),
        channel::Event::Msg(News::Found(number, items)) => {
            if number == app.searches.load(Ordering::Relaxed) {
                app.update(|list| {
                    list.found(items);
                    None
                });
            }
        }
        channel::Event::Msg(News::Damaged(path)) => {
            bus::notify(format!(
                "The history file was damaged, so Vstack started a new one. The old file is kept: {path}"
            ));
            // The new file is empty, but the latest copies are still here.
            for change in app.list.refill() {
                let _ = app.requests.send(Request::Change(change));
            }
        }
        channel::Event::Msg(News::Loaded(item)) => app.loaded(item),
        channel::Event::Msg(News::Expired(ids)) => app.update(|list| {
            list.expire(&ids);
            None
        }),
        channel::Event::Msg(News::Pinned(id)) => app.update(|list| {
            list.set_pinned(&id, true);
            None
        }),
        channel::Event::Msg(News::Open) => app.toggle(),
        channel::Event::Msg(News::KlipperGone) => app.clipboard.expect_put_back(),
        channel::Event::Closed => {}
    })?;
    bus::start(requested, searches, news);
    if app.pause.left() == Some(Left::UntilResumed) {
        bus::notify("Vstack is still paused. Copies are not saved until you resume it in the popup.");
    }
    events.run(None, &mut app, |_| {})?;
    Ok(())
}

impl App {
    /// Change the list, and pass it on to the daemon. The same item stays selected.
    fn update(&mut self, action: impl FnOnce(&mut List) -> Option<Change>) {
        let selected = self.popup.as_ref().map_or(0, |popup| popup.selected);
        let id = self.list.get(selected).map(|item| item.id.clone());
        if let Some(change) = action(&mut self.list) {
            let _ = self.requests.send(Request::Change(change));
        }
        let last = self.list.len().saturating_sub(1);
        let index = id.and_then(|id| self.list.position(&id)).unwrap_or(selected.min(last));
        if let Some(popup) = &mut self.popup {
            popup.selected = index;
            self.reveal();
        }
    }

    /// Show what matches, first from the recent items and then also from the full history.
    fn search(&mut self, query: String) {
        let number = self.searches.fetch_add(1, Ordering::Relaxed) + 1;
        if !query.trim().is_empty() {
            let _ = self.requests.send(Request::Search(number, query.clone()));
        }
        self.list.search(query);
        if let Some(popup) = &mut self.popup {
            (popup.selected, popup.top) = (0, 0);
            self.paint();
        }
    }

    fn toggle(&mut self) {
        if let Some(popup) = &mut self.popup {
            match popup.pointer.filter(|&pointer| !popup.chosen && is_away(popup.origin, pointer)) {
                Some((screen, pointer)) => {
                    // What was typed and selected stays.
                    (popup.panel, popup.hover, popup.pressed) = (None, None, None);
                    self.show(screen, pointer);
                }
                None => self.popup = None,
            }
            return;
        }
        self.search(String::new());
        let outputs: Vec<_> = self.outputs.outputs().collect();
        let screens = outputs.iter().enumerate().map(|(index, output)| {
            let surface = self.compositor.create_surface(&self.qh);
            let viewport = self.viewporter.get_viewport(&surface, &self.qh, Quiet);
            let scales = self.scales.as_ref();
            let fractional =
                scales.map(|scales| scales.get_fractional_scale(&surface, &self.qh, Scale(index)));
            let layer = self.layers.create_layer_surface(
                &self.qh,
                surface,
                Layer::Overlay,
                Some("vstack"),
                Some(output),
            );
            layer.set_anchor(Anchor::all());
            layer.set_exclusive_zone(-1);
            if index == 0 {
                layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
            }
            layer.commit();
            Screen { layer, viewport, fractional, size: (0, 0), scale: 1.0 }
        });
        self.popup = Some(Popup {
            opened: Instant::now(),
            screens: screens.collect(),
            panel: None,
            origin: None,
            pointer: None,
            selected: 0,
            top: 0,
            held: HashSet::new(),
            chosen: false,
            loading: None,
            hover: None,
            pressed: None,
            repeats: 0,
        });
        self.show_pause();
        self.after(POINTER_TIMEOUT, |app| {
            let size = app.popup.as_ref().and_then(|popup| popup.screens.first()).map(|screen| screen.size);
            if let Some((width, height)) = size.filter(|size| size.0 > 0) {
                let corner = (
                    (width - WIDTH) / 2 - GAP,
                    (height - draw::height(app.list.len(), app.pause.left())) / 2,
                );
                app.show(0, (corner.0.into(), corner.1.into()));
            }
        });
    }

    /// Do something later, unless this popup is closed by then.
    fn after(&self, delay: Duration, action: impl Fn(&mut App) + 'static) {
        let opened = self.popup.as_ref().map(|popup| popup.opened);
        let _ = self.events.insert_source(Timer::from_duration(delay), move |_, (), app| {
            if app.popup.as_ref().map(|popup| popup.opened) == opened {
                action(app);
            }
            TimeoutAction::Drop
        });
    }

    /// Put the panel beside the pointer. Does nothing if it is already there.
    fn show(&mut self, screen: usize, pointer: (f64, f64)) {
        let Some(popup) = self.popup.as_mut().filter(|popup| popup.panel.is_none()) else { return };
        let parent = popup.screens[screen].layer.wl_surface().clone();
        let (subsurface, surface) = self.subcompositor.create_subsurface(parent, &self.qh);
        let size = (WIDTH, draw::height(self.list.len(), self.pause.left()));
        let place = position::place(pointer, size, popup.screens[screen].size, GAP);
        let viewport = self.viewporter.get_viewport(&surface, &self.qh, Quiet);
        let first = popup.origin.is_none();
        popup.panel = Some(Panel { surface, subsurface, viewport, screen, place });
        popup.origin = Some((screen, pointer));
        let opened = popup.opened;
        self.paint();
        if first && std::env::var_os("VSTACK_DEBUG").is_some() {
            eprintln!("vstack-kde: popup drawn after {:?}", opened.elapsed());
        }
    }

    fn paint(&mut self) {
        let Some(popup) = self.popup.as_ref().filter(|popup| !popup.chosen) else { return };
        let Some(panel) = &popup.panel else { return };
        let screen = &popup.screens[panel.screen];
        let view = View {
            items: (popup.top..self.list.len())
                .take(VISIBLE)
                .filter_map(|index| self.list.get(index))
                .collect(),
            selected: popup.selected - popup.top,
            query: self.list.query(),
            clearable: self.list.clearable(),
            pause: self.pause.left(),
            hover: popup.hover,
        };
        let logical = draw::height(view.items.len(), view.pause);
        let Some(image) = self.painter.paint(&view, screen.scale) else { return };
        let (width, height) = (image.width() as i32, image.height() as i32);
        let buffer = self.pool.create_buffer(width, height, width * 4, wl_shm::Format::Argb8888);
        let Ok((buffer, canvas)) = buffer else {
            eprintln!("vstack-kde: no memory for the popup");
            return;
        };
        for (to, from) in canvas.as_chunks_mut::<4>().0.iter_mut().zip(image.data().as_chunks::<4>().0) {
            *to = [from[2], from[1], from[0], from[3]];
        }
        // It may have grown since it was opened.
        panel.subsurface.set_position(panel.place.0, panel.place.1.min(screen.size.1 - logical).max(0));
        panel.viewport.set_destination(WIDTH, logical);
        panel.surface.damage_buffer(0, 0, width, height);
        if buffer.attach_to(&panel.surface).is_ok() {
            panel.surface.commit();
            screen.layer.commit(); // the panel changes together with the window it belongs to
        }
    }

    fn select(&mut self, index: usize) {
        let Some(popup) = &mut self.popup else { return };
        let index = index.min(self.list.len().saturating_sub(1));
        if popup.selected != index {
            popup.selected = index;
            self.reveal();
        }
    }

    /// Scroll to the selected item, and draw.
    fn reveal(&mut self) {
        if let Some(popup) = &mut self.popup {
            popup.top = popup.top.min(self.list.len().saturating_sub(VISIBLE));
            popup.top = popup.top.clamp((popup.selected + 1).saturating_sub(VISIBLE), popup.selected);
            self.paint();
        }
    }

    fn scroll(&mut self, rows: isize) {
        let Some(popup) = &mut self.popup else { return };
        let last = self.list.len().saturating_sub(VISIBLE);
        let top = popup.top.saturating_add_signed(rows).min(last);
        if top != popup.top {
            popup.top = top;
            popup.selected = popup.selected.clamp(top, top + VISIBLE - 1);
            self.paint();
        }
    }

    /// Paste the selected item. The popup disappears now, but stays until every key is released:
    /// they would reach the app, and turn Ctrl+V into something else.
    fn choose(&mut self, plain: bool) {
        let Some(popup) = self.popup.as_mut().filter(|popup| !popup.chosen) else { return };
        let Some(item) = self.list.get(popup.selected) else { return };
        if item.formats.is_empty() {
            // Found in the full history: its contents are still in the daemon.
            let _ = self.requests.send(Request::Get(item.id.clone()));
            popup.loading = Some(plain);
        } else {
            self.clipboard.offer(item, plain, &self.qh);
            let item = item.clone();
            let _ = self.requests.send(Request::Change(self.list.touch(item)));
        }
        popup.chosen = true;
        if let Some(panel) = &popup.panel {
            panel.surface.attach(None, 0, 0);
            panel.surface.commit();
            popup.screens[panel.screen].layer.commit();
        }
        self.give_up_later();
        self.finish();
    }

    /// Close without pasting if a key seems stuck. The item can still be pasted by hand.
    fn give_up_later(&mut self) {
        let Some(popup) = &mut self.popup else { return };
        popup.repeats = 0;
        self.after(RELEASE_TIMEOUT, |app| match &app.popup {
            Some(popup) if popup.repeats > 0 => app.give_up_later(), // really held: it would repeat in the app
            _ => app.popup = None,
        });
    }

    /// The chosen item arrived from the full history, or it couldn't be loaded.
    fn loaded(&mut self, item: Option<Item>) {
        let Some(plain) = self.popup.as_mut().and_then(|popup| popup.loading.take()) else { return };
        let Some(item) = item else {
            self.popup = None;
            bus::notify("That copy could not be loaded.");
            return;
        };
        self.clipboard.offer(&item, plain, &self.qh);
        let _ = self.requests.send(Request::Change(self.list.touch(item)));
        self.finish();
    }

    /// Paste, once the item is on the clipboard and no key is held.
    fn finish(&mut self) {
        let ready = |popup: &mut Popup| popup.chosen && popup.loading.is_none() && popup.held.is_empty();
        if self.popup.take_if(ready).is_some() {
            let _ = self.events.insert_source(Timer::from_duration(FOCUS_DELAY), |_, (), app| {
                app.paster.paste();
                TimeoutAction::Drop
            });
        }
    }

    fn repeat(&mut self, event: &KeyEvent) {
        if let Some(popup) = &mut self.popup {
            popup.repeats += 1;
        }
        // Holding these down would paste, delete or pin more than was meant.
        let once =
            matches!(event.keysym, Keysym::Return | Keysym::KP_Enter | Keysym::Delete | Keysym::KP_Delete);
        if !once && !(self.modifiers.ctrl && event.raw_code == KEY_P) {
            self.key(event);
        }
    }

    fn key(&mut self, event: &KeyEvent) {
        let Some(popup) = self.popup.as_ref().filter(|popup| !popup.chosen) else { return };
        let selected = popup.selected;
        if self.modifiers.ctrl && event.raw_code == KEY_P {
            if !self.modifiers.shift {
                return self.update(|list| list.toggle_pin(selected));
            }
            return self.click(if self.pause.left().is_some() { Target::Resume } else { Target::Pause });
        }
        match event.keysym {
            Keysym::Escape => self.popup = None,
            Keysym::Return | Keysym::KP_Enter => self.choose(self.modifiers.shift),
            Keysym::Delete | Keysym::KP_Delete => self.update(|list| list.remove(selected)),
            Keysym::Down => self.select(selected + 1),
            Keysym::Up => self.select(selected.saturating_sub(1)),
            Keysym::Page_Down => self.select(selected + VISIBLE),
            Keysym::Page_Up => self.select(selected.saturating_sub(VISIBLE)),
            Keysym::Home => self.select(0),
            Keysym::End => self.select(usize::MAX),
            Keysym::BackSpace if !self.list.query().is_empty() => {
                let mut query = self.list.query().to_string();
                query.pop();
                if self.modifiers.ctrl {
                    let kept = query.trim_end().rfind(char::is_whitespace).map_or(0, |space| space + 1);
                    query.truncate(kept);
                }
                self.search(query);
            }
            _ => {
                let typed = event.utf8.as_deref().unwrap_or_default();
                let command = self.modifiers.ctrl || self.modifiers.alt || self.modifiers.logo;
                let query = format!("{}{typed}", self.list.query());
                // A search doesn't start with a space.
                if !command
                    && !typed.is_empty()
                    && !typed.contains(char::is_control)
                    && !query.trim().is_empty()
                {
                    self.search(query);
                }
            }
        }
    }

    /// What the mouse is on, if there is something.
    fn target(&self, position: (f64, f64)) -> Option<Target> {
        let top = self.popup.as_ref()?.top;
        draw::target(position, self.pause.left()).filter(|target| match *target {
            Target::Clear => self.list.clearable(),
            Target::Pause | Target::Keep | Target::Resume => true,
            Target::Card(row) | Target::Pin(row) | Target::Delete(row) => top + row < self.list.len(),
        })
    }

    /// Show how long the pause lasts, again after each minute.
    fn show_pause(&mut self) {
        self.paint();
        if let Some(Left::Time(left)) = self.pause.left() {
            self.after(Duration::from_secs(left.as_secs().saturating_sub(1) % 60 + 1), Self::show_pause);
        }
    }

    /// The card under the mouse becomes the selected one.
    fn hover(&mut self, target: Option<Target>) {
        let Some(popup) = &mut self.popup else { return };
        let selected = match target {
            Some(Target::Card(row) | Target::Pin(row) | Target::Delete(row)) => popup.top + row,
            _ => popup.selected,
        };
        if (popup.hover, popup.selected) != (target, selected) {
            (popup.hover, popup.selected) = (target, selected);
            self.paint();
        }
    }

    fn click(&mut self, target: Target) {
        let top = self.popup.as_ref().map_or(0, |popup| popup.top);
        match target {
            Target::Card(row) => {
                self.select(top + row);
                self.choose(self.modifiers.shift);
            }
            Target::Pin(row) => self.update(|list| list.toggle_pin(top + row)),
            Target::Delete(row) => self.update(|list| list.remove(top + row)),
            Target::Clear => self.update(|list| Some(list.clear())),
            Target::Pause => self.pause.start(),
            Target::Keep => self.pause.keep(),
            Target::Resume => self.pause.resume(),
        }
        if matches!(target, Target::Pause | Target::Keep | Target::Resume) {
            self.show_pause();
        }
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        self.popup = None; // a screen was unplugged
    }

    fn configure(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        let Some(popup) = &mut self.popup else { return };
        let Some(screen) = popup.screens.iter_mut().find(|screen| screen.layer == *layer) else { return };
        screen.size = (configure.new_size.0 as i32, configure.new_size.1 as i32);
        // One transparent pixel, stretched over the screen.
        let pixel = self.pixels.create_u32_rgba_buffer(0, 0, 0, 0, qh, Quiet);
        layer.wl_surface().attach(Some(&pixel), 0, 0);
        layer.wl_surface().damage_buffer(0, 0, 1, 1);
        screen.viewport.set_destination(screen.size.0, screen.size.1);
        layer.commit();
    }
}

impl KeyboardHandler for App {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: &WlSurface,
        _: u32,
        raw: &[u32],
        _: &[Keysym],
    ) {
        if let Some(popup) = &mut self.popup {
            popup.held = raw.iter().copied().collect();
        }
    }

    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: &WlSurface, _: u32) {
        self.popup = None; // something else took the keyboard
    }

    fn press_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, event: KeyEvent) {
        if let Some(popup) = &mut self.popup {
            popup.held.insert(event.raw_code);
        }
        self.key(&event);
    }

    fn repeat_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, event: KeyEvent) {
        self.repeat(&event);
    }

    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        if let Some(popup) = &mut self.popup {
            popup.held.remove(&event.raw_code);
        }
        self.finish();
    }

    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        modifiers: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
        self.modifiers = modifiers;
    }
}

impl PointerHandler for App {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlPointer,
        events: &[PointerEvent],
    ) {
        for event in events {
            if let (PointerEventKind::Enter { serial }, Some((_, Some(cursor)))) =
                (&event.kind, &self.pointer)
            {
                cursor.set_shape(*serial, Shape::Default);
            }
            let Some(popup) = &self.popup else { return };
            let on_panel = popup.panel.as_ref().is_some_and(|panel| panel.surface == event.surface);
            let screen = popup.screens.iter().position(|screen| *screen.layer.wl_surface() == event.surface);
            let target = if on_panel { self.target(event.position) } else { None };
            if let (PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. }, Some(popup)) =
                (&event.kind, &mut self.popup)
            {
                popup.pointer = screen.map(|screen| (screen, event.position));
            }
            match event.kind {
                PointerEventKind::Enter { .. } if !on_panel => {
                    if let Some(screen) = screen {
                        self.show(screen, event.position);
                    }
                }
                PointerEventKind::Motion { .. } => self.hover(target),
                PointerEventKind::Leave { .. } if on_panel => self.hover(None),
                PointerEventKind::Press { .. } if !on_panel => self.popup = None,
                PointerEventKind::Press { button: BTN_LEFT, .. } => {
                    self.popup.iter_mut().for_each(|popup| popup.pressed = target);
                }
                PointerEventKind::Release { button: BTN_LEFT, .. } => {
                    let pressed = self.popup.as_mut().and_then(|popup| popup.pressed.take());
                    if let Some(target) = target.filter(|_| pressed == target) {
                        self.click(target);
                    }
                }
                PointerEventKind::Axis { vertical, .. } => {
                    let steps = if vertical.value120 != 0 {
                        f64::from(vertical.value120) / 120.0
                    } else {
                        vertical.absolute / 15.0
                    };
                    self.scroll(steps.round() as isize);
                }
                _ => {}
            }
        }
    }
}

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: WlSeat,
        capability: Capability,
    ) {
        self.clipboard.watch(&seat, qh);
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            let events = self.events.clone();
            let repeat = Box::new(|app: &mut App, _: &WlKeyboard, event: KeyEvent| app.repeat(&event));
            self.keyboard = self.seats.get_keyboard_with_repeat(qh, &seat, None, events, repeat).ok();
        }
        if capability == Capability::Pointer && self.pointer.is_none() {
            self.pointer = self.seats.get_pointer(qh, &seat).ok().map(|pointer| {
                let cursor = self.cursors.as_ref().map(|cursors| cursors.get_shape_device(&pointer, qh));
                (pointer, cursor)
            });
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: WlSeat,
        capability: Capability,
    ) {
        match capability {
            Capability::Keyboard => self.keyboard.take().iter().for_each(WlKeyboard::release),
            Capability::Pointer => {
                if let Some((pointer, cursor)) = self.pointer.take() {
                    cursor.iter().for_each(WpCursorShapeDeviceV1::destroy);
                    pointer.release();
                }
            }
            _ => {}
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
}

impl CompositorHandler for App {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: i32) {}
    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: Transform) {}
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: u32) {}
    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &WlOutput) {}
    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &WlOutput) {}
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
}

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

/// For objects whose events don't matter here.
struct Quiet;

impl<I: Proxy> Dispatch2<I, App> for Quiet {
    fn event(&self, _: &mut App, _: &I, _: I::Event, _: &Connection, _: &QueueHandle<App>) {}
}

/// Hears the scale of the screen with this number.
struct Scale(usize);

impl Dispatch2<WpFractionalScaleV1, App> for Scale {
    fn event(
        &self,
        app: &mut App,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
        let wp_fractional_scale_v1::Event::PreferredScale { scale } = event else { return };
        if let Some(screen) = app.popup.as_mut().and_then(|popup| popup.screens.get_mut(self.0)) {
            screen.scale = scale as f32 / 120.0;
            app.paint();
        }
    }
}

delegate_registry!(App);
delegate_dispatch2!(App);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_popup_follows_a_pointer_that_went_away() {
        let origin = Some((0, (100.0, 100.0)));
        assert!(!is_away(origin, (0, (110.0, 90.0))), "a shaky hand");
        assert!(is_away(origin, (0, (100.0, 130.0))));
        assert!(is_away(origin, (1, (100.0, 100.0))), "another screen");
    }
}
