//! Vstack for KDE Plasma on Wayland: watches the clipboard, and shows the history beside the pointer
//! when the shortcut is pressed.

mod bus;
mod clipboard;
mod draw;
mod paste;
mod position;

use std::collections::HashSet;
use std::error::Error;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use bus::{Change, MAX_ITEMS, News};
use clipboard::Clipboard;
use draw::{Painter, VISIBLE, WIDTH};
use paste::Paster;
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
    shift: bool,
    clipboard: Clipboard,
    paster: Paster,
    painter: Painter,
    changes: mpsc::Sender<Change>,
    /// Newest first.
    items: Vec<Item>,
    /// Copies made before the saved history arrived.
    early: Option<Vec<Item>>,
    popup: Option<Popup>,
}

struct Popup {
    opened: Instant,
    /// Invisible, one per screen. They find the pointer and catch clicks beside the popup.
    screens: Vec<Screen>,
    panel: Option<Panel>,
    selected: usize,
    /// The first visible item.
    top: usize,
    /// Keys that are held down.
    held: HashSet<u32>,
    /// Set once an item was chosen. Then only the held keys keep the popup from closing.
    chosen: bool,
    /// How often a held key repeated since we last looked.
    repeats: usize,
}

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
}

impl Drop for Popup {
    fn drop(&mut self) {
        if let Some(panel) = &self.panel {
            panel.viewport.destroy();
            panel.subsurface.destroy();
            panel.surface.destroy();
        }
        for screen in &self.screens {
            screen.viewport.destroy();
            screen.fractional.iter().for_each(WpFractionalScaleV1::destroy);
        }
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let conn = Connection::connect_to_env()?;
    let (globals, queue) = registry_queue_init(&conn)?;
    let qh = queue.handle();
    let mut events: EventLoop<App> = EventLoop::try_new()?;
    WaylandSource::new(conn, queue).insert(events.handle())?;

    let (copies, copied) = channel::channel();
    let (news, heard) = channel::channel();
    let (changes, changed) = mpsc::channel();
    let compositor = CompositorState::bind(&globals, &qh)?;
    let shm = Shm::bind(&globals, &qh)?;
    let mut app = App {
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        seats: SeatState::new(&globals, &qh),
        pool: SlotPool::new((WIDTH * draw::height(VISIBLE) * 4) as usize, &shm)?,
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
        shift: false,
        clipboard: Clipboard::new(&globals, &qh, copies)?,
        paster: Paster::new(&globals, &qh),
        painter: Painter::new(),
        changes,
        items: Vec::new(),
        early: Some(Vec::new()),
        popup: None,
        events: events.handle(),
        qh,
    };
    events.handle().insert_source(copied, |event, (), app| {
        if let channel::Event::Msg(item) = event {
            app.add(item);
        }
    })?;
    events.handle().insert_source(heard, |event, (), app| match event {
        channel::Event::Msg(News::Recent(items)) => app.load(items),
        channel::Event::Msg(News::Pinned(id)) => {
            app.items.iter_mut().filter(|item| item.id == id).for_each(|item| item.pinned = true);
        }
        channel::Event::Msg(News::Open) => app.toggle(),
        channel::Event::Closed => {}
    })?;
    bus::start(changed, news);
    events.run(None, &mut app, |_| {})?;
    Ok(())
}

impl App {
    fn load(&mut self, items: Vec<Item>) {
        self.items = items;
        self.early.take().into_iter().flatten().for_each(|item| self.add(item));
    }

    fn add(&mut self, mut item: Item) {
        if let Some(early) = &mut self.early {
            early.push(item);
            return;
        }
        if let Some(old) = self.items.iter().position(|old| old.formats == item.formats) {
            item = self.items.remove(old);
        }
        let copy = Item {
            id: item.id.clone(),
            text: item.text.clone(),
            pinned: item.pinned,
            formats: item.formats.clone(),
        };
        let _ = self.changes.send(Change::Add(copy));
        self.items.insert(0, item);
        self.items.truncate(MAX_ITEMS);
        if let Some(popup) = self.popup.as_mut().filter(|popup| !popup.chosen) {
            // Keep the same item selected.
            popup.selected = (popup.selected + 1).min(self.items.len() - 1);
            self.reveal();
        }
    }

    fn toggle(&mut self) {
        if self.popup.take().is_some() {
            return;
        }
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
            selected: 0,
            top: 0,
            held: HashSet::new(),
            chosen: false,
            repeats: 0,
        });
        self.after(POINTER_TIMEOUT, |app| {
            let size = app.popup.as_ref().and_then(|popup| popup.screens.first()).map(|screen| screen.size);
            if let Some((width, height)) = size.filter(|size| size.0 > 0) {
                let corner = ((width - WIDTH) / 2 - GAP, (height - draw::height(app.items.len())) / 2);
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
        let size = (WIDTH, draw::height(self.items.len()));
        let (x, y) = position::place(pointer, size, popup.screens[screen].size, GAP);
        subsurface.set_position(x, y);
        let viewport = self.viewporter.get_viewport(&surface, &self.qh, Quiet);
        popup.panel = Some(Panel { surface, subsurface, viewport, screen });
        let opened = popup.opened;
        self.paint();
        if std::env::var_os("VSTACK_DEBUG").is_some() {
            eprintln!("vstack-kde: popup drawn after {:?}", opened.elapsed());
        }
    }

    fn paint(&mut self) {
        let Some(popup) = self.popup.as_ref().filter(|popup| !popup.chosen) else { return };
        let Some(panel) = &popup.panel else { return };
        let screen = &popup.screens[panel.screen];
        let Some(image) = self.painter.paint(&self.items, popup.top, popup.selected, screen.scale) else {
            return;
        };
        let (width, height) = (image.width() as i32, image.height() as i32);
        let buffer = self.pool.create_buffer(width, height, width * 4, wl_shm::Format::Argb8888);
        let Ok((buffer, canvas)) = buffer else {
            eprintln!("vstack-kde: no memory for the popup");
            return;
        };
        for (to, from) in canvas.as_chunks_mut::<4>().0.iter_mut().zip(image.data().as_chunks::<4>().0) {
            *to = [from[2], from[1], from[0], from[3]];
        }
        panel.viewport.set_destination(WIDTH, draw::height(self.items.len()));
        panel.surface.damage_buffer(0, 0, width, height);
        if buffer.attach_to(&panel.surface).is_ok() {
            panel.surface.commit();
            screen.layer.commit(); // the panel changes together with the window it belongs to
        }
    }

    fn select(&mut self, index: usize) {
        let Some(popup) = &mut self.popup else { return };
        let index = index.min(self.items.len().saturating_sub(1));
        if popup.selected != index {
            popup.selected = index;
            self.reveal();
        }
    }

    /// Scroll to the selected item, and draw.
    fn reveal(&mut self) {
        if let Some(popup) = &mut self.popup {
            popup.top = popup.top.clamp((popup.selected + 1).saturating_sub(VISIBLE), popup.selected);
            self.paint();
        }
    }

    fn scroll(&mut self, rows: isize) {
        let Some(popup) = &mut self.popup else { return };
        let last = self.items.len().saturating_sub(VISIBLE);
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
        if self.items.is_empty() {
            return;
        }
        let item = self.items.remove(popup.selected);
        self.clipboard.offer(&item, plain, &self.qh);
        let _ = self.changes.send(Change::Touch(item.id.clone()));
        self.items.insert(0, item);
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

    fn finish(&mut self) {
        if self.popup.take_if(|popup| popup.chosen && popup.held.is_empty()).is_some() {
            let _ = self.events.insert_source(Timer::from_duration(FOCUS_DELAY), |_, (), app| {
                app.paster.paste();
                TimeoutAction::Drop
            });
        }
    }

    fn repeat(&mut self, key: Keysym) {
        if let Some(popup) = &mut self.popup {
            popup.repeats += 1;
        }
        if !matches!(key, Keysym::Return | Keysym::KP_Enter) {
            self.key(key);
        }
    }

    fn key(&mut self, key: Keysym) {
        let Some(popup) = self.popup.as_ref().filter(|popup| !popup.chosen) else { return };
        let selected = popup.selected;
        match key {
            Keysym::Escape => self.popup = None,
            Keysym::Return | Keysym::KP_Enter => self.choose(self.shift),
            Keysym::Down => self.select(selected + 1),
            Keysym::Up => self.select(selected.saturating_sub(1)),
            Keysym::Page_Down => self.select(selected + VISIBLE),
            Keysym::Page_Up => self.select(selected.saturating_sub(VISIBLE)),
            Keysym::Home => self.select(0),
            Keysym::End => self.select(usize::MAX),
            _ => {}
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
        self.key(event.keysym);
    }

    fn repeat_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, event: KeyEvent) {
        self.repeat(event.keysym);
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
        self.shift = modifiers.shift;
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
            let row = on_panel.then(|| draw::card_at(event.position.1)).flatten();
            let index = row.map(|row| popup.top + row).filter(|&index| index < self.items.len());
            match event.kind {
                PointerEventKind::Enter { .. } if !on_panel => {
                    let screens = &popup.screens;
                    let screen =
                        screens.iter().position(|screen| *screen.layer.wl_surface() == event.surface);
                    if let Some(screen) = screen {
                        self.show(screen, event.position);
                    }
                }
                PointerEventKind::Motion { .. } => {
                    if let Some(index) = index {
                        self.select(index);
                    }
                }
                PointerEventKind::Press { .. } if !on_panel => self.popup = None,
                PointerEventKind::Release { button: BTN_LEFT, .. } => {
                    if let Some(index) = index {
                        self.select(index);
                        self.choose(self.shift);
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
            let repeat = Box::new(|app: &mut App, _: &WlKeyboard, event: KeyEvent| app.repeat(event.keysym));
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
