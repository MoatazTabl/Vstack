//! Draws the popup into memory, and knows what is where. Sizes are logical pixels, times the scale of the screen.

use std::fs;

use cosmic_text::{
    Attrs, Buffer, Color, Ellipsize, EllipsizeHeightLimit, Family, FontSystem, Metrics, Shaping, SwashCache,
    Weight, Wrap,
};
use tiny_skia::{
    FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, PremultipliedColorU8, Rect, Stroke, Transform,
};
use vstack_ipc::Item;

use crate::pause::Left;

pub const WIDTH: i32 = 360;
pub const VISIBLE: usize = 6;
const PADDING: i32 = 8;
const HEADER: i32 = 32;
const CARD: i32 = 60;
const GAP: i32 = 6;
/// Width of the "Clear all" button.
const CLEAR: i32 = 76;
/// Pin and delete, above each other at the right edge of a card.
const ACTION: i32 = 24;
/// The bar that shows a pause, with the space below it.
const BAR: i32 = 38;
const KEEP: i32 = 104;
const RESUME: i32 = 72;
const FONT: f32 = 14.0;
const LINE: f32 = 20.0;
/// More than two lines can show.
const PREVIEW_CHARS: usize = 300;

struct Theme {
    panel: u32,
    edge: u32,
    text: u32,
    muted: u32,
    card: u32,
    selected: u32,
    ring: u32,
    hover: u32,
    field: u32,
    field_edge: u32,
}

const DARK: Theme = Theme {
    panel: 0x202020,
    edge: 0x3d3d3d,
    text: 0xf2f2f2,
    muted: 0xa8a8a8,
    card: 0x2d2d2d,
    selected: 0x383838,
    ring: 0xffc247,
    hover: 0x4f4f4f,
    field: 0x2d2d2d,
    field_edge: 0x9a9a9a,
};
const LIGHT: Theme = Theme {
    panel: 0xf3f3f3,
    edge: 0xcfcfcf,
    text: 0x1b1b1b,
    muted: 0x606060,
    card: 0xffffff,
    selected: 0xeceef6,
    ring: 0x1d2b64,
    hover: 0xd4d4d4,
    field: 0xffffff,
    field_edge: 0x6a6a6a,
};

/// Whether KDE's window colour is dark. Breeze, its default, is light.
fn is_dark() -> bool {
    let config = std::env::var_os("XDG_CONFIG_HOME").map(Into::into);
    let Some(folder) = config.or_else(|| Some(std::env::home_dir()?.join(".config"))) else { return false };
    let settings = fs::read_to_string(folder.join("kdeglobals")).unwrap_or_default();
    let mut lines = settings.lines().skip_while(|line| *line != "[Colors:Window]").skip(1);
    let color = lines
        .by_ref()
        .take_while(|line| !line.starts_with('['))
        .find_map(|line| line.strip_prefix("BackgroundNormal="))
        .map(|value| value.split(',').filter_map(|part| part.trim().parse::<u32>().ok()).sum::<u32>());
    color.is_some_and(|sum| sum < 3 * 128)
}

pub fn height(items: usize, pause: Option<Left>) -> i32 {
    let cards = items.clamp(1, VISIBLE) as i32;
    cards_y(pause) + cards * CARD + (cards - 1) * GAP + PADDING
}

fn cards_y(pause: Option<Left>) -> i32 {
    PADDING + HEADER + if pause.is_some() { BAR } else { 0 }
}

/// What the mouse can be on. Cards count from the first visible one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    Card(usize),
    Pin(usize),
    Delete(usize),
    Clear,
    Pause,
    /// Keep it paused until it is resumed.
    Keep,
    Resume,
}

pub fn target((x, y): (f64, f64), pause: Option<Left>) -> Option<Target> {
    let (x, y) = (x as i32, y as i32);
    if (PADDING..PADDING + ACTION).contains(&y) {
        return match x {
            _ if (CLEAR_X..WIDTH - PADDING).contains(&x) => Some(Target::Clear),
            _ if (PAUSE_X..PAUSE_X + ACTION).contains(&x) && pause.is_none() => Some(Target::Pause),
            _ => None,
        };
    }
    if pause.is_some() && (BUTTONS_Y..BUTTONS_Y + ACTION).contains(&y) {
        return match x {
            _ if (RESUME_X..RESUME_X + RESUME).contains(&x) => Some(Target::Resume),
            _ if (KEEP_X..KEEP_X + KEEP).contains(&x) && pause != Some(Left::UntilResumed) => {
                Some(Target::Keep)
            }
            _ => None,
        };
    }
    let y = y - cards_y(pause);
    if y < 0 || !(PADDING..WIDTH - PADDING).contains(&x) || y % (CARD + GAP) >= CARD {
        return None;
    }
    let (row, y) = ((y / (CARD + GAP)) as usize, y % (CARD + GAP));
    if x < ACTIONS_X {
        return Some(Target::Card(row));
    }
    Some(if y < CARD / 2 { Target::Pin(row) } else { Target::Delete(row) })
}

const ACTIONS_X: i32 = WIDTH - PADDING - 6 - ACTION;
const CLEAR_X: i32 = WIDTH - PADDING - CLEAR;
const PAUSE_X: i32 = CLEAR_X - 4 - ACTION;
const RESUME_X: i32 = WIDTH - PADDING - 4 - RESUME;
const KEEP_X: i32 = RESUME_X - 4 - KEEP;
const BUTTONS_Y: i32 = PADDING + HEADER + 4;

/// What to draw.
pub struct View<'a> {
    /// The visible ones.
    pub items: Vec<&'a Item>,
    /// Among the visible ones.
    pub selected: usize,
    pub query: &'a str,
    pub clearable: bool,
    pub pause: Option<Left>,
    pub hover: Option<Target>,
}

type Lines = &'static [&'static [(f32, f32)]];

// On a grid of 16 by 16.
const PIN: Lines = &[
    &[(5.0, 2.0), (11.0, 2.0)],
    &[(6.0, 2.0), (6.0, 7.0), (4.0, 10.0), (12.0, 10.0), (10.0, 7.0), (10.0, 2.0)],
    &[(8.0, 10.0), (8.0, 14.0)],
];
const PAUSE: Lines = &[&[(5.5, 3.0), (5.5, 13.0)], &[(10.5, 3.0), (10.5, 13.0)]];
const BIN: Lines = &[
    &[(3.0, 4.0), (13.0, 4.0)],
    &[(6.0, 4.0), (6.0, 2.0), (10.0, 2.0), (10.0, 4.0)],
    &[(4.5, 4.0), (5.0, 14.0), (11.0, 14.0), (11.5, 4.0)],
    &[(8.0, 7.0), (8.0, 11.0)],
];

pub struct Painter {
    fonts: FontSystem,
    glyphs: SwashCache,
}

impl Painter {
    pub fn new() -> Self {
        Self { fonts: FontSystem::new(), glyphs: SwashCache::new() }
    }

    pub fn paint(&mut self, view: &View, scale: f32) -> Option<Pixmap> {
        let theme = if is_dark() { DARK } else { LIGHT };
        let height = height(view.items.len(), view.pause);
        let cards_y = cards_y(view.pause);
        let size = |logical: i32| (logical as f32 * scale).round() as u32;
        let mut canvas = Pixmap::new(size(WIDTH), size(height))?;
        let whole = (0.0, 0.0, WIDTH as f32, height as f32);
        rounded(&mut canvas, whole, 8.0, theme.panel, Some((theme.edge, 1.0)), scale);
        self.header(&mut canvas, view, &theme, scale);
        if let Some(left) = view.pause {
            self.bar(&mut canvas, left, view.hover, &theme, scale);
        }
        if view.items.is_empty() {
            let text = if view.query.is_empty() { "Nothing copied yet" } else { "No matches" };
            let place = (PADDING as f32 + 12.0, (cards_y + 20) as f32, WIDTH as f32 - 40.0);
            self.text(&mut canvas, text, place, 1, Weight::NORMAL, theme.muted, scale);
        }
        for (row, item) in view.items.iter().enumerate() {
            let y = (cards_y + row as i32 * (CARD + GAP)) as f32;
            let card = (PADDING as f32, y, (WIDTH - 2 * PADDING) as f32, CARD as f32);
            let chosen = row == view.selected;
            let (color, ring) =
                if chosen { (theme.selected, Some((theme.ring, 2.0))) } else { (theme.card, None) };
            rounded(&mut canvas, card, 6.0, color, ring, scale);
            let words = item.text.split_whitespace().flat_map(|word| [word, " "]);
            let preview: String = words.flat_map(str::chars).take(PREVIEW_CHARS).collect();
            let place = (card.0 + 12.0, y, ACTIONS_X as f32 - card.0 - 18.0);
            self.text(&mut canvas, preview.trim_end(), place, 2, Weight::NORMAL, theme.text, scale);

            let mut action = |target, icon, y: f32, color| {
                let place = (ACTIONS_X as f32, y);
                if view.hover == Some(target) {
                    let area = (place.0, place.1, ACTION as f32, ACTION as f32);
                    rounded(&mut canvas, area, 4.0, theme.hover, None, scale);
                }
                draw_icon(&mut canvas, icon, place, color, scale);
            };
            if chosen || item.pinned {
                action(Target::Pin(row), PIN, y + 5.0, if item.pinned { theme.ring } else { theme.muted });
            }
            if chosen {
                action(Target::Delete(row), BIN, y + 31.0, theme.muted);
            }
        }
        Some(canvas)
    }

    /// The title, or what was typed, and the button.
    fn header(&mut self, canvas: &mut Pixmap, view: &View, theme: &Theme, scale: f32) {
        let (left, top) = (PADDING as f32, PADDING as f32);
        let (clear, pause) = (CLEAR_X as f32, PAUSE_X as f32);
        if view.query.is_empty() {
            self.text(
                canvas,
                "Clipboard",
                (left + 12.0, top + 2.0, 200.0),
                1,
                Weight::BOLD,
                theme.text,
                scale,
            );
        } else {
            let field = (left, top - 1.0, pause - left - 6.0, 26.0);
            rounded(canvas, field, 4.0, theme.field, Some((theme.field_edge, 1.0)), scale);
            let place = (left + 12.0, top + 2.0, field.2 - 24.0);
            let end = self.text(canvas, view.query, place, 0, Weight::NORMAL, theme.text, scale);
            rounded(canvas, (end, top + 3.0, 1.5, 18.0), 0.0, theme.text, None, scale);
        }
        if view.pause.is_none() {
            if view.hover == Some(Target::Pause) {
                rounded(canvas, (pause, top, ACTION as f32, ACTION as f32), 4.0, theme.hover, None, scale);
            }
            draw_icon(canvas, PAUSE, (pause, top), theme.text, scale);
        }
        if view.clearable {
            if view.hover == Some(Target::Clear) {
                rounded(canvas, (clear, top, CLEAR as f32, ACTION as f32), 4.0, theme.hover, None, scale);
            }
            self.text(
                canvas,
                "Clear all",
                (clear + 9.0, top + 2.0, 66.0),
                1,
                Weight::NORMAL,
                theme.text,
                scale,
            );
        }
    }

    /// Tells that copies aren't saved, and for how long.
    fn bar(&mut self, canvas: &mut Pixmap, left: Left, hover: Option<Target>, theme: &Theme, scale: f32) {
        let (x, y) = (PADDING as f32, (PADDING + HEADER) as f32);
        let area = (x, y, (WIDTH - 2 * PADDING) as f32, (BAR - GAP) as f32);
        rounded(canvas, area, 6.0, theme.selected, Some((theme.ring, 1.0)), scale);
        let text = match left {
            Left::UntilResumed => "Paused, not saving copies".into(),
            Left::Time(left) => format!("Paused, {} min left", left.as_secs().div_ceil(60)),
        };
        let y = BUTTONS_Y as f32;
        self.text(canvas, &text, (x + 12.0, y + 2.0, 240.0), 1, Weight::BOLD, theme.text, scale);
        let keep = (Target::Keep, "Keep paused", KEEP_X, KEEP);
        let resume = (Target::Resume, "Resume", RESUME_X, RESUME);
        let buttons = if left == Left::UntilResumed { vec![resume] } else { vec![keep, resume] };
        for (target, text, x, width) in buttons {
            let color = if hover == Some(target) { theme.hover } else { theme.card };
            rounded(canvas, (x as f32, y, width as f32, ACTION as f32), 4.0, color, None, scale);
            let place = (x as f32 + 10.0, y + 2.0, width as f32 - 12.0);
            self.text(canvas, text, place, 1, Weight::NORMAL, theme.text, scale);
        }
    }

    /// Up to `lines` lines. Two are centred in a card. With 0 it is one line that keeps its end instead
    /// of its start. Returns where the text ends: at its left if it is Arabic.
    #[allow(clippy::too_many_arguments)]
    fn text(
        &mut self,
        canvas: &mut Pixmap,
        text: &str,
        (x, y, width): (f32, f32, f32),
        lines: usize,
        weight: Weight,
        color: u32,
        scale: f32,
    ) -> f32 {
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(FONT * scale, LINE * scale));
        buffer.set_wrap(Wrap::WordOrGlyph);
        buffer.set_ellipsize(match lines {
            0 => Ellipsize::Start(EllipsizeHeightLimit::Lines(1)),
            _ => Ellipsize::End(EllipsizeHeightLimit::Lines(lines)),
        });
        buffer.set_size(Some(width * scale), None);
        let attrs = Attrs::new().family(Family::SansSerif).weight(weight);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.fonts, false);
        let used = buffer.layout_runs().count().max(1) as f32;
        let end = buffer.layout_runs().next().map_or(0.0, |run| {
            let edges = run.glyphs.iter().map(|glyph| if run.rtl { glyph.x } else { glyph.x + glyph.w });
            if run.rtl { edges.fold(width * scale, f32::min) } else { edges.fold(0.0, f32::max) }
        });
        let offset = if lines == 2 { (CARD as f32 - used * LINE) / 2.0 } else { 0.0 };
        let (left, top) = ((x * scale).round() as i32, ((y + offset) * scale).round() as i32);
        let (columns, rows) = (canvas.width() as i32, canvas.height() as i32);
        let pixels = canvas.pixels_mut();
        let color = Color::rgb((color >> 16) as u8, (color >> 8) as u8, color as u8);
        for run in buffer.layout_runs() {
            // The space where a line was broken is at the start of the next one.
            let space = run.glyphs.iter().find(|glyph| {
                let at_start =
                    if run.rtl { glyph.x + glyph.w >= width * scale - 0.5 } else { glyph.x <= 0.0 };
                at_start && run.text[glyph.start..glyph.end].trim().is_empty()
            });
            let space = space.map_or(0.0, |glyph| if run.rtl { glyph.w } else { -glyph.w });
            for glyph in run.glyphs {
                let glyph = glyph.physical((left as f32 + space, top as f32 + run.line_y), 1.0);
                self.glyphs.with_pixels(&mut self.fonts, glyph.cache_key, color, |x, y, color| {
                    let (x, y) = (glyph.x + x, glyph.y + y);
                    if (0..columns).contains(&x) && (0..rows).contains(&y) {
                        let pixel = &mut pixels[(y * columns + x) as usize];
                        *pixel = blend(*pixel, color);
                    }
                });
            }
        }
        x + end / scale
    }
}

fn draw_icon(canvas: &mut Pixmap, icon: Lines, (x, y): (f32, f32), color: u32, scale: f32) {
    let mut path = PathBuilder::new();
    for line in icon {
        path.move_to(line[0].0, line[0].1);
        line[1..].iter().for_each(|&(x, y)| path.line_to(x, y));
    }
    let Some(path) = path.finish() else { return };
    let pen =
        Stroke { width: 1.3, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
    // 14 of the 24 pixels, in the middle.
    let place = Transform::from_scale(scale * 14.0 / 16.0, scale * 14.0 / 16.0);
    let place = place.post_translate((x + 5.0) * scale, (y + 5.0) * scale);
    canvas.stroke_path(&path, &solid(color), &pen, place, None);
}

fn solid(color: u32) -> Paint<'static> {
    let mut paint = Paint { anti_alias: true, ..Paint::default() };
    paint.set_color_rgba8((color >> 16) as u8, (color >> 8) as u8, color as u8, 255);
    paint
}

fn blend(under: PremultipliedColorU8, over: Color) -> PremultipliedColorU8 {
    let alpha = u32::from(over.a());
    let mix =
        |over: u8, under: u8| ((u32::from(over) * alpha + u32::from(under) * (255 - alpha)) / 255) as u8;
    let a = mix(255, under.alpha());
    let part = |over, under| mix(over, under).min(a);
    PremultipliedColorU8::from_rgba(
        part(over.r(), under.red()),
        part(over.g(), under.green()),
        part(over.b(), under.blue()),
        a,
    )
    .unwrap_or(under)
}

/// A filled box, with an optional line just inside its edge.
fn rounded(
    canvas: &mut Pixmap,
    (x, y, w, h): (f32, f32, f32, f32),
    radius: f32,
    color: u32,
    line: Option<(u32, f32)>,
    scale: f32,
) {
    let inset = line.map_or(0.0, |(_, width)| width / 2.0);
    let Some(rect) = Rect::from_xywh(x + inset, y + inset, w - 2.0 * inset, h - 2.0 * inset) else { return };
    let r = radius - inset;
    let k = r * 0.5523; // makes a cubic curve a quarter circle
    let (l, t, rt, b) = (rect.left(), rect.top(), rect.right(), rect.bottom());
    let mut path = PathBuilder::new();
    path.move_to(l + r, t);
    path.line_to(rt - r, t);
    path.cubic_to(rt - r + k, t, rt, t + r - k, rt, t + r);
    path.line_to(rt, b - r);
    path.cubic_to(rt, b - r + k, rt - r + k, b, rt - r, b);
    path.line_to(l + r, b);
    path.cubic_to(l + r - k, b, l, b - r + k, l, b - r);
    path.line_to(l, t + r);
    path.cubic_to(l, t + r - k, l + r - k, t, l + r, t);
    path.close();
    let Some(path) = path.finish() else { return };
    let scale = Transform::from_scale(scale, scale);
    canvas.fill_path(&path, &solid(color), FillRule::Winding, scale, None);
    if let Some((color, width)) = line {
        canvas.stroke_path(&path, &solid(color), &Stroke { width, ..Stroke::default() }, scale, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mouse_finds_cards_and_buttons() {
        assert_eq!(target((50.0, 20.0), None), None);
        assert_eq!(target((300.0, 20.0), None), Some(Target::Clear));
        assert_eq!(target((50.0, 41.0), None), Some(Target::Card(0)));
        assert_eq!(target((50.0, 102.0), None), None, "between two cards");
        assert_eq!(target((50.0, 107.0), None), Some(Target::Card(1)));
        assert_eq!(target((330.0, 110.0), None), Some(Target::Pin(1)));
        assert_eq!(target((330.0, 160.0), None), Some(Target::Delete(1)));
        assert_eq!(target((357.0, 110.0), None), None);
        assert_eq!(target((260.0, 20.0), None), Some(Target::Pause));
    }

    #[test]
    fn a_pause_adds_a_bar_above_the_cards() {
        let (forever, soon) = (Some(Left::UntilResumed), Some(Left::Time(std::time::Duration::from_secs(5))));
        assert_eq!(target((260.0, 20.0), soon), None);
        assert_eq!(target((200.0, 50.0), soon), Some(Target::Keep));
        assert_eq!(target((200.0, 50.0), forever), None);
        assert_eq!(target((310.0, 50.0), forever), Some(Target::Resume));
        assert_eq!(target((50.0, 41.0 + BAR as f64), soon), Some(Target::Card(0)));
        assert_eq!(height(3, soon), height(3, None) + BAR);
    }
}
