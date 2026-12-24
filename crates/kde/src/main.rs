//! Vstack for KDE Plasma on Wayland: watches the clipboard, and shows the history beside the pointer
//! when the shortcut is pressed.

mod bus;
mod clipboard;
mod honey;
mod kind;
mod list;
mod look;
mod motion;
mod paint;
mod paste;
mod pause;
mod position;
mod preview;
mod queue;
mod state;

use std::cell::RefCell;
use std::collections::{BTreeSet, HashSet};
use std::error::Error;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use bus::{News, Request};
use clipboard::Clipboard;
use kind::{Kind, Tab, color_values};
use list::List;
use look::{ACTIONS, Action, Face, Look, MARGIN, Scene, Target, VISIBLE};
use motion::Tween;
use paint::{Area, Canvas, Fonts};
use paste::Paster;
use pause::{Left, Pause};
use preview::Preview;
use queue::Change;
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState, FrameCallbackData, Region};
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
use smithay_client_toolkit::reexports::protocols::ext::background_effect::v1::client::{
    ext_background_effect_manager_v1::{self, Capability as Effect, ExtBackgroundEffectManagerV1},
    ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
};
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
use smithay_client_toolkit::seat::pointer::{
    AxisScroll, BTN_LEFT, PointerEvent, PointerEventKind, PointerHandler,
};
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
/// What a scroll wheel does to the preview, per step.
const WHEEL: f32 = 78.0;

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
    fonts: RefCell<Fonts>,
    effects: Option<ExtBackgroundEffectManagerV1>,
    /// Whether KDE blurs what is behind the panels.
    blur: bool,
    requests: mpsc::Sender<Request>,
    /// The number of the latest search.
    searches: Arc<AtomicU64>,
    list: List,
    popup: Option<Popup>,
    /// Whether the fonts were used before.
    warm: bool,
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
    /// The chosen action, while actions are shown instead of the list.
    action: Option<usize>,
    side: Side,
    look: Look,
    /// Keys that are held down.
    held: HashSet<u32>,
    /// Set once an item was chosen. Then only the held keys keep the popup from closing.
    chosen: bool,
    /// The chosen item still has to be loaded, to be pasted like this.
    loading: Option<(String, Paste)>,
    /// What the mouse is on, and where its button went down.
    hover: Option<Spot>,
    pressed: Option<Spot>,
    /// How often a held key repeated since we last looked.
    repeats: usize,
}

/// The preview beside the list.
struct Side {
    open: bool,
    panel: Option<Surface>,
    /// From 0 to 1 while it opens.
    progress: Tween,
    /// The visible clip that it came out of.
    row: usize,
    mirrored: bool,
    /// How far it is from its usual place, because it was dragged or didn't fit on the screen.
    offset: (f32, f32),
    /// Where the mouse holds it.
    grip: Option<(f64, f64)>,
    /// The item it shows, and the selected lines.
    id: String,
    lines: BTreeSet<usize>,
    scroll: (f32, f32),
    /// The full item, if the list only has its start.
    full: Option<Item>,
    /// What was drawn inside, while only the shape changes.
    drawn: RefCell<Option<Canvas>>,
}

/// How to paste an item.
#[derive(Clone, Debug, PartialEq)]
enum Paste {
    Rich,
    Plain,
    /// Something else instead, made from the item.
    Text(String),
    /// Changed, once its full text is there.
    Special,
}

/// What the mouse can be on.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Spot {
    List(Target),
    Side(preview::Target),
}

/// A screen, and a point on it.
type Place = (usize, (f64, f64));

struct Screen {
    layer: LayerSurface,
    viewport: WpViewport,
    fractional: Option<WpFractionalScaleV1>,
    /// Blurs what is behind the panels. They have no blur of their own: KDE only looks at windows.
    effect: Option<ExtBackgroundEffectSurfaceV1>,
    size: (i32, i32),
    scale: f32,
}

/// A picture on top of a screen.
struct Surface {
    surface: WlSurface,
    subsurface: WlSubsurface,
    viewport: WpViewport,
}

impl Drop for Surface {
    fn drop(&mut self) {
        self.viewport.destroy();
        self.subsurface.destroy();
        self.surface.destroy();
    }
}

struct Panel {
    surface: Surface,
    screen: usize,
    place: (i32, i32),
    /// Something changed since it was drawn.
    stale: bool,
    /// Whether KDE still has to show the last picture. The next one waits for that.
    waiting: bool,
    /// What was moving in the last picture.
    list_moved: bool,
    side_moved: bool,
}

impl Drop for Popup {
    fn drop(&mut self) {
        (self.side.panel, self.panel) = (None, None); // before the window they belong to
        for screen in &self.screens {
            screen.effect.iter().for_each(ExtBackgroundEffectSurfaceV1::destroy);
            screen.viewport.destroy();
            screen.fractional.iter().for_each(WpFractionalScaleV1::destroy);
        }
    }
}

impl Side {
    fn new(now: Instant) -> Self {
        Self {
            open: false,
            panel: None,
            progress: Tween::still(0.0, now),
            row: 0,
            mirrored: false,
            offset: (0.0, 0.0),
            grip: None,
            id: String::new(),
            lines: BTreeSet::new(),
            scroll: (0.0, 0.0),
            full: None,
            drawn: RefCell::default(),
        }
    }
}

/// Whether the user turned animations off in System Settings.
fn is_calm() -> bool {
    let config = std::env::var_os("XDG_CONFIG_HOME").map(Into::into);
    let Some(folder) = config.or_else(|| Some(std::env::home_dir()?.join(".config"))) else { return false };
    let settings = std::fs::read_to_string(folder.join("kdeglobals")).unwrap_or_default();
    let factor = settings.lines().find_map(|line| line.strip_prefix("AnimationDurationFactor="));
    factor.and_then(|factor| factor.trim().parse::<f32>().ok()) == Some(0.0)
}

/// The text of an item, changed in the way that suits it.
fn special(text: &str, kind: Kind) -> String {
    match kind {
        Kind::Text => text.to_uppercase(),
        Kind::Code(_) => text.split_whitespace().collect::<Vec<_>>().join(" "),
        Kind::Link => {
            let link = text.trim();
            link.strip_prefix("https://").or(link.strip_prefix("http://")).unwrap_or(link).to_string()
        }
        Kind::Color(color) => color_values(color)[1].clone(),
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
        pool: SlotPool::new(1 << 22, &shm)?,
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
        fonts: RefCell::new(Fonts::new()),
        effects: globals.bind(&qh, 1..=1, Effects).ok(),
        blur: false,
        requests,
        searches: searches.clone(),
        list: List::default(),
        popup: None,
        warm: false,
        events: events.handle(),
        qh,
    };
    events.handle().insert_source(copied, |event, (), app| {
        if let channel::Event::Msg(item) = event {
            let name = app.paster.app_name();
            app.update(|list| Some(list.add(item)));
            app.update(|list| list.copied_from(name));
        }
    })?;
    events.handle().insert_source(heard, |event, (), app| match event {
        channel::Event::Msg(News::Recent(items)) => {
            app.update(|list| {
                list.load(items);
                None
            });
            app.warm_up();
        }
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
        channel::Event::Msg(News::Loaded(id, item)) => app.loaded(&id, item),
        channel::Event::Msg(News::Origins(origins)) => app.update(|list| {
            list.learn(origins);
            None
        }),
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

    /// Draw once for nobody. Loading the fonts takes long, and the first popup shouldn't wait for it.
    fn warm_up(&mut self) {
        if std::mem::replace(&mut self.warm, true) {
            return;
        }
        let now = Instant::now();
        // Something in every font, whatever was copied.
        let sample =
            Item { id: String::new(), text: "Aa مرحبا".into(), pinned: true, formats: Vec::new() };
        let items = (0..VISIBLE - 1).filter_map(|index| self.list.get(index));
        let rows: Vec<Face> = items.chain([&sample]).map(|item| self.face(item)).collect();
        let sample_face = Face { kind: Kind::Code(kind::Language::Other), ..self.face(&sample) };
        let scene = Scene {
            rows,
            top: 0,
            selected: 0,
            pinned: false,
            query: "",
            tab: Tab::All,
            empty: false,
            clearable: true,
            pause: None,
            hover: None,
            action: None,
        };
        let fonts = &mut self.fonts.borrow_mut();
        let mut look = Look::new(true, now);
        look.follow(&scene, now);
        look.paint(&scene, fonts, self.blur, false, 1.0, now);
        let preview = Preview {
            face: &sample_face,
            text: &sample.text,
            partial: false,
            lines: &BTreeSet::new(),
            scroll: (0.0, 0.0),
            hover: None,
            mirrored: false,
        };
        preview.paint(fonts, 1.0, 0, self.blur, 1.0, &mut None);
    }

    /// Show what matches, first from the recent items and then also from the full history.
    fn search(&mut self, query: String) {
        let number = self.searches.fetch_add(1, Ordering::Relaxed) + 1;
        if !query.trim().is_empty() {
            let _ = self.requests.send(Request::Search(number, query.clone()));
        }
        self.list.search(query);
        self.start_over();
    }

    fn show_tab(&mut self, tab: Tab) {
        self.list.show_tab(tab);
        self.start_over();
    }

    fn start_over(&mut self) {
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
                    let now = Instant::now();
                    (popup.side, popup.panel) = (Side::new(now), None);
                    (popup.hover, popup.pressed) = (None, None);
                    popup.look = Look::new(is_calm(), now);
                    self.show(screen, pointer);
                }
                None => self.popup = None,
            }
            return;
        }
        self.list.show_tab(Tab::All);
        self.search(String::new());
        let outputs: Vec<_> = self.outputs.outputs().collect();
        let screens = outputs.iter().enumerate().map(|(index, output)| {
            let surface = self.compositor.create_surface(&self.qh);
            let viewport = self.viewporter.get_viewport(&surface, &self.qh, Quiet);
            let scales = self.scales.as_ref();
            let fractional =
                scales.map(|scales| scales.get_fractional_scale(&surface, &self.qh, Scale(index)));
            let effects = self.effects.as_ref();
            let effect = effects.map(|effects| effects.get_background_effect(&surface, &self.qh, Quiet));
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
            Screen { layer, viewport, fractional, effect, size: (0, 0), scale: 1.0 }
        });
        let now = Instant::now();
        self.popup = Some(Popup {
            opened: now,
            screens: screens.collect(),
            panel: None,
            origin: None,
            pointer: None,
            selected: 0,
            top: 0,
            action: None,
            side: Side::new(now),
            look: Look::new(is_calm(), now),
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
                let panel = app.scene().map_or(0.0, |scene| scene.height()) as i32;
                let corner = ((width - look::WIDTH as i32) / 2 - GAP, (height - panel) / 2);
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

    /// What the list shows now.
    fn scene(&self) -> Option<Scene<'_>> {
        let popup = self.popup.as_ref()?;
        let items = (popup.top..self.list.len()).take(VISIBLE).filter_map(|index| self.list.get(index));
        let selected = self.list.get(popup.selected);
        Some(Scene {
            rows: items.map(|item| self.face(item)).collect(),
            top: popup.top,
            selected: popup.selected - popup.top,
            pinned: selected.is_some_and(|item| item.pinned),
            query: self.list.query(),
            tab: self.list.tab(),
            empty: self.list.is_unused(),
            clearable: self.list.clearable(),
            pause: self.pause.left(),
            hover: if let Some(Spot::List(target)) = popup.hover { Some(target) } else { None },
            action: popup.action.filter(|_| selected.is_some()),
        })
    }

    fn face(&self, item: &Item) -> Face {
        let (app, used_at) = self.list.origin(&item.id);
        Face::new(item, self.list.kind(item), app, used_at)
    }

    fn create_surface(&self, parent: &WlSurface) -> Surface {
        let (subsurface, surface) = self.subcompositor.create_subsurface(parent.clone(), &self.qh);
        let viewport = self.viewporter.get_viewport(&surface, &self.qh, Quiet);
        Surface { surface, subsurface, viewport }
    }

    /// Put the panel beside the pointer. Does nothing if it is already there.
    fn show(&mut self, screen: usize, pointer: (f64, f64)) {
        let Some(popup) = self.popup.as_ref().filter(|popup| popup.panel.is_none()) else { return };
        let surface = self.create_surface(popup.screens[screen].layer.wl_surface());
        let height = self.scene().map_or(0.0, |scene| scene.height());
        let size = (look::WIDTH as i32, height as i32);
        let place = position::place(pointer, size, popup.screens[screen].size, GAP);
        let Some(popup) = &mut self.popup else { return };
        let first = popup.origin.is_none();
        popup.panel = Some(Panel {
            surface,
            screen,
            place,
            stale: true,
            waiting: false,
            list_moved: false,
            side_moved: false,
        });
        popup.origin = Some((screen, pointer));
        let opened = popup.opened;
        self.paint();
        if first && std::env::var_os("VSTACK_DEBUG").is_some() {
            eprintln!("vstack-kde: popup drawn after {:?}", opened.elapsed());
        }
    }

    /// Something changed. Shows it at once, or right after the picture that is on its way.
    fn paint(&mut self) {
        let Some(popup) = self.popup.as_mut().filter(|popup| !popup.chosen) else { return };
        let Some(panel) = &mut popup.panel else { return };
        panel.stale = true;
        if !panel.waiting {
            self.draw();
        }
    }

    fn draw(&mut self) {
        let now = Instant::now();
        self.follow_selection(now);
        let (Some(scene), Some(popup)) = (self.scene(), &self.popup) else { return };
        let Some(panel) = &popup.panel else { return };
        let (height, scale) = (scene.height(), popup.screens[panel.screen].scale);
        let mut look = popup.look.clone();
        let list = if panel.stale || panel.list_moved {
            look.follow(&scene, now);
            look.paint(&scene, &mut self.fonts.borrow_mut(), self.blur, popup.side.open, scale, now)
        } else {
            None
        };
        let side = scene.rows.get(scene.selected).and_then(|face| self.paint_side(face, scale, now));

        let Some(popup) = &mut self.popup else { return };
        popup.look = look;
        let side = side.map(|(image, scroll)| {
            popup.side.scroll = scroll;
            image
        });
        let Some(panel) = &mut popup.panel else { return };
        let screen = &popup.screens[panel.screen];
        let shown = popup.look.height(now);
        // It may have grown since it was opened.
        let y = (panel.place.1 as f32).min(screen.size.1 as f32 - shown).max(0.0).round();
        let corner = (panel.place.0 as f32, y);
        let mut regions: Vec<Area> = vec![paint::area(corner.0, corner.1, look::WIDTH, shown)];
        if let Some(image) = &list {
            let input = paint::area(0.0, 0.0, look::WIDTH, height);
            attach(&mut self.pool, &self.compositor, &panel.surface, image, corner, input);
        }
        let progress = popup.side.progress.at(now);
        if let Some(surface) = &popup.side.panel {
            if progress <= 0.0 && !popup.side.open {
                popup.side.panel = None;
            } else {
                let edge = if popup.side.mirrored { 0.0 } else { look::WIDTH };
                let amount = (progress * 1.15).min(1.0);
                let (x, y) = popup.side.offset;
                let place = (corner.0 + edge + x * amount, corner.1 + y * amount);
                let window = preview::window(popup.side.mirrored);
                if let Some(image) = &side {
                    let input = if popup.side.open { window } else { paint::area(0.0, 0.0, 0.0, 0.0) };
                    attach(&mut self.pool, &self.compositor, surface, image, place, input);
                }
                if progress >= 1.0 {
                    let place = paint::area(place.0 + window.x, place.1, window.w, window.h);
                    regions.push(place);
                }
            }
        }
        if let (Some(effect), Ok(region)) = (&screen.effect, Region::new(&self.compositor)) {
            regions.into_iter().for_each(|area| add_rounded(&region, area));
            effect.set_blur_region(Some(region.wl_region()));
        }
        if std::env::var_os("VSTACK_DEBUG").is_some() {
            eprintln!("vstack-kde: picture drawn in {:?}", now.elapsed());
        }
        panel.list_moved = popup.look.moves(now);
        panel.side_moved = popup.side.progress.moves(now);
        (panel.stale, panel.waiting) = (false, true);
        let surface = &panel.surface.surface;
        surface.frame(&self.qh, FrameCallbackData(surface.clone()));
        surface.commit();
        screen.layer.commit(); // the panels change together with the window they belong to
    }

    /// The picture of the preview if it is visible, and how far it is scrolled.
    fn paint_side(&self, face: &Face, scale: f32, now: Instant) -> Option<(Canvas, (f32, f32))> {
        let popup = self.popup.as_ref()?;
        let (panel, side) = (popup.panel.as_ref()?, &popup.side);
        if side.panel.is_none() || !(panel.stale || panel.side_moved) {
            return None;
        }
        let fonts = &mut self.fonts.borrow_mut();
        let mut preview = self.preview(face)?;
        let extent = preview.extent(fonts, scale);
        preview.scroll = (preview.scroll.0.clamp(0.0, extent.0), preview.scroll.1.clamp(0.0, extent.1));
        let mut drawn = side.drawn.borrow_mut();
        if panel.stale {
            *drawn = None;
        }
        let progress = side.progress.at(now);
        let image = preview.paint(fonts, progress, side.row, self.blur, scale, &mut drawn)?;
        Some((image, preview.scroll))
    }

    fn preview<'a>(&'a self, face: &'a Face) -> Option<Preview<'a>> {
        let popup = self.popup.as_ref()?;
        let item = self.list.get(popup.selected)?;
        let full = popup.side.full.as_ref().filter(|full| full.id == item.id);
        Some(Preview {
            face,
            text: &full.unwrap_or(item).text,
            partial: full.is_none() && item.formats.is_empty(),
            lines: &popup.side.lines,
            scroll: popup.side.scroll,
            hover: if let Some(Spot::Side(target)) = popup.hover { Some(target) } else { None },
            mirrored: popup.side.mirrored,
        })
    }

    /// The preview shows the selected item. If only its start is known, ask for the rest.
    fn follow_selection(&mut self, now: Instant) {
        let Some(popup) = &mut self.popup else { return };
        let Some(item) = self.list.get(popup.selected) else {
            popup.side = Side::new(now); // nothing is left to show
            return;
        };
        if popup.side.open && popup.side.id != item.id {
            popup.side.id.clone_from(&item.id);
            popup.side.lines.clear();
            (popup.side.scroll, popup.side.full) = ((0.0, 0.0), None);
            if item.formats.is_empty() {
                let _ = self.requests.send(Request::Get(item.id.clone()));
            }
        }
    }

    /// Open or close the preview.
    fn show_side(&mut self, open: bool) {
        let now = Instant::now();
        let calm = is_calm();
        let Some(popup) = self.popup.as_ref().filter(|popup| popup.panel.is_some()) else { return };
        if popup.side.open == open || self.list.len() == 0 {
            return;
        }
        let Some(panel) = &popup.panel else { return };
        let screen = &popup.screens[panel.screen];
        let new = popup.side.panel.is_none().then(|| {
            let surface = self.create_surface(screen.layer.wl_surface());
            surface.subsurface.place_below(&panel.surface.surface); // its shadow doesn't fall on the list
            surface
        });
        let size = (screen.size.0 as f32, screen.size.1 as f32);
        let height = self.scene().map_or(0.0, |scene| scene.height());
        let corner = (panel.place.0 as f32, (panel.place.1 as f32).min(size.1 - height).max(0.0));
        let Some(popup) = &mut self.popup else { return };
        let side = &mut popup.side;
        side.open = open;
        if let Some(surface) = new {
            side.panel = Some(surface);
            side.row = popup.selected - popup.top;
            side.id.clear();
            let needed = preview::GAP + preview::WIDTH;
            let (left, right) = (corner.0, size.0 - corner.0 - look::WIDTH);
            side.mirrored = right < needed && left > right;
            // What is missing on that side, and below.
            let missing = (needed - if side.mirrored { left } else { right }).max(0.0);
            let y = (size.1 - look::FULL).max(0.0).min(corner.1) - corner.1;
            side.offset = (if side.mirrored { missing } else { -missing }, y);
        }
        let how = if open { 380.0 } else { 200.0 };
        side.progress.go(if open { 1.0 } else { 0.0 }, now, (if calm { 0.0 } else { how }, motion::LINEAR));
        self.paint();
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
        let Some(popup) = self.popup.as_mut().filter(|popup| popup.action.is_none()) else { return };
        let last = self.list.len().saturating_sub(VISIBLE);
        let top = popup.top.saturating_add_signed(rows).min(last);
        if top != popup.top {
            popup.top = top;
            if !popup.side.open {
                popup.selected = popup.selected.clamp(top, top + VISIBLE - 1);
            } else {
                // The preview keeps its clip, so the list stays where that is visible.
                popup.top = top.clamp((popup.selected + 1).saturating_sub(VISIBLE), popup.selected);
            }
            self.paint();
        }
    }

    /// Paste the selected item. The popup disappears now, but stays until every key is released:
    /// they would reach the app, and turn Ctrl+V into something else.
    fn choose(&mut self, how: Paste) {
        let Some(popup) = self.popup.as_mut().filter(|popup| !popup.chosen) else { return };
        let Some(item) = self.list.get(popup.selected).cloned() else { return };
        popup.chosen = true;
        popup.side.panel = None;
        if let Some(panel) = &popup.panel {
            let screen = &popup.screens[panel.screen];
            screen.effect.iter().for_each(|effect| effect.set_blur_region(None));
            panel.surface.surface.attach(None, 0, 0);
            panel.surface.surface.commit();
            screen.layer.commit();
        }
        if item.formats.is_empty() {
            // Found in the full history: its contents are still in the daemon.
            let _ = self.requests.send(Request::Get(item.id.clone()));
            popup.loading = Some((item.id, how));
        } else {
            self.offer(item, how);
        }
        self.give_up_later();
        self.finish();
    }

    /// Put an item on the clipboard, and at the top of the list.
    fn offer(&mut self, item: Item, how: Paste) {
        let text = match &how {
            Paste::Text(text) => Some(text.clone()),
            Paste::Special => Some(special(&item.text, self.list.kind(&item))),
            Paste::Rich | Paste::Plain => None,
        };
        match text {
            Some(text) => {
                let changed = Item { text, formats: Vec::new(), ..item.clone() };
                self.clipboard.offer(&changed, true, &self.qh);
            }
            None => self.clipboard.offer(&item, how == Paste::Plain, &self.qh),
        }
        let _ = self.requests.send(Request::Change(self.list.touch(item)));
    }

    fn act(&mut self, action: Action) {
        let Some(popup) = &mut self.popup else { return };
        let selected = popup.selected;
        match action {
            Action::Special => self.choose(Paste::Special),
            Action::Plain => self.choose(Paste::Plain),
            Action::Pin => {
                popup.action = None;
                self.update(|list| list.toggle_pin(selected));
            }
            Action::Delete => {
                popup.action = None;
                self.update(|list| list.remove(selected));
            }
        }
    }

    fn show_actions(&mut self, show: bool) {
        self.show_side(false);
        let Some(popup) = self.popup.as_mut().filter(|_| self.list.len() > 0) else { return };
        popup.action = show.then_some(0);
        popup.hover = None;
        self.paint();
    }

    /// Paste what is selected in the preview, or everything.
    fn choose_side(&mut self) {
        let Some(popup) = &self.popup else { return };
        let Some(item) = self.list.get(popup.selected) else { return };
        let full = popup.side.full.as_ref().filter(|full| full.id == item.id).unwrap_or(item);
        let chosen = |index| popup.side.open && popup.side.lines.contains(&index);
        let lines = full.text.lines().enumerate().filter(|&(index, _)| chosen(index));
        let lines: Vec<&str> = lines.map(|(_, line)| line).collect();
        let how = if lines.is_empty() { Paste::Rich } else { Paste::Text(lines.join("\n")) };
        self.choose(how);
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

    /// An item arrived from the full history, or it couldn't be loaded.
    fn loaded(&mut self, id: &str, item: Option<Item>) {
        let Some(popup) = &mut self.popup else { return };
        if let Some((_, how)) = popup.loading.take_if(|(waiting, _)| waiting == id) {
            let Some(item) = item else {
                self.popup = None;
                bus::notify("That copy could not be loaded.");
                return;
            };
            self.offer(item, how);
            self.finish();
        } else if popup.side.id == id {
            popup.side.full = item;
            self.paint();
        }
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
        let (selected, side) = (popup.selected, popup.side.open);
        if self.modifiers.ctrl && event.raw_code == KEY_P {
            if !self.modifiers.shift {
                return self.update(|list| list.toggle_pin(selected));
            }
            let paused = self.pause.left().is_some();
            return self.click(Target::from_pause(paused));
        }
        if let Some(action) = popup.action {
            return self.action_key(event, action);
        }
        let no_query = self.list.query().is_empty();
        match event.keysym {
            Keysym::Escape if side => self.show_side(false),
            Keysym::Escape => self.popup = None,
            Keysym::Return | Keysym::KP_Enter if self.modifiers.shift => self.choose(Paste::Plain),
            Keysym::Return | Keysym::KP_Enter => self.choose_side(),
            Keysym::Delete | Keysym::KP_Delete => self.update(|list| list.remove(selected)),
            Keysym::Down => self.select(selected + 1),
            Keysym::Up => self.select(selected.saturating_sub(1)),
            Keysym::Right if no_query => self.show_side(true),
            Keysym::Left if no_query => self.show_side(false),
            // Not in the design, which only has the mouse for this.
            Keysym::Tab | Keysym::ISO_Left_Tab if self.modifiers.ctrl => {
                let tab = Tab::ALL.iter().position(|&tab| tab == self.list.tab()).unwrap_or(0);
                let step = if self.modifiers.shift { Tab::ALL.len() - 1 } else { 1 };
                self.show_tab(Tab::ALL[(tab + step) % Tab::ALL.len()]);
            }
            Keysym::Tab => self.show_actions(true),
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

    /// While actions are shown.
    fn action_key(&mut self, event: &KeyEvent, action: usize) {
        let to = |app: &mut Self, action: usize| {
            if let Some(popup) = &mut app.popup {
                popup.action = Some(action);
                app.paint();
            }
        };
        match event.keysym {
            Keysym::Escape | Keysym::Left | Keysym::BackSpace | Keysym::Tab => self.show_actions(false),
            Keysym::Return | Keysym::KP_Enter if self.modifiers.shift => self.act(Action::Plain),
            Keysym::Return | Keysym::KP_Enter => self.act(ACTIONS[action]),
            Keysym::Delete | Keysym::KP_Delete => self.act(Action::Delete),
            Keysym::Down => to(self, (action + 1) % ACTIONS.len()),
            Keysym::Up => to(self, (action + ACTIONS.len() - 1) % ACTIONS.len()),
            _ if event.raw_code == KEY_P => self.act(Action::Pin),
            _ => {}
        }
    }

    /// What the mouse is on, if there is something. `position` is on the picture of a panel.
    fn spot(&self, surface: &WlSurface, position: (f64, f64)) -> Option<Spot> {
        let popup = self.popup.as_ref()?;
        let from = |origin: (f32, f32)| (position.0 - f64::from(origin.0), position.1 - f64::from(origin.1));
        if popup.panel.as_ref().is_some_and(|panel| panel.surface.surface == *surface) {
            return self.scene()?.target(from((MARGIN.0, MARGIN.1))).map(Spot::List);
        }
        let mirrored = popup.side.mirrored;
        let ((_, _), origin) = preview::picture(mirrored);
        let face = self.face(self.list.get(popup.selected)?);
        let position = from((origin.0 + preview::window(mirrored).x, origin.1));
        self.preview(&face)?.target(position).map(Spot::Side)
    }

    /// Show how long the pause lasts, again after each minute.
    fn show_pause(&mut self) {
        self.paint();
        if let Some(Left::Time(left)) = self.pause.left() {
            self.after(Duration::from_secs(left.as_secs().saturating_sub(1) % 60 + 1), Self::show_pause);
        }
    }

    /// The clip under the mouse becomes the selected one, unless the preview is open.
    fn hover(&mut self, spot: Option<Spot>) {
        let Some(popup) = &mut self.popup else { return };
        let (selected, action) = match spot {
            Some(Spot::List(Target::Row(row) | Target::Side(row) | Target::More(row)))
                if !popup.side.open =>
            {
                (popup.top + row, popup.action)
            }
            Some(Spot::List(Target::Action(action))) => (popup.selected, Some(action)),
            _ => (popup.selected, popup.action),
        };
        if (popup.hover, popup.selected, popup.action) != (spot, selected, action) {
            (popup.hover, popup.selected, popup.action) = (spot, selected, action);
            self.paint();
        }
    }

    /// The mouse holds the preview at its header.
    fn drag(&mut self, position: (f64, f64)) {
        let Some(popup) = &mut self.popup else { return };
        let Some(panel) = &popup.panel else { return };
        let (side, size) = (&mut popup.side, popup.screens[panel.screen].size);
        let Some(grip) = side.grip else { return };
        let edge = panel.place.0 as f32 + if side.mirrored { 0.0 } else { look::WIDTH };
        let left = edge + preview::window(side.mirrored).x;
        let shown = popup.look.height(Instant::now());
        let top = (panel.place.1 as f32).min(size.1 as f32 - shown).max(0.0).round();
        // The header has to stay on the screen.
        let within = |value: f32, start: f32, length: f32, screen: i32| {
            value.clamp(-start - length + 100.0, (screen as f32 - start - 62.0).max(0.0))
        };
        let x = within(side.offset.0 + (position.0 - grip.0) as f32, left, preview::WIDTH, size.0);
        let y = (side.offset.1 + (position.1 - grip.1) as f32).clamp(-top, size.1 as f32 - top - 62.0);
        side.offset = (x.round(), y.round());
        self.paint();
    }

    fn click(&mut self, target: Target) {
        let Some(popup) = &self.popup else { return };
        let (top, selected, side) = (popup.top, popup.selected, popup.side.open);
        let how = if self.modifiers.shift { Paste::Plain } else { Paste::Rich };
        match target {
            // With the preview open, the first click only shows the clip there.
            Target::Row(row) if side && top + row != selected => self.select(top + row),
            Target::Row(row) => {
                self.select(top + row);
                self.choose(how);
            }
            Target::Side(row) => {
                self.select(top + row);
                self.show_side(!(side && top + row == selected));
            }
            Target::More(row) => {
                self.select(top + row);
                self.show_actions(true);
            }
            Target::Tab(tab) => self.show_tab(Tab::ALL[tab]),
            Target::Clear => self.update(|list| Some(list.clear())),
            Target::Pause => self.pause.start(),
            Target::Keep => self.pause.keep(),
            Target::Resume => self.pause.resume(),
            Target::Paste => self.choose(how),
            Target::Preview => self.show_side(!side),
            Target::Actions => self.show_actions(true),
            Target::Back => self.show_actions(false),
            Target::Action(action) => self.act(ACTIONS[action]),
        }
        if matches!(target, Target::Pause | Target::Keep | Target::Resume) {
            self.show_pause();
        }
    }

    fn click_side(&mut self, target: preview::Target) {
        let Some(popup) = &mut self.popup else { return };
        match target {
            preview::Target::Header => {}
            preview::Target::Close => self.show_side(false),
            preview::Target::Paste => self.choose_side(),
            preview::Target::Line(line) => {
                if !popup.side.lines.remove(&line) {
                    popup.side.lines.insert(line);
                }
                self.paint();
            }
            preview::Target::Clear => {
                popup.side.lines.clear();
                self.paint();
            }
            preview::Target::Value(index) => {
                let kind = self.list.get(popup.selected).map(|item| self.list.kind(item));
                if let Some(Kind::Color(color)) = kind {
                    self.choose(Paste::Text(color_values(color)[index].clone()));
                }
            }
        }
    }
}

/// Show a picture, with its origin at a place on the screen. The mouse only notices `input`.
fn attach(
    pool: &mut SlotPool,
    compositor: &CompositorState,
    to: &Surface,
    image: &Canvas,
    place: (f32, f32),
    input: Area,
) {
    let (width, height) = (image.map.width() as i32, image.map.height() as i32);
    let Ok((buffer, canvas)) = pool.create_buffer(width, height, width * 4, wl_shm::Format::Argb8888) else {
        eprintln!("vstack-kde: no memory for the popup");
        return;
    };
    for (to, from) in canvas.as_chunks_mut::<4>().0.iter_mut().zip(image.map.data().as_chunks::<4>().0) {
        *to = [from[2], from[1], from[0], from[3]];
    }
    let place = (place.0 - image.origin.0, place.1 - image.origin.1);
    to.subsurface.set_position(place.0.round() as i32, place.1.round() as i32);
    let logical = |pixels: i32| (pixels as f32 / image.scale).round() as i32;
    to.viewport.set_destination(logical(width), logical(height));
    if let Ok(region) = Region::new(compositor) {
        let (x, y) = (input.x + image.origin.0, input.y + image.origin.1);
        region.add(x as i32, y as i32, input.w as i32, input.h as i32);
        to.surface.set_input_region(Some(region.wl_region()));
    }
    to.surface.damage_buffer(0, 0, width, height);
    if buffer.attach_to(&to.surface).is_ok() {
        to.surface.commit();
    }
}

/// Regions only have straight edges, so the corners are made of thin strips.
fn add_rounded(region: &Region, area: Area) {
    let (x, y) = (area.x.round() as i32, area.y.round() as i32);
    let (width, height) = (area.w.round() as i32, area.h.round() as i32);
    let radius = look::RADIUS as i32;
    if height < 2 * radius {
        return;
    }
    region.add(x, y + radius, width, height - 2 * radius);
    for row in 0..radius {
        let up = (radius - row) as f32 - 0.5;
        let r = radius as f32;
        let inset = (r - (r * r - up * up).sqrt()).ceil() as i32;
        region.add(x + inset, y + row, width - 2 * inset, 1);
        region.add(x + inset, y + height - 1 - row, width - 2 * inset, 1);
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
            let is_on = |panel: Option<&Surface>| panel.is_some_and(|panel| panel.surface == event.surface);
            let on_side = is_on(popup.side.panel.as_ref());
            let on_panel = on_side || is_on(popup.panel.as_ref().map(|panel| &panel.surface));
            let screen = popup.screens.iter().position(|screen| *screen.layer.wl_surface() == event.surface);
            let target = if on_panel { self.spot(&event.surface, event.position) } else { None };
            if let (PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. }, Some(popup)) =
                (&event.kind, &mut self.popup)
            {
                popup.pointer = screen.map(|screen| (screen, event.position));
            }
            let dragged = self.popup.as_ref().is_some_and(|popup| popup.side.grip.is_some());
            match event.kind {
                PointerEventKind::Enter { .. } if !on_panel => {
                    if let Some(screen) = screen {
                        self.show(screen, event.position);
                    }
                }
                PointerEventKind::Motion { .. } if dragged => self.drag(event.position),
                PointerEventKind::Motion { .. } => self.hover(target),
                PointerEventKind::Leave { .. } if on_panel && !dragged => self.hover(None),
                PointerEventKind::Press { .. } if !on_panel => self.popup = None,
                PointerEventKind::Press { button: BTN_LEFT, .. } => {
                    if let Some(popup) = &mut self.popup {
                        popup.pressed = target;
                        let header = target == Some(Spot::Side(preview::Target::Header));
                        popup.side.grip = header.then_some(event.position);
                    }
                }
                PointerEventKind::Release { button: BTN_LEFT, .. } => {
                    let pressed = self.popup.as_mut().and_then(|popup| {
                        popup.side.grip = None;
                        popup.pressed.take()
                    });
                    match target.filter(|_| pressed == target) {
                        Some(Spot::List(target)) => self.click(target),
                        Some(Spot::Side(target)) => self.click_side(target),
                        None => {}
                    }
                }
                PointerEventKind::Axis { horizontal, vertical, .. } => {
                    let steps = |axis: AxisScroll| match axis.value120 {
                        0 => axis.absolute / 15.0,
                        value => f64::from(value) / 120.0,
                    };
                    if !on_side {
                        self.scroll(steps(vertical).round() as isize);
                    } else if let Some(popup) = &mut self.popup {
                        popup.side.scroll.0 += steps(horizontal) as f32 * WHEEL;
                        popup.side.scroll.1 += steps(vertical) as f32 * WHEEL;
                        self.paint();
                    }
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
    /// KDE showed the last picture. Draw the next one if something moves.
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &WlSurface, _: u32) {
        let Some(popup) = self.popup.as_mut().filter(|popup| !popup.chosen) else { return };
        let Some(panel) = popup.panel.as_mut().filter(|panel| panel.surface.surface == *surface) else {
            return;
        };
        panel.waiting = false;
        if panel.stale || panel.list_moved || panel.side_moved {
            self.draw();
        }
    }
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

/// Hears whether KDE can blur. The user may turn that off at any time.
struct Effects;

impl Dispatch2<ExtBackgroundEffectManagerV1, App> for Effects {
    fn event(
        &self,
        app: &mut App,
        _: &ExtBackgroundEffectManagerV1,
        event: ext_background_effect_manager_v1::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
        if let ext_background_effect_manager_v1::Event::Capabilities { flags } = event {
            app.blur = flags.into_result().is_ok_and(|flags| flags.contains(Effect::Blur));
            app.paint();
        }
    }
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

    #[test]
    fn a_clip_can_be_pasted_changed() {
        let changed = |text: &str| special(text, Kind::of(text));
        assert_eq!(changed("hello"), "HELLO");
        assert_eq!(changed("def a(b):\n    return b"), "def a(b): return b");
        assert_eq!(changed("https://example.com/a"), "example.com/a");
        assert_eq!(changed("#2F6FB0"), "rgb(47, 111, 176)");
    }
}
