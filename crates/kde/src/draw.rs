//! Draws the popup into memory. Sizes are logical pixels, times the scale of the screen.

use std::fs;

use cosmic_text::{
    Attrs, Buffer, Color, Ellipsize, EllipsizeHeightLimit, Family, FontSystem, Metrics, Shaping, SwashCache,
    Weight, Wrap,
};
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, PremultipliedColorU8, Rect, Stroke, Transform};
use vstack_ipc::Item;

pub const WIDTH: i32 = 360;
pub const VISIBLE: usize = 6;
const PADDING: i32 = 8;
const HEADER: i32 = 32;
const CARD: i32 = 60;
const GAP: i32 = 6;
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
}

const DARK: Theme = Theme {
    panel: 0x202020,
    edge: 0x3d3d3d,
    text: 0xf2f2f2,
    muted: 0xa8a8a8,
    card: 0x2d2d2d,
    selected: 0x383838,
    ring: 0xffc247,
};
const LIGHT: Theme = Theme {
    panel: 0xf3f3f3,
    edge: 0xcfcfcf,
    text: 0x1b1b1b,
    muted: 0x606060,
    card: 0xffffff,
    selected: 0xeceef6,
    ring: 0x1d2b64,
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

pub fn height(items: usize) -> i32 {
    let cards = items.clamp(1, VISIBLE) as i32;
    PADDING + HEADER + cards * CARD + (cards - 1) * GAP + PADDING
}

/// Which visible card is at this height, counted from the top one.
pub fn card_at(y: f64) -> Option<usize> {
    let y = y as i32 - PADDING - HEADER;
    (y >= 0 && y % (CARD + GAP) < CARD).then_some((y / (CARD + GAP)) as usize)
}

pub struct Painter {
    fonts: FontSystem,
    glyphs: SwashCache,
}

impl Painter {
    pub fn new() -> Self {
        Self { fonts: FontSystem::new(), glyphs: SwashCache::new() }
    }

    pub fn paint(&mut self, items: &[Item], top: usize, selected: usize, scale: f32) -> Option<Pixmap> {
        let theme = if is_dark() { DARK } else { LIGHT };
        let height = height(items.len());
        let size = |logical: i32| (logical as f32 * scale).round() as u32;
        let mut canvas = Pixmap::new(size(WIDTH), size(height))?;
        let whole = (0.0, 0.0, WIDTH as f32, height as f32);
        rounded(&mut canvas, whole, 8.0, theme.panel, Some((theme.edge, 1.0)), scale);
        let title = (PADDING as f32 + 12.0, PADDING as f32 + 4.0, 200.0);
        self.text(&mut canvas, "Clipboard", title, 1, Weight::BOLD, theme.text, scale);
        if items.is_empty() {
            let place = (PADDING as f32 + 12.0, (PADDING + HEADER + 20) as f32, WIDTH as f32 - 40.0);
            self.text(&mut canvas, "Nothing copied yet", place, 1, Weight::NORMAL, theme.muted, scale);
        }
        for (row, item) in items.iter().skip(top).take(VISIBLE).enumerate() {
            let y = (PADDING + HEADER + row as i32 * (CARD + GAP)) as f32;
            let card = (PADDING as f32, y, (WIDTH - 2 * PADDING) as f32, CARD as f32);
            let chosen = top + row == selected;
            let (color, ring) =
                if chosen { (theme.selected, Some((theme.ring, 2.0))) } else { (theme.card, None) };
            rounded(&mut canvas, card, 6.0, color, ring, scale);
            let words = item.text.split_whitespace().flat_map(|word| [word, " "]);
            let preview: String = words.flat_map(str::chars).take(PREVIEW_CHARS).collect();
            let place = (card.0 + 12.0, y, card.2 - 24.0);
            self.text(&mut canvas, preview.trim_end(), place, 2, Weight::NORMAL, theme.text, scale);
        }
        Some(canvas)
    }

    /// Up to `lines` lines. With two, they are centred in a card.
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
    ) {
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(FONT * scale, LINE * scale));
        buffer.set_wrap(Wrap::WordOrGlyph);
        buffer.set_ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(lines)));
        buffer.set_size(Some(width * scale), None);
        let attrs = Attrs::new().family(Family::SansSerif).weight(weight);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.fonts, false);
        let used = buffer.layout_runs().count().max(1) as f32;
        let offset = if lines == 2 { (CARD as f32 - used * LINE) / 2.0 } else { 0.0 };
        let (left, top) = ((x * scale).round() as i32, ((y + offset) * scale).round() as i32);
        let (columns, rows) = (canvas.width() as i32, canvas.height() as i32);
        let pixels = canvas.pixels_mut();
        let color = Color::rgb((color >> 16) as u8, (color >> 8) as u8, color as u8);
        buffer.draw(&mut self.fonts, &mut self.glyphs, color, |x, y, w, h, color| {
            for y in (top + y).max(0)..(top + y + h as i32).min(rows) {
                for x in (left + x).max(0)..(left + x + w as i32).min(columns) {
                    let pixel = &mut pixels[(y * columns + x) as usize];
                    *pixel = blend(*pixel, color);
                }
            }
        });
    }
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
    let paint = |color: u32| {
        let mut paint = Paint { anti_alias: true, ..Paint::default() };
        paint.set_color_rgba8((color >> 16) as u8, (color >> 8) as u8, color as u8, 255);
        paint
    };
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
    canvas.fill_path(&path, &paint(color), FillRule::Winding, scale, None);
    if let Some((color, width)) = line {
        canvas.stroke_path(&path, &paint(color), &Stroke { width, ..Stroke::default() }, scale, None);
    }
}
