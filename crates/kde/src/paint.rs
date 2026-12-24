//! Draws shapes and text into memory. Places are logical pixels from the origin of the canvas, times
//! the scale of the screen.

use std::collections::HashMap;
use std::rc::Rc;

use cosmic_text::{
    Align, Attrs, Buffer, CacheKey, Color, Ellipsize, EllipsizeHeightLimit, Family, FontSystem, Metrics,
    Shaping, SwashCache, Weight, Wrap, fontdb,
};
use tiny_skia::{
    BlendMode, FillRule, FilterQuality, GradientStop, LineCap, LineJoin, LinearGradient, Paint, Path,
    PathBuilder, Pattern, Pixmap, PixmapPaint, Point, PremultipliedColorU8, Shader, SpreadMode, Stroke,
    Transform,
};

use crate::honey::Seg;

/// A colour, and how much of it covers what is below.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ink(pub u32, pub f32);

impl Ink {
    fn skia(self) -> tiny_skia::Color {
        let [_, r, g, b] = self.0.to_be_bytes();
        tiny_skia::Color::from_rgba8(r, g, b, (self.1.clamp(0.0, 1.0) * 255.0).round() as u8)
    }

    fn text(self) -> Color {
        let [_, r, g, b] = self.0.to_be_bytes();
        Color::rgba(r, g, b, (self.1.clamp(0.0, 1.0) * 255.0).round() as u8)
    }
}

/// Between two colours.
pub fn mix(from: u32, to: u32, amount: f32) -> u32 {
    let (from, to) = (from.to_be_bytes(), to.to_be_bytes());
    let part = |index: usize| {
        let (from, to) = (f32::from(from[index]), f32::from(to[index]));
        (from + (to - from) * amount).round().clamp(0.0, 255.0) as u8
    };
    u32::from_be_bytes([0, part(1), part(2), part(3)])
}

#[derive(Clone, Copy, Debug)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub const fn area(x: f32, y: f32, w: f32, h: f32) -> Area {
    Area { x, y, w, h }
}

impl Area {
    pub fn has(self, (x, y): (f64, f64)) -> bool {
        let (x, y) = (x as f32, y as f32);
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }

    pub fn grown(self, by: f32) -> Self {
        area(self.x - by, self.y - by, self.w + 2.0 * by, self.h + 2.0 * by)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Font {
    Sans,
    Mono,
}

#[derive(Clone, Copy)]
pub struct Style {
    pub font: Font,
    pub size: f32,
    pub weight: u16,
    pub line: f32,
}

pub const fn sans(size: f32, weight: u16, line: f32) -> Style {
    Style { font: Font::Sans, size, weight, line }
}

pub const fn mono(size: f32, line: f32) -> Style {
    Style { font: Font::Mono, size, weight: 500, line }
}

/// How text fills its width.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Fit {
    /// One line. Arabic starts at the right.
    Line,
    /// One line that keeps its end instead of its start.
    KeepEnd,
    Center,
    Right,
    Wrap,
}

/// Text with the place of every glyph.
pub struct Shaped {
    glyphs: Vec<(CacheKey, i32, i32, Option<Color>)>,
    /// Logical size of what is drawn.
    pub width: f32,
    pub height: f32,
    /// Where the text ends: at its left if it is Arabic.
    pub end: f32,
}

#[derive(PartialEq, Eq, Hash)]
struct Key {
    text: String,
    colors: Vec<(usize, u32)>,
    font: Font,
    fit: Fit,
    /// Size, weight, line height, width and scale.
    numbers: [u32; 5],
}

/// Fonts, and the text that was shaped with them.
pub struct Fonts {
    system: FontSystem,
    glyphs: SwashCache,
    shaped: HashMap<Key, Rc<Shaped>>,
    /// The last panels without their contents. The shadow takes long to draw.
    panels: Vec<([u32; 9], Pixmap)>,
}

const FONTS: [&[u8]; 4] = [
    include_bytes!("../fonts/InterVariable.ttf"),
    include_bytes!("../fonts/JetBrainsMono-Medium.ttf"),
    include_bytes!("../fonts/NotoSansArabic-Regular.ttf"),
    include_bytes!("../fonts/NotoSansArabic-Medium.ttf"),
];
/// Shaped texts to keep. Shaping is the slow part, and most frames of a motion show the same text.
const MAX_SHAPED: usize = 600;

impl Fonts {
    pub fn new() -> Self {
        // The ones of the system are for what these don't have, like emoji and Chinese.
        let own = FONTS.map(|font| fontdb::Source::Binary(std::sync::Arc::new(font)));
        Self {
            system: FontSystem::new_with_fonts(own),
            glyphs: SwashCache::new(),
            shaped: HashMap::new(),
            panels: Vec::new(),
        }
    }

    /// A new picture with a glass panel, its shadow and its edge.
    pub fn panel(
        &mut self,
        (size, origin): ((f32, f32), (f32, f32)),
        area: Area,
        radius: f32,
        glass: Ink,
        scale: f32,
    ) -> Option<Canvas> {
        let Area { x, y, w, h } = area;
        let key = [size.0, size.1, origin.0, x, y, w, h, glass.1, scale].map(f32::to_bits);
        if let Some((_, map)) = self.panels.iter().find(|(old, _)| *old == key) {
            return Some(Canvas { map: map.clone(), scale, origin });
        }
        let mut canvas = Canvas::new(size, origin, scale)?;
        canvas.panel(area, radius, glass);
        if self.panels.len() >= 4 {
            self.panels.remove(0);
        }
        self.panels.push((key, canvas.map.clone()));
        Some(canvas)
    }

    /// `parts` follow each other. Those without a colour get the one that is drawn with.
    pub fn shape(
        &mut self,
        parts: &[(&str, Option<u32>)],
        style: Style,
        width: f32,
        fit: Fit,
        scale: f32,
    ) -> Rc<Shaped> {
        let key = Key {
            text: parts.iter().map(|(text, _)| *text).collect(),
            colors: parts.iter().filter_map(|(text, color)| Some((text.len(), (*color)?))).collect(),
            font: style.font,
            fit,
            numbers: [style.size, f32::from(style.weight), style.line, width, scale].map(f32::to_bits),
        };
        if let Some(shaped) = self.shaped.get(&key) {
            return shaped.clone();
        }
        if self.shaped.len() >= MAX_SHAPED {
            self.shaped.clear();
        }
        let shaped = Rc::new(self.shape_new(parts, style, width, fit, scale));
        self.shaped.insert(key, shaped.clone());
        shaped
    }

    fn shape_new(
        &mut self,
        parts: &[(&str, Option<u32>)],
        style: Style,
        width: f32,
        fit: Fit,
        scale: f32,
    ) -> Shaped {
        let mut buffer = Buffer::new(&mut self.system, Metrics::new(style.size * scale, style.line * scale));
        match fit {
            Fit::Wrap => buffer.set_wrap(Wrap::WordOrGlyph),
            _ => {
                buffer.set_wrap(Wrap::WordOrGlyph);
                let one = EllipsizeHeightLimit::Lines(1);
                buffer.set_ellipsize(if fit == Fit::KeepEnd {
                    Ellipsize::Start(one)
                } else {
                    Ellipsize::End(one)
                });
            }
        }
        buffer.set_size(Some(width * scale), None);
        let family = Family::Name(match style.font {
            Font::Sans => "Inter Variable",
            Font::Mono => "JetBrains Mono",
        });
        let attrs = Attrs::new().family(family).weight(Weight(style.weight));
        let align = match fit {
            Fit::Center => Some(Align::Center),
            Fit::Right => Some(Align::Right),
            _ => None,
        };
        let spans = parts.iter().map(|&(text, color)| match color {
            Some(color) => (text, attrs.clone().color(Ink(color, 1.0).text())),
            None => (text, attrs.clone()),
        });
        buffer.set_rich_text(spans, &attrs, Shaping::Advanced, align);
        buffer.shape_until_scroll(&mut self.system, false);

        let mut shaped = Shaped { glyphs: Vec::new(), width: 0.0, height: 0.0, end: 0.0 };
        for (index, run) in buffer.layout_runs().enumerate() {
            // The space where a line was broken is at the start of the next one.
            let space = run.glyphs.iter().find(|glyph| {
                let at_start =
                    if run.rtl { glyph.x + glyph.w >= width * scale - 0.5 } else { glyph.x <= 0.0 };
                index > 0 && at_start && run.text[glyph.start..glyph.end].trim().is_empty()
            });
            let space = space.map_or(0.0, |glyph| if run.rtl { glyph.w } else { -glyph.w });
            for glyph in run.glyphs {
                let place = glyph.physical((space, run.line_y), 1.0);
                shaped.glyphs.push((place.cache_key, place.x, place.y, glyph.color_opt));
            }
            if index == 0 {
                let edges = run.glyphs.iter().map(|glyph| if run.rtl { glyph.x } else { glyph.x + glyph.w });
                let start = if run.rtl { width * scale } else { 0.0 };
                shaped.end = edges.fold(start, if run.rtl { f32::min } else { f32::max }) / scale;
            }
            shaped.width = shaped.width.max(run.line_w / scale);
            shaped.height = (run.line_top + run.line_height) / scale;
        }
        shaped
    }
}

/// A picture, with the place of 0,0 in it.
pub struct Canvas {
    pub map: Pixmap,
    pub scale: f32,
    pub origin: (f32, f32),
}

impl Canvas {
    pub fn new(size: (f32, f32), origin: (f32, f32), scale: f32) -> Option<Self> {
        let map = Pixmap::new((size.0 * scale).round() as u32, (size.1 * scale).round() as u32)?;
        Some(Self { map, scale, origin })
    }

    fn place(&self) -> Transform {
        Transform::from_translate(self.origin.0, self.origin.1).post_scale(self.scale, self.scale)
    }

    fn fill_with(&mut self, path: &Path, shader: Shader, blend_mode: BlendMode) {
        let paint = Paint { shader, blend_mode, anti_alias: true, ..Paint::default() };
        self.map.fill_path(path, &paint, FillRule::Winding, self.place(), None);
    }

    /// Fill a shape, on top of what is there.
    pub fn fill(&mut self, path: &Path, ink: Ink) {
        self.fill_with(path, Shader::SolidColor(ink.skia()), BlendMode::SourceOver);
    }

    /// Fill a shape, instead of what is there.
    pub fn replace(&mut self, path: &Path, ink: Ink) {
        self.fill_with(path, Shader::SolidColor(ink.skia()), BlendMode::Source);
    }

    pub fn erase(&mut self, area: Area) {
        self.replace_area(area, Ink(0, 0.0));
    }

    pub fn replace_area(&mut self, area: Area, ink: Ink) {
        if let Some(path) = rounded(area, 0.0) {
            self.replace(&path, ink);
        }
    }

    pub fn line(&mut self, path: &Path, ink: Ink, width: f32) {
        self.stroke(path, Shader::SolidColor(ink.skia()), width);
    }

    fn stroke(&mut self, path: &Path, shader: Shader, width: f32) {
        let paint = Paint { shader, anti_alias: true, ..Paint::default() };
        let pen = Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
        self.map.stroke_path(path, &paint, &pen, self.place(), None);
    }

    pub fn rounded(&mut self, area: Area, radius: f32, ink: Ink) {
        if let Some(path) = rounded(area, radius) {
            self.fill(&path, ink);
        }
    }

    /// A glass panel with its shadow and edge. Nothing may be drawn there before.
    fn panel(&mut self, area: Area, radius: f32, glass: Ink) {
        self.shadow(area, 1.0);
        let (Some(inside), Some(edge)) = (rounded(area, radius), rounded(area.grown(0.5), radius + 0.5))
        else {
            return;
        };
        self.replace(&inside, glass);
        self.line(&edge, Ink(0xffffff, 0.13), 1.0);
        // Light on the top edge. It fades out where the corners turn down.
        let light = LinearGradient::new(
            Point::from_xy(0.0, area.y),
            Point::from_xy(0.0, area.y + radius),
            vec![
                GradientStop::new(0.0, Ink(0xffffff, 0.16).skia()),
                GradientStop::new(1.0, Ink(0xffffff, 0.0).skia()),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        );
        if let (Some(light), Some(path)) = (light, rounded(area.grown(-0.5), radius - 0.5)) {
            self.stroke(&path, light, 1.0);
        }
    }

    /// The design's `0 28px 60px`. A blurred box is one curve across times one curve down.
    pub fn shadow(&mut self, area: Area, strength: f32) {
        if strength <= 0.0 {
            return;
        }
        const SIGMA: f32 = 30.0;
        let along = |start: f32, length: f32, origin: f32, pixels: u32| -> Vec<f32> {
            let covered = |at: f32| {
                // Close to the integral of a bell curve.
                1.0 / (1.0 + (-1.7 * at / SIGMA).exp())
            };
            (0..pixels)
                .map(|pixel| (pixel as f32 + 0.5) / self.scale - origin)
                .map(|at| (covered(at - start) - covered(at - start - length)).max(0.0))
                .collect()
        };
        let across = along(area.x, area.w, self.origin.0, self.map.width());
        let down = along(area.y + 28.0, area.h, self.origin.1, self.map.height());
        let width = self.map.width() as usize;
        for (row, &down) in self.map.pixels_mut().chunks_exact_mut(width).zip(&down) {
            for (pixel, &across) in row.iter_mut().zip(&across) {
                let alpha = 0.5 * strength * down * across;
                // It has to end inside the picture, or its edge would show.
                let alpha = ((alpha - 0.012) * 255.0).max(0.0);
                let part = |color: f32| (color * alpha / 255.0) as u8;
                if let Some(shade) =
                    PremultipliedColorU8::from_rgba(part(5.0), part(9.0), part(14.0), alpha as u8)
                {
                    *pixel = shade;
                }
            }
        }
    }

    pub fn icon(&mut self, icon: &[Seg], (x, y): (f32, f32), size: f32, ink: Ink, width: f32) {
        let zoom = size / 16.0;
        if let Some(path) =
            path(icon).and_then(|path| path.transform(Transform::from_scale(zoom, zoom).post_translate(x, y)))
        {
            self.line(&path, ink, width * zoom);
        }
    }

    pub fn dot(&mut self, (x, y): (f32, f32), radius: f32, ink: Ink) {
        if let Some(path) = PathBuilder::from_circle(x, y, radius) {
            self.fill(&path, ink);
        }
    }

    pub fn ring(&mut self, (x, y): (f32, f32), radius: f32, ink: Ink, width: f32) {
        if let Some(path) = PathBuilder::from_circle(x, y, radius) {
            self.line(&path, ink, width);
        }
    }

    /// Returns the text, to know its size.
    pub fn text(
        &mut self,
        fonts: &mut Fonts,
        text: &str,
        (x, y, width): (f32, f32, f32),
        style: Style,
        fit: Fit,
        ink: Ink,
    ) -> Rc<Shaped> {
        let shaped = fonts.shape(&[(text, None)], style, width, fit, self.scale);
        self.glyphs(fonts, &shaped, (x, y), ink);
        shaped
    }

    pub fn glyphs(&mut self, fonts: &mut Fonts, shaped: &Shaped, (x, y): (f32, f32), ink: Ink) {
        let left = ((x + self.origin.0) * self.scale).round() as i32;
        let top = ((y + self.origin.1) * self.scale).round() as i32;
        let (columns, rows) = (self.map.width() as i32, self.map.height() as i32);
        let far = (100.0 * self.scale) as i32; // larger than any glyph
        let pixels = self.map.pixels_mut();
        let ink = ink.text();
        for &(key, x, y, color) in &shaped.glyphs {
            let (x, y) = (left + x, top + y);
            if !(-far..rows + far).contains(&y) || !(-far..columns + far).contains(&x) {
                continue;
            }
            fonts.glyphs.with_pixels(&mut fonts.system, key, color.unwrap_or(ink), |dx, dy, color| {
                let (x, y) = (x + dx, y + dy);
                if (0..columns).contains(&x) && (0..rows).contains(&y) {
                    let pixel = &mut pixels[(y * columns + x) as usize];
                    *pixel = blend(*pixel, color);
                }
            });
        }
    }

    /// Put another picture on top, with its origin at a place.
    pub fn put(&mut self, other: &Canvas, (x, y): (f32, f32), opacity: f32) {
        let paint = PixmapPaint {
            opacity: opacity.clamp(0.0, 1.0),
            blend_mode: BlendMode::SourceOver,
            quality: FilterQuality::Nearest,
        };
        let left = ((x + self.origin.0 - other.origin.0) * self.scale).round() as i32;
        let top = ((y + self.origin.1 - other.origin.1) * self.scale).round() as i32;
        self.map.draw_pixmap(left, top, other.map.as_ref(), &paint, Transform::identity(), None);
    }

    /// The same, but only what is inside a shape on this canvas.
    pub fn put_inside(&mut self, path: &Path, other: &Canvas, (x, y): (f32, f32), opacity: f32) {
        let place = Transform::from_scale(1.0 / other.scale, 1.0 / other.scale)
            .post_translate(x - other.origin.0, y - other.origin.1);
        let (spread, opacity) = (SpreadMode::Pad, opacity.clamp(0.0, 1.0));
        let shader = Pattern::new(other.map.as_ref(), spread, FilterQuality::Nearest, opacity, place);
        self.fill_with(path, shader, BlendMode::SourceOver);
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

pub fn path(segments: &[Seg]) -> Option<Path> {
    let mut path = PathBuilder::new();
    for segment in segments {
        match *segment {
            Seg::Move(x, y) => path.move_to(x, y),
            Seg::Line(x, y) => path.line_to(x, y),
            Seg::Cubic(a, b, c, d, x, y) => path.cubic_to(a, b, c, d, x, y),
            Seg::Close => path.close(),
        }
    }
    path.finish()
}

pub fn rounded(Area { x, y, w, h }: Area, radius: f32) -> Option<Path> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let r = radius.min(w / 2.0).min(h / 2.0).max(0.0);
    let k = r * 0.5523; // makes a cubic curve a quarter circle
    let (right, bottom) = (x + w, y + h);
    path(&[
        Seg::Move(x + r, y),
        Seg::Line(right - r, y),
        Seg::Cubic(right - r + k, y, right, y + r - k, right, y + r),
        Seg::Line(right, bottom - r),
        Seg::Cubic(right, bottom - r + k, right - r + k, bottom, right - r, bottom),
        Seg::Line(x + r, bottom),
        Seg::Cubic(x + r - k, bottom, x, bottom - r + k, x, bottom - r),
        Seg::Line(x, y + r),
        Seg::Cubic(x, y + r - k, x + r - k, y, x + r, y),
        Seg::Close,
    ])
}
