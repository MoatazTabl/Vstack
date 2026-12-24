//! How the clip list and its actions look, where everything is, and how it moves. The sizes and
//! colours are those of the design. All of them are logical pixels from the corner of the panel.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use vstack_ipc::Item;

use crate::honey::Seg;
use crate::kind::{Kind, Tab};
use crate::motion::{self, Tween};
use crate::paint::{Area, Canvas, Fit, Fonts, Ink, Style, area, mix, mono, path, rounded, sans};
use crate::pause::Left;

pub const WIDTH: f32 = 380.0;
pub const VISIBLE: usize = 8;
pub const RADIUS: f32 = 28.0;
/// Around the panel, for its shadow: left, top, right and bottom.
pub const MARGIN: (f32, f32, f32, f32) = (60.0, 34.0, 60.0, 92.0);
/// With 8 clips. Also the height of the preview.
pub const FULL: f32 = CLIPS_Y + VISIBLE as f32 * PITCH + FOOTER;
pub const PITCH: f32 = 50.0;
pub const CLIPS_Y: f32 = 94.0;
const FOOTER: f32 = 54.0;
const CLIP: f32 = 46.0;
const CLIP_WIDTH: f32 = 364.0;
const LEFT: f32 = 8.0;
const TAB: (f32, f32) = (51.0, 30.0);
const TABS_X: f32 = 11.0;
const TABS_Y: f32 = 54.0;
const ACTIONS_Y: f32 = 112.0;
const ACTION: f32 = 44.0;

pub const DARK: u32 = 0x15191f;
pub const MAIN: u32 = 0xf3f5f7;
pub const SECOND: u32 = 0xc9d0d9;
pub const WHITE: u32 = 0xffffff;
pub const QUIET: Ink = Ink(WHITE, 0.13);
const HOVER: Ink = Ink(WHITE, 0.08);

const TITLE: Style = sans(13.0, 500, 16.0);
const TITLE_CODE: Style = mono(13.0, 16.0);
const DETAILS: Style = sans(11.0, 400, 14.0);
const SMALL: Style = sans(12.0, 500, 16.0);
const SMALL_KEY: Style = sans(12.0, 600, 16.0);
pub const HEADING: Style = sans(15.0, 600, 18.0);

/// The colour of each kind of clip. The design wants users to change these one day.
pub struct Theme {
    pub text: u32,
    pub code: u32,
    pub link: u32,
    /// For what is private.
    pub pink: u32,
    pub glass: u32,
}

pub const THEME: Theme =
    Theme { text: 0xf8f9fc, code: 0xf6dc6b, link: 0xa9d0ee, pink: 0xf5b5c6, glass: 0x11151b };

impl Theme {
    pub fn solid(&self, kind: Kind) -> u32 {
        match kind {
            Kind::Text => self.text,
            Kind::Code(_) => self.code,
            Kind::Link => self.link,
            Kind::Color([r, g, b]) => u32::from_be_bytes([0, r, g, b]),
        }
    }

    fn tint(&self, kind: Kind) -> Ink {
        let amount = match kind {
            Kind::Text => 0.12,
            Kind::Code(_) => 0.2,
            Kind::Link => 0.22,
            Kind::Color(_) => 0.5,
        };
        Ink(self.solid(kind), amount)
    }

    /// The panel. Without blur behind it, it isn't see-through.
    pub fn panel(&self, blur: bool) -> Ink {
        Ink(self.glass, if blur { 0.84 } else { 1.0 })
    }

    fn tab(&self, tab: Tab) -> u32 {
        match tab {
            Tab::Code => self.code,
            Tab::Links => self.link,
            _ => WHITE,
        }
    }
}

/// Text on a solid colour: white or dark, whichever is easier to read.
pub fn ink_on(color: u32) -> u32 {
    let light = |shift: u32| {
        let part = (color >> shift & 255) as f32 / 255.0;
        if part <= 0.04045 { part / 12.92 } else { ((part + 0.055) / 1.055).powf(2.4) }
    };
    let light = 0.2126 * light(16) + 0.7152 * light(8) + 0.0722 * light(0);
    // Where white and dark have the same contrast. The dark ink isn't quite black.
    if light > 0.2 { DARK } else { WHITE }
}

/// What a clip shows in the list.
#[derive(Clone)]
pub struct Face {
    pub id: String,
    pub title: String,
    /// The app and the time.
    pub details: String,
    pub kind: Kind,
}

impl Face {
    pub fn new(item: &Item, kind: Kind, app: &str, used_at: i64) -> Self {
        const CHARS: usize = 200;
        let title = if let Kind::Code(_) = kind {
            let line = item.text.lines().find(|line| !line.trim().is_empty()).unwrap_or_default();
            line.trim().replace('\t', " ").chars().take(CHARS).collect()
        } else {
            let words = item.text.split_whitespace().flat_map(|word| [word, " "]);
            words.flat_map(str::chars).take(CHARS).collect::<String>().trim_end().to_string()
        };
        let time = ago(used_at);
        let pinned = if item.pinned { "Pinned" } else { "" };
        let parts = [pinned, app, time.as_str()].into_iter().filter(|part| !part.is_empty());
        let mut details = parts.collect::<Vec<_>>().join(", ");
        if let Some(first) = details.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        Self { id: item.id.clone(), title, details, kind }
    }

    fn style(&self) -> Style {
        if matches!(self.kind, Kind::Code(_)) { TITLE_CODE } else { TITLE }
    }
}

/// Nothing if it isn't known.
fn ago(used_at: i64) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs() as i64);
    let minutes = (now - used_at).max(0) / 60;
    match minutes {
        _ if used_at <= 0 => String::new(),
        0 => "just now".into(),
        1..60 => format!("{minutes} min ago"),
        60..120 => "1 hour ago".into(),
        120..1440 => format!("{} hours ago", minutes / 60),
        1440..2880 => "1 day ago".into(),
        _ => format!("{} days ago", minutes / 1440),
    }
}

/// What can be done with a clip, besides pasting it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    /// Paste it changed. How depends on what it is.
    Special,
    Plain,
    Pin,
    Delete,
}

pub const ACTIONS: [Action; 4] = [Action::Special, Action::Plain, Action::Pin, Action::Delete];

impl Action {
    fn label(self, kind: Kind, pinned: bool) -> (&'static str, &'static str) {
        match (self, kind) {
            (Self::Special, Kind::Text) => ("Paste in capitals", "Enter"),
            (Self::Special, Kind::Code(_)) => ("Paste on one line", "Enter"),
            (Self::Special, Kind::Link) => ("Paste without https", "Enter"),
            (Self::Special, Kind::Color(_)) => ("Paste as RGB", "Enter"),
            (Self::Plain, _) => ("Paste as plain text", "Shift+Enter"),
            (Self::Pin, _) => (if pinned { "Unpin" } else { "Pin" }, "P"),
            (Self::Delete, _) => ("Delete", "Del"),
        }
    }
}

/// What the mouse can be on in the list panel. Rows count from the first visible one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    Row(usize),
    Side(usize),
    More(usize),
    Tab(usize),
    Pause,
    Clear,
    /// Keep it paused until it is resumed.
    Keep,
    Resume,
    /// In the footer.
    Paste,
    Preview,
    Actions,
    /// On the screen with actions.
    Back,
    Action(usize),
}

const PAUSE: Area = area(270.0, TABS_Y, 30.0, TAB.1);
const CLEAR: Area = area(302.0, TABS_Y, 67.0, TAB.1);
const BACK: Area = area(8.0, 5.0, 44.0, 44.0);
const KEEP_WIDTH: f32 = 96.0;
const RESUME_WIDTH: f32 = 76.0;

fn footer_button(index: usize, height: f32) -> Area {
    const WIDTH: f32 = (380.0 - 20.0 - 8.0) / 3.0;
    area(10.0 + index as f32 * (WIDTH + 4.0), height - 44.0, WIDTH, 36.0)
}

fn resume(height: f32) -> Area {
    area(WIDTH - 12.0 - RESUME_WIDTH, height - 43.0, RESUME_WIDTH, 32.0)
}

fn keep(height: f32) -> Area {
    area(WIDTH - 12.0 - RESUME_WIDTH - 6.0 - KEEP_WIDTH, height - 43.0, KEEP_WIDTH, 32.0)
}

/// What to show. The same clip may be at another place in the next scene: then it moves there.
pub struct Scene<'a> {
    /// The visible clips.
    pub rows: Vec<Face>,
    /// The place of the first of them among all clips.
    pub top: usize,
    /// Among the visible ones.
    pub selected: usize,
    pub pinned: bool,
    pub query: &'a str,
    pub tab: Tab,
    /// Whether nothing at all was copied yet.
    pub empty: bool,
    pub clearable: bool,
    pub pause: Option<Left>,
    pub hover: Option<Target>,
    /// The chosen action, if actions are shown instead of the list.
    pub action: Option<usize>,
}

impl Target {
    /// What the shortcut for pausing does.
    pub fn from_pause(paused: bool) -> Self {
        if paused { Self::Resume } else { Self::Pause }
    }
}

impl Scene<'_> {
    pub fn height(&self) -> f32 {
        if self.action.is_some() {
            return ACTIONS_Y + ACTIONS.len() as f32 * ACTION + 10.0;
        }
        if self.empty {
            return 410.0;
        }
        CLIPS_Y + self.rows.len().max(1) as f32 * PITCH + FOOTER
    }

    pub fn target(&self, position: (f64, f64)) -> Option<Target> {
        let height = self.height();
        let (x, y) = (position.0 as f32, position.1 as f32);
        if self.action.is_some() {
            let row = ((y - ACTIONS_Y) / ACTION).floor();
            let inside = row >= 0.0 && (row as usize) < ACTIONS.len() && (LEFT..WIDTH - LEFT).contains(&x);
            return match BACK.has(position) {
                true => Some(Target::Back),
                false => inside.then_some(Target::Action(row as usize)),
            };
        }
        if (TABS_Y..TABS_Y + TAB.1).contains(&y) {
            let tab = ((x - TABS_X) / TAB.0).floor();
            return match tab {
                _ if tab >= 0.0 && (tab as usize) < Tab::ALL.len() => Some(Target::Tab(tab as usize)),
                _ if PAUSE.has(position) && self.pause.is_none() => Some(Target::Pause),
                _ if CLEAR.has(position) && self.clearable => Some(Target::Clear),
                _ => None,
            };
        }
        if y >= CLIPS_Y {
            let (row, within) = (((y - CLIPS_Y) / PITCH) as usize, (y - CLIPS_Y) % PITCH);
            if row < self.rows.len() && within < CLIP && (LEFT..LEFT + CLIP_WIDTH).contains(&x) {
                return Some(match x - LEFT {
                    x if x < 286.0 => Target::Row(row),
                    x if x < 326.0 => Target::Side(row),
                    _ => Target::More(row),
                });
            }
        }
        if self.pause.is_some() {
            return match position {
                _ if resume(height).has(position) => Some(Target::Resume),
                _ if keep(height).has(position) && self.pause != Some(Left::UntilResumed) => {
                    Some(Target::Keep)
                }
                _ => None,
            };
        }
        let hints = [Target::Paste, Target::Preview, Target::Actions];
        let hint =
            hints.into_iter().enumerate().find(|&(index, _)| footer_button(index, height).has(position));
        hint.filter(|_| !self.rows.is_empty()).map(|(_, hint)| hint)
    }
}

#[derive(Clone)]
struct Row {
    face: Face,
    /// From the first clip of all, not from the first visible one.
    y: Tween,
    seen: Tween,
}

/// The places of everything that moves.
#[derive(Clone)]
pub struct Look {
    height: Tween,
    tab: Tween,
    tab_color: (u32, u32, Tween),
    /// The first clip isn't always at the top.
    scroll: Tween,
    highlight: Tween,
    highlight_seen: Tween,
    color: (u32, u32, Tween),
    rows: Vec<Row>,
    /// 0 is the list and 1 are the actions.
    screen: Tween,
    action: Tween,
    /// Whether the user wants no motion.
    calm: bool,
    fresh: bool,
}

impl Look {
    pub fn new(calm: bool, now: Instant) -> Self {
        let still = |value| Tween::still(value, now);
        Self {
            height: still(0.0),
            tab: still(0.0),
            tab_color: (WHITE, WHITE, still(1.0)),
            scroll: still(0.0),
            highlight: still(0.0),
            highlight_seen: still(0.0),
            color: (WHITE, WHITE, still(1.0)),
            rows: Vec::new(),
            screen: still(0.0),
            action: still(0.0),
            calm,
            fresh: true,
        }
    }

    /// Start moving to what the scene shows.
    pub fn follow(&mut self, scene: &Scene, now: Instant) {
        let fresh = std::mem::take(&mut self.fresh);
        let how = |how: (f32, motion::Curve)| if fresh || self.calm { (0.0, how.1) } else { how };
        let recolor = |color: &mut (u32, u32, Tween), to: u32, how| {
            if color.1 != to {
                let from = mix(color.0, color.1, color.2.at(now));
                *color = (from, to, Tween::still(0.0, now));
                color.2.go(1.0, now, how);
            }
        };
        self.height.go(scene.height(), now, how(motion::PANEL));
        self.screen.go(if scene.action.is_some() { 1.0 } else { 0.0 }, now, how(motion::SCREEN));
        let tab = Tab::ALL.iter().position(|&tab| tab == scene.tab).unwrap_or(0);
        self.tab.go(tab as f32 * TAB.0, now, how(motion::HIGHLIGHT));
        recolor(&mut self.tab_color, THEME.tab(scene.tab), how(motion::COLOR));
        self.scroll.go(scene.top as f32 * PITCH, now, how(motion::CLIPS));
        self.action.go(scene.action.unwrap_or(0) as f32 * ACTION, now, how(motion::HIGHLIGHT));
        // Unlike the rows, it has nowhere to come from after an empty list.
        let appears = self.highlight_seen.at(now) == 0.0;
        self.highlight_seen.go(if scene.rows.is_empty() { 0.0 } else { 1.0 }, now, how(motion::COLOR));
        if let Some(face) = scene.rows.get(scene.selected) {
            let y = (scene.top + scene.selected) as f32 * PITCH;
            self.highlight.go(y, now, if appears { (0.0, motion::LINEAR) } else { how(motion::HIGHLIGHT) });
            let color = if appears { (0.0, motion::LINEAR) } else { how(motion::COLOR) };
            recolor(&mut self.color, THEME.solid(face.kind), color);
        }

        let view = scene.top as f32 * PITCH..(scene.top + scene.rows.len().max(1)) as f32 * PITCH;
        for row in &mut self.rows {
            if !scene.rows.iter().any(|face| face.id == row.face.id) && view.contains(&row.y.target()) {
                row.seen.go(0.0, now, how((120.0, motion::EASE)));
            }
        }
        for (index, face) in scene.rows.iter().enumerate() {
            let y = (scene.top + index) as f32 * PITCH;
            if let Some(row) = self.rows.iter_mut().find(|row| row.face.id == face.id) {
                row.face = face.clone();
                row.y.go(y, now, how(motion::CLIPS));
                row.seen.go(1.0, now, how(motion::COLOR));
                continue;
            }
            let mut row = Row { face: face.clone(), y: Tween::still(y, now), seen: Tween::still(1.0, now) };
            if fresh && !self.calm {
                // They fan out, but are readable from the first frame.
                row.y = Tween::still(scene.top as f32 * PITCH + index as f32 * CLIP, now);
                row.y.go(y, now, motion::CLIPS);
                row.y = row.y.delayed(index as f32 * motion::STAGGER);
            } else if !self.calm && !self.scroll.moves(now) {
                row.seen = Tween::still(0.0, now);
                row.seen.go(1.0, now, motion::COLOR);
            }
            self.rows.push(row);
        }
        self.rows.retain(|row| {
            let shown = scene.rows.iter().any(|face| face.id == row.face.id);
            shown || row.seen.moves(now) || (self.scroll.moves(now) && row.seen.target() > 0.0)
        });
    }

    pub fn moves(&self, now: Instant) -> bool {
        let one = [
            &self.height,
            &self.tab,
            &self.tab_color.2,
            &self.scroll,
            &self.highlight,
            &self.highlight_seen,
            &self.color.2,
            &self.screen,
            &self.action,
        ];
        one.into_iter()
            .chain(self.rows.iter().flat_map(|row| [&row.y, &row.seen]))
            .any(|tween| tween.moves(now))
    }

    pub fn height(&self, now: Instant) -> f32 {
        self.height.at(now)
    }

    pub fn paint(
        &self,
        scene: &Scene,
        fonts: &mut Fonts,
        blur: bool,
        side_open: bool,
        scale: f32,
        now: Instant,
    ) -> Option<Canvas> {
        let (left, top, right, bottom) = MARGIN;
        let size = (left + WIDTH + right, top + FULL + bottom);
        let height = self.height.at(now);
        let panel = area(0.0, 0.0, WIDTH, height);
        let mut canvas = fonts.panel((size, (left, top)), panel, RADIUS, THEME.panel(blur), scale)?;
        if !self.screen.moves(now) && !self.height.moves(now) {
            if scene.action.is_some() {
                self.actions(&mut canvas, scene, fonts, now);
            } else {
                self.list(&mut canvas, scene, fonts, height, side_open, now)?;
            }
            return Some(canvas);
        }
        let screen = self.screen.at(now);
        // One goes before the other comes.
        let (list, actions) = (1.0 - screen / 0.6, (screen - 0.3) / 0.7);
        for (seen, is_list) in [(list, true), (actions, false)] {
            if seen <= 0.0 {
                continue;
            }
            let mut layer = Canvas::new((WIDTH, FULL + bottom), (0.0, 0.0), scale)?;
            if is_list {
                self.list(&mut layer, scene, fonts, height, side_open, now)?;
            } else {
                self.actions(&mut layer, scene, fonts, now);
            }
            canvas.put_inside(&rounded(panel, RADIUS)?, &layer, (0.0, 0.0), seen);
        }
        Some(canvas)
    }

    fn list(
        &self,
        canvas: &mut Canvas,
        scene: &Scene,
        fonts: &mut Fonts,
        height: f32,
        side_open: bool,
        now: Instant,
    ) -> Option<()> {
        self.search(canvas, scene, fonts);
        self.tabs(canvas, scene, fonts, now);
        let mut clips = Canvas::new((CLIP_WIDTH, VISIBLE as f32 * PITCH), (0.0, 0.0), canvas.scale)?;
        let scroll = self.scroll.at(now);
        let seen = self.highlight_seen.at(now);
        let accent = mix(self.color.0, self.color.1, self.color.2.at(now));
        let highlight = area(0.0, self.highlight.at(now) - scroll, CLIP_WIDTH, CLIP);
        clips.rounded(highlight, 14.0, Ink(accent, seen));
        let chosen = scene.rows.get(scene.selected).map(|face| face.id.as_str());
        let mut rows: Vec<&Row> = self.rows.iter().collect();
        rows.sort_by(|a, b| a.seen.target().total_cmp(&b.seen.target())); // the leaving ones are below
        for row in rows {
            let y = row.y.at(now) - scroll;
            if y > -CLIP && y < VISIBLE as f32 * PITCH {
                let is_chosen = chosen == Some(row.face.id.as_str());
                clip(&mut clips, fonts, &row.face, y, row.seen.at(now), is_chosen, is_chosen && side_open);
            }
        }
        canvas.put(&clips, (LEFT, CLIPS_Y), 1.0);
        if scene.empty {
            nothing_yet(canvas, fonts);
        } else if scene.rows.is_empty() {
            let place = (LEFT, CLIPS_Y + 15.0, CLIP_WIDTH);
            let text = "Nothing matches. Try another word or tab.";
            canvas.text(fonts, text, place, sans(13.0, 400, 20.0), Fit::Center, Ink(SECOND, 1.0));
        }
        footer(canvas, scene, fonts, height);
        Some(())
    }

    fn search(&self, canvas: &mut Canvas, scene: &Scene, fonts: &mut Fonts) {
        canvas.ring((18.0 + 7.4, 19.0 + 7.4), 4.8, Ink(0xb9c1cc, 1.0), 1.7);
        let handle = path(&[Seg::Move(29.2, 30.2), Seg::Line(32.9, 33.9)]);
        handle.iter().for_each(|path| canvas.line(path, Ink(0xb9c1cc, 1.0), 1.7));
        let (place, style) = ((47.0, 16.0, WIDTH - 47.0 - 20.0), sans(16.0, 400, 22.0));
        let caret = if scene.query.is_empty() {
            canvas.text(fonts, "Search clipboard", place, style, Fit::Line, Ink(0xb9c1cc, 1.0));
            0.0
        } else {
            canvas.text(fonts, scene.query, place, style, Fit::KeepEnd, Ink(MAIN, 1.0)).end
        };
        canvas.rounded(
            area(place.0 + caret - if scene.query.is_empty() { 3.0 } else { 0.0 }, 18.0, 1.5, 18.0),
            0.0,
            Ink(MAIN, 1.0),
        );
    }

    fn tabs(&self, canvas: &mut Canvas, scene: &Scene, fonts: &mut Fonts, now: Instant) {
        let pill = area(TABS_X + self.tab.at(now), TABS_Y, TAB.0, TAB.1);
        let color = mix(self.tab_color.0, self.tab_color.1, self.tab_color.2.at(now));
        canvas.rounded(pill, 15.0, Ink(color, 1.0));
        for (index, tab) in Tab::ALL.into_iter().enumerate() {
            let place = (TABS_X + index as f32 * TAB.0 - 4.0, TABS_Y + 7.0, TAB.0 + 8.0);
            let color = if tab == scene.tab { DARK } else { THEME.tab(tab) };
            canvas.text(fonts, tab.name(), place, SMALL, Fit::Center, Ink(color, 1.0));
        }
        if scene.pause.is_none() {
            if scene.hover == Some(Target::Pause) {
                canvas.rounded(PAUSE, 15.0, QUIET);
            }
            for x in [PAUSE.x + 12.0, PAUSE.x + 18.0] {
                let bar = path(&[Seg::Move(x, TABS_Y + 10.5), Seg::Line(x, TABS_Y + 19.5)]);
                bar.iter().for_each(|bar| canvas.line(bar, Ink(SECOND, 1.0), 1.6));
            }
        }
        if scene.clearable {
            if scene.hover == Some(Target::Clear) {
                canvas.rounded(CLEAR, 15.0, QUIET);
            }
            let place = (CLEAR.x, TABS_Y + 7.0, CLEAR.w);
            canvas.text(fonts, "Clear all", place, SMALL, Fit::Center, Ink(SECOND, 1.0));
        }
    }

    fn actions(&self, canvas: &mut Canvas, scene: &Scene, fonts: &mut Fonts, now: Instant) {
        if scene.hover == Some(Target::Back) {
            canvas.rounded(BACK, 22.0, HOVER);
        }
        const ARROW: &[Seg] = &[Seg::Move(10.0, 3.0), Seg::Line(5.0, 8.0), Seg::Line(10.0, 13.0)];
        canvas.icon(ARROW, (22.0, 19.0), 16.0, Ink(MAIN, 1.0), 1.7);
        canvas.text(fonts, "Actions", (52.0, 18.0, 250.0), HEADING, Fit::Line, Ink(MAIN, 1.0));
        let Some(face) = scene.rows.get(scene.selected) else { return };
        canvas.rounded(area(14.0, 56.0, WIDTH - 28.0, 46.0), 16.0, Ink(WHITE, 0.09));
        canvas.text(fonts, &face.title, (30.0, 71.0, WIDTH - 60.0), face.style(), Fit::Line, Ink(MAIN, 1.0));
        let accent = THEME.solid(face.kind);
        let pill = area(LEFT, ACTIONS_Y + self.action.at(now), CLIP_WIDTH, ACTION);
        canvas.rounded(pill, 14.0, Ink(accent, 1.0));
        for (index, action) in ACTIONS.into_iter().enumerate() {
            let y = ACTIONS_Y + index as f32 * ACTION;
            let (label, key) = action.label(face.kind, scene.pinned);
            let chosen = scene.action == Some(index);
            let ink = if chosen { ink_on(accent) } else { MAIN };
            let key_ink = if chosen { ink } else { 0xb9c1cc };
            let place = (LEFT + 14.0, y + 13.0, 220.0);
            canvas.text(fonts, label, place, sans(14.0, 400, 18.0), Fit::Line, Ink(ink, 1.0));
            let place = (LEFT + 230.0, y + 14.0, CLIP_WIDTH - 244.0);
            canvas.text(fonts, key, place, sans(12.0, 400, 16.0), Fit::Right, Ink(key_ink, 1.0));
        }
    }
}

/// The highlight of a chosen clip is already there.
fn clip(canvas: &mut Canvas, fonts: &mut Fonts, face: &Face, y: f32, seen: f32, chosen: bool, open: bool) {
    let solid = THEME.solid(face.kind);
    let (ink, details) = match chosen {
        true if ink_on(solid) == DARK => (DARK, 0x30363f),
        true => (WHITE, WHITE),
        false => (WHITE, 0xd5dbe3),
    };
    if !chosen {
        let tint = THEME.tint(face.kind);
        canvas.rounded(area(0.0, y, CLIP_WIDTH, CLIP), 14.0, Ink(tint.0, tint.1 * seen));
    }
    let tile = area(7.0, y + 7.0, 32.0, 32.0);
    if let Kind::Color(_) = face.kind {
        canvas.rounded(tile, 10.0, Ink(solid, seen));
        if let Some(edge) = rounded(tile.grown(-1.0), 9.0) {
            canvas.line(&edge, Ink(if chosen { ink } else { WHITE }, 0.8 * seen), 2.0);
        }
    } else {
        let color = if chosen { Ink(DARK, 0.13 * seen) } else { Ink(solid, seen) };
        canvas.rounded(tile, 10.0, color);
        let icon = match face.kind {
            Kind::Code(_) => CODE,
            Kind::Link => LINK,
            _ => TEXT,
        };
        canvas.icon(icon, (tile.x + 8.0, tile.y + 8.0), 16.0, Ink(DARK, seen), 1.5);
    }
    canvas.text(fonts, &face.title, (51.0, y + 8.0, 235.0), face.style(), Fit::Line, Ink(ink, seen));
    // On the same side as the title.
    let style = DETAILS;
    let fit = if starts_right_to_left(&face.title) { Fit::Right } else { Fit::Line };
    canvas.text(fonts, &face.details, (51.0, y + 24.5, 235.0), style, fit, Ink(details, seen));
    let zoom = 17.0 / 16.0;
    let (x, top) = (286.0 + 11.5, y + 14.5);
    let window = area(x + 1.5 * zoom, top + 2.5 * zoom, 13.0 * zoom, 11.0 * zoom);
    if open {
        let side = area(x + 9.5 * zoom, window.y, 5.0 * zoom, window.h);
        canvas.rounded(side, 2.0, Ink(ink, seen));
    }
    let line = path(&[Seg::Move(x + 9.5 * zoom, window.y), Seg::Line(x + 9.5 * zoom, window.y + window.h)]);
    for path in rounded(window, 2.7).iter().chain(&line) {
        canvas.line(path, Ink(ink, seen), 1.5);
    }
    for dot in [3.0, 8.0, 13.0] {
        canvas.dot((326.0 + 11.0 + dot, y + 23.0), 1.4, Ink(ink, seen));
    }
}

/// Whether the first letter is Arabic or Hebrew.
pub fn starts_right_to_left(text: &str) -> bool {
    let first = text.chars().find(|c| c.is_alphabetic());
    first.is_some_and(
        |c| matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}'),
    )
}

fn nothing_yet(canvas: &mut Canvas, fonts: &mut Fonts) {
    for (index, (color, amount)) in
        [(THEME.code, 0.2), (THEME.link, 0.16), (THEME.text, 0.09), (THEME.pink, 0.07)]
            .into_iter()
            .enumerate()
    {
        let card = area(24.0, CLIPS_Y + 6.0 + index as f32 * 46.0, WIDTH - 48.0, 40.0);
        canvas.rounded(card, 14.0, Ink(color, amount));
    }
    let title = (24.0, 298.0, WIDTH - 48.0);
    canvas.text(fonts, "Nothing copied yet", title, sans(20.0, 600, 26.0), Fit::Line, Ink(MAIN, 1.0));
    let text = "Copy some text or a link and it will appear here.";
    canvas.text(fonts, text, (24.0, 330.0, 300.0), sans(14.0, 400, 22.0), Fit::Wrap, Ink(SECOND, 1.0));
}

fn footer(canvas: &mut Canvas, scene: &Scene, fonts: &mut Fonts, height: f32) {
    if let Some(left) = scene.pause {
        canvas.rounded(area(18.0, height - 37.0, 6.0, 20.0), 3.0, Ink(THEME.pink, 1.0));
        let forever = left == Left::UntilResumed;
        let text = match left {
            Left::UntilResumed => "Paused, not saving copies".into(),
            Left::Time(left) => format!("Paused, {} min left", minutes(left)),
        };
        canvas.text(fonts, &text, (32.0, height - 35.0, 230.0), SMALL, Fit::Line, Ink(MAIN, 1.0));
        let keep = (Target::Keep, "Keep paused", keep(height));
        let resume = (Target::Resume, "Resume", resume(height));
        for (target, text, button) in if forever { vec![resume] } else { vec![keep, resume] } {
            let solid = target == Target::Resume;
            let (back, ink) = if solid { (Ink(WHITE, 1.0), DARK) } else { (QUIET, MAIN) };
            canvas.rounded(button, button.h / 2.0, back);
            if scene.hover == Some(target) {
                canvas.rounded(button, button.h / 2.0, if solid { Ink(DARK, 0.1) } else { HOVER });
            }
            let place = (button.x, button.y + 8.0, button.w);
            canvas.text(fonts, text, place, SMALL_KEY, Fit::Center, Ink(ink, 1.0));
        }
        return;
    }
    if scene.rows.is_empty() {
        return;
    }
    let hints = [
        (Target::Paste, "Enter", "Paste"),
        (Target::Preview, "", "Preview"),
        (Target::Actions, "Tab", "Actions"),
    ];
    for (index, (target, key, label)) in hints.into_iter().enumerate() {
        let button = footer_button(index, height);
        if scene.hover == Some(target) {
            canvas.rounded(button, button.h / 2.0, HOVER);
        }
        let scale = canvas.scale;
        let key_text = fonts.shape(&[(key, None)], SMALL_KEY, 100.0, Fit::Line, scale);
        let label = fonts.shape(&[(label, None)], SMALL, 100.0, Fit::Line, scale);
        let key_width = if key.is_empty() { 10.0 } else { key_text.width };
        let x = button.x + (button.w - key_width - 4.0 - label.width) / 2.0;
        let y = button.y + 10.0;
        if key.is_empty() {
            const RIGHT: &[Seg] = &[
                Seg::Move(1.0, 8.0),
                Seg::Line(14.0, 8.0),
                Seg::Move(9.0, 3.5),
                Seg::Line(14.0, 8.0),
                Seg::Line(9.0, 12.5),
            ];
            canvas.icon(RIGHT, (x, y + 3.0), 10.0, Ink(WHITE, 1.0), 2.4);
        }
        canvas.glyphs(fonts, &key_text, (x, y), Ink(WHITE, 1.0));
        canvas.glyphs(fonts, &label, (x + key_width + 4.0, y), Ink(SECOND, 1.0));
    }
}

fn minutes(left: Duration) -> u64 {
    left.as_secs().div_ceil(60)
}

// On a grid of 16 by 16.
const TEXT: &[Seg] = &[
    Seg::Move(3.0, 4.0),
    Seg::Line(13.0, 4.0),
    Seg::Move(3.0, 8.0),
    Seg::Line(13.0, 8.0),
    Seg::Move(3.0, 12.0),
    Seg::Line(9.0, 12.0),
];
const CODE: &[Seg] = &[
    Seg::Move(5.5, 4.5),
    Seg::Line(2.0, 8.0),
    Seg::Line(5.5, 11.5),
    Seg::Move(10.5, 4.5),
    Seg::Line(14.0, 8.0),
    Seg::Line(10.5, 11.5),
];
const LINK: &[Seg] = &[
    Seg::Move(6.5, 9.5),
    Seg::Line(9.5, 6.5),
    Seg::Move(7.0, 4.5),
    Seg::Line(8.5, 3.0),
    Seg::Cubic(9.743, 1.757, 11.757, 1.757, 13.0, 3.0),
    Seg::Cubic(14.243, 4.243, 14.243, 6.257, 13.0, 7.5),
    Seg::Line(11.5, 9.0),
    Seg::Move(9.0, 11.5),
    Seg::Line(7.5, 13.0),
    Seg::Cubic(6.257, 14.243, 4.243, 14.243, 3.0, 13.0),
    Seg::Cubic(1.757, 11.757, 1.757, 9.743, 3.0, 8.5),
    Seg::Line(4.5, 7.0),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn face(id: &str) -> Face {
        Face { id: id.into(), title: id.into(), details: String::new(), kind: Kind::Text }
    }

    fn scene(ids: &[&str]) -> Scene<'static> {
        Scene {
            rows: ids.iter().copied().map(face).collect(),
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
        }
    }

    #[test]
    fn the_mouse_finds_clips_and_buttons() {
        let mut scene = scene(&["a", "b", "c"]);
        assert_eq!(scene.height(), 298.0);
        assert_eq!(scene.target((100.0, 20.0)), None);
        assert_eq!(scene.target((20.0, 60.0)), Some(Target::Tab(0)));
        assert_eq!(scene.target((240.0, 60.0)), Some(Target::Tab(4)));
        assert_eq!(scene.target((285.0, 60.0)), Some(Target::Pause));
        assert_eq!(scene.target((340.0, 60.0)), Some(Target::Clear));
        assert_eq!(scene.target((100.0, 95.0)), Some(Target::Row(0)));
        assert_eq!(scene.target((100.0, 142.0)), None, "between two clips");
        assert_eq!(scene.target((310.0, 150.0)), Some(Target::Side(1)));
        assert_eq!(scene.target((350.0, 200.0)), Some(Target::More(2)));
        assert_eq!(scene.target((350.0, 250.0)), None);
        assert_eq!(scene.target((50.0, 270.0)), Some(Target::Paste));
        assert_eq!(scene.target((330.0, 270.0)), Some(Target::Actions));
        scene.pause = Some(Left::Time(Duration::from_secs(5)));
        assert_eq!(scene.target((285.0, 60.0)), None);
        assert_eq!(scene.target((330.0, 270.0)), Some(Target::Resume));
        assert_eq!(scene.target((240.0, 270.0)), Some(Target::Keep));
        scene.pause = Some(Left::UntilResumed);
        assert_eq!(scene.target((240.0, 270.0)), None);
        scene.action = Some(0);
        assert_eq!(scene.height(), 298.0);
        assert_eq!(scene.target((20.0, 20.0)), Some(Target::Back));
        assert_eq!(scene.target((100.0, 160.0)), Some(Target::Action(1)));
        assert_eq!(scene.target((100.0, 290.0)), None);
    }

    #[test]
    fn clips_are_readable_at_once_and_settle_without_overlap() {
        let start = Instant::now();
        let mut look = Look::new(false, start);
        look.follow(&scene(&["a", "b", "c"]), start);
        assert!(look.rows.iter().all(|row| row.seen.at(start) == 1.0));
        assert_eq!(look.height(start), 298.0);
        let gaps = |look: &Look, now| {
            let mut places: Vec<f32> = look.rows.iter().map(|row| row.y.at(now)).collect();
            places.sort_by(f32::total_cmp);
            places.windows(2).map(|pair| pair[1] - pair[0]).fold(f32::MAX, f32::min)
        };
        assert!(gaps(&look, start) >= CLIP);
        let later = start + Duration::from_secs(1);
        assert!(!look.moves(later));
        assert_eq!(gaps(&look, later), PITCH);
        look.follow(&scene(&["b", "c"]), later);
        assert_eq!(look.height(later), 298.0, "no jump");
        assert!(look.moves(later));
        let last = later + Duration::from_secs(1);
        look.follow(&scene(&["b", "c"]), last);
        assert_eq!((look.rows.len(), look.height(last)), (2, 248.0));
    }

    #[test]
    fn details_tell_the_app_and_the_time() {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64;
        let item =
            |pinned| Item { id: "a".into(), text: "\n  x = 1\n y".into(), pinned, formats: Vec::new() };
        let details = |pinned, app: &str, used_at| Face::new(&item(pinned), Kind::Text, app, used_at).details;
        assert_eq!(details(false, "Kate", now - 125), "Kate, 2 min ago");
        assert_eq!(details(false, "", now), "Just now");
        assert_eq!(details(true, "Kate", now - 7300), "Pinned, Kate, 2 hours ago");
        assert_eq!(details(false, "", 0), "");
        assert_eq!(Face::new(&item(false), Kind::Text, "", 0).title, "x = 1 y");
        let code = Kind::Code(crate::kind::Language::Other);
        assert_eq!(Face::new(&item(false), code, "", 0).title, "x = 1");
    }

    #[test]
    fn text_on_a_colour_is_easy_to_read() {
        assert_eq!(ink_on(0x2f6fb0), WHITE);
        assert_eq!(ink_on(0xf6dc6b), DARK);
        assert_eq!(ink_on(0x000000), WHITE);
    }
}
