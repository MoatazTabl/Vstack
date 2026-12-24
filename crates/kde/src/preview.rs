//! The window beside the list that shows one clip in full. It drips out of the list like honey.
//! x = 0 is the right edge of the list and y = 0 is its top, or the left edge if it opens to the left.

use std::collections::BTreeSet;

use crate::honey::{Seg, honey};
use crate::kind::{Kind, Part, color_values, parts};
use crate::look::{
    CLIPS_Y, DARK, FULL, Face, HEADING, MAIN, PITCH, QUIET, RADIUS, SECOND, THEME, WHITE, ink_on,
    starts_right_to_left,
};
use crate::paint::{Area, Canvas, Fit, Fonts, Ink, area, mix, mono, path, rounded, sans};

pub const WIDTH: f32 = 416.0;
/// Between the list and the preview.
pub const GAP: f32 = 16.0;
/// Around the area that the drop can reach, for the shadow.
const SIDE: f32 = 60.0;
const TOP: f32 = 34.0;
const BOTTOM: f32 = 92.0;
/// `honey` starts to count 20 px above the list.
const HONEY_TOP: f32 = 20.0;
const LINE: f32 = 26.0;
const BOX: Area = area(12.0, 62.0, WIDTH - 24.0, FULL - 62.0 - 68.0);
const CLOSE: Area = area(WIDTH - 54.0, 9.0, 44.0, 44.0);
const BUTTONS_Y: f32 = FULL - 56.0;
const CLEAR_WIDTH: f32 = 116.0;
/// Of a long text. The rest is pasted too, but not shown.
const MAX_CHARS: usize = 20_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    /// To drag it by.
    Header,
    Close,
    /// Of the code.
    Line(usize),
    /// One of the ways to write a colour.
    Value(usize),
    Paste,
    /// Select no lines.
    Clear,
}

/// What to show.
pub struct Preview<'a> {
    pub face: &'a Face,
    pub text: &'a str,
    /// Whether there is more text than this, and it is on its way.
    pub partial: bool,
    pub lines: &'a BTreeSet<usize>,
    pub scroll: (f32, f32),
    pub hover: Option<Target>,
    /// Whether it opens to the left of the list.
    pub mirrored: bool,
}

/// The size of the picture, and the place of 0,0 in it.
pub fn picture(mirrored: bool) -> ((f32, f32), (f32, f32)) {
    let width = SIDE + GAP + WIDTH + SIDE;
    let x = if mirrored { width - SIDE } else { SIDE };
    ((width, TOP + FULL + BOTTOM), (x, TOP))
}

/// The finished window.
pub fn window(mirrored: bool) -> Area {
    area(if mirrored { -GAP - WIDTH } else { GAP }, 0.0, WIDTH, FULL)
}

impl Preview<'_> {
    fn code(&self) -> Option<crate::kind::Language> {
        if let Kind::Code(language) = self.face.kind { Some(language) } else { None }
    }

    /// `position` counts from the corner of the window.
    pub fn target(&self, position: (f64, f64)) -> Option<Target> {
        let y = position.1 as f32;
        if CLOSE.has(position) {
            return Some(Target::Close);
        }
        if y < BOX.y {
            return Some(Target::Header);
        }
        if BOX.has(position) {
            if self.code().is_some() {
                let line = ((y - BOX.y - 10.0 + self.scroll.1) / LINE).floor();
                let known = line >= 0.0 && (line as usize) < self.text.lines().count();
                return known.then_some(Target::Line(line as usize));
            }
            let value = (0..3).find(|&index| value(index).has(position));
            return value.filter(|_| matches!(self.face.kind, Kind::Color(_))).map(Target::Value);
        }
        let (paste, clear) = self.buttons();
        if paste.has(position) {
            return Some(Target::Paste);
        }
        clear.filter(|clear| clear.has(position)).map(|_| Target::Clear)
    }

    fn buttons(&self) -> (Area, Option<Area>) {
        if self.lines.is_empty() {
            return (area(12.0, BUTTONS_Y, WIDTH - 24.0, 44.0), None);
        }
        let clear = area(WIDTH - 12.0 - CLEAR_WIDTH, BUTTONS_Y, CLEAR_WIDTH, 44.0);
        (area(12.0, BUTTONS_Y, WIDTH - 32.0 - CLEAR_WIDTH, 44.0), Some(clear))
    }

    /// How far it can be scrolled.
    pub fn extent(&self, fonts: &mut Fonts, scale: f32) -> (f32, f32) {
        let (width, height) = match self.face.kind {
            Kind::Color(_) => return (0.0, 0.0),
            Kind::Code(_) => {
                let longest =
                    self.text.lines().map(|line| line.chars().count().min(MAX_LINE)).max().unwrap_or(0);
                (40.0 + longest as f32 * 7.8 + 16.0, self.text.lines().count() as f32 * LINE + 20.0)
            }
            _ => (0.0, self.shape(fonts, scale).height + 40.0),
        };
        ((width - BOX.w).max(0.0), (height - BOX.h).max(0.0))
    }

    fn shape(&self, fonts: &mut Fonts, scale: f32) -> std::rc::Rc<crate::paint::Shaped> {
        let end = self.text.char_indices().nth(MAX_CHARS).map(|(index, _)| index);
        let text = end.map_or_else(|| self.text.into(), |end| format!("{}…", &self.text[..end]));
        let style =
            if starts_right_to_left(self.text) { sans(18.0, 400, 29.7) } else { sans(16.0, 400, 26.4) };
        fonts.shape(&[(&text, None)], style, BOX.w - 40.0, Fit::Wrap, scale)
    }

    /// `progress` goes from 0 to 1 while it opens. `row` is the clip that it comes from, among the
    /// visible ones. `kept` is what was drawn inside before, if that didn't change.
    pub fn paint(
        &self,
        fonts: &mut Fonts,
        progress: f32,
        row: usize,
        blur: bool,
        scale: f32,
        kept: &mut Option<Canvas>,
    ) -> Option<Canvas> {
        let (size, origin) = picture(self.mirrored);
        let window = window(self.mirrored);
        let accent = THEME.solid(self.face.kind);
        if progress >= 1.0 {
            let mut canvas = fonts.panel((size, origin), window, RADIUS, THEME.panel(blur), scale)?;
            self.content(&mut canvas, fonts, accent)?;
            return Some(canvas);
        }
        let mut canvas = Canvas::new(size, origin, scale)?;
        canvas.shadow(window, (progress - 0.82) / 0.18);
        let shape = path(&self.drop_shape(progress, row))?;
        let color = mix(accent, THEME.glass, ((progress - 0.3) / 0.42).clamp(0.0, 1.0));
        canvas.replace(&shape, Ink(color, 1.0));
        if progress < 0.5 {
            // It starts behind the list, and would show through the glass there.
            canvas.erase(if self.mirrored {
                area(0.0, -TOP, SIDE, size.1)
            } else {
                area(-SIDE, -TOP, SIDE, size.1)
            });
        }
        let seen = (progress - 0.5) / 0.2;
        if seen > 0.0 {
            // It is in its place from the start, and the drop uncovers it.
            if kept.is_none() {
                let mut content = Canvas::new(size, origin, scale)?;
                self.content(&mut content, fonts, accent)?;
                if let Some(edge) = rounded(window.grown(-0.5), RADIUS - 0.5) {
                    content.line(&edge, Ink(WHITE, 0.13), 1.0);
                }
                *kept = Some(content);
            }
            canvas.put_inside(&shape, kept.as_ref()?, (0.0, 0.0), seen);
        }
        Some(canvas)
    }

    fn drop_shape(&self, progress: f32, row: usize) -> Vec<Seg> {
        let from = HONEY_TOP + CLIPS_Y + 23.0 + row as f32 * PITCH;
        let x = |x: f32| if self.mirrored { -x } else { x };
        let y = |y: f32| y - HONEY_TOP;
        let place = |segment| match segment {
            Seg::Move(a, b) => Seg::Move(x(a), y(b)),
            Seg::Line(a, b) => Seg::Line(x(a), y(b)),
            Seg::Cubic(a, b, c, d, e, f) => Seg::Cubic(x(a), y(b), x(c), y(d), x(e), y(f)),
            Seg::Close => Seg::Close,
        };
        honey(progress, from).into_iter().map(place).collect()
    }

    fn content(&self, canvas: &mut Canvas, fonts: &mut Fonts, accent: u32) -> Option<()> {
        // From here on, 0,0 is the corner of the window.
        let origin = canvas.origin;
        canvas.origin.0 += window(self.mirrored).x;
        canvas.rounded(area(20.0, 17.0, 10.0, 28.0), 5.0, Ink(accent, 1.0));
        let (title, details) = self.titles();
        canvas.text(fonts, title, (42.0, 13.5, 300.0), HEADING, Fit::Line, Ink(MAIN, 1.0));
        canvas.text(fonts, &details, (42.0, 34.0, 310.0), sans(12.0, 400, 15.0), Fit::Line, Ink(SECOND, 1.0));
        if self.hover == Some(Target::Close) {
            canvas.rounded(CLOSE, 22.0, Ink(WHITE, 0.08));
        }
        for line in [[(2.0, 2.0), (12.0, 12.0)], [(12.0, 2.0), (2.0, 12.0)]] {
            let [from, to] = line.map(|(x, y)| (CLOSE.x + 15.0 + x, CLOSE.y + 15.0 + y));
            let line = path(&[Seg::Move(from.0, from.1), Seg::Line(to.0, to.1)]);
            line.iter().for_each(|line| canvas.line(line, Ink(MAIN, 1.0), 1.7));
        }

        let back = if let Kind::Color(_) = self.face.kind { Ink(accent, 1.0) } else { Ink(WHITE, 0.06) };
        canvas.rounded(BOX, 18.0, back);
        let mut inside = Canvas::new((BOX.w, BOX.h), (0.0, 0.0), canvas.scale)?;
        match self.face.kind {
            Kind::Color(color) => values(&mut inside, fonts, color, self.hover),
            Kind::Code(_) => self.lines(&mut inside, fonts),
            _ => {
                let shaped = self.shape(fonts, canvas.scale);
                inside.glyphs(fonts, &shaped, (20.0, 20.0 - self.scroll.1), Ink(MAIN, 1.0));
            }
        }
        let extent = self.extent(fonts, canvas.scale).1;
        if extent > 0.0 {
            let length = (BOX.h * BOX.h / (BOX.h + extent)).max(30.0);
            let y = 6.0 + (BOX.h - 12.0 - length) * self.scroll.1 / extent;
            inside.rounded(area(BOX.w - 9.0, y, 4.0, length), 2.0, Ink(WHITE, 0.45));
        }
        canvas.put_inside(&rounded(BOX, 18.0)?, &inside, (BOX.x, BOX.y), 1.0);

        let (paste, clear) = self.buttons();
        let ink = ink_on(accent);
        canvas.rounded(paste, 22.0, Ink(accent, 1.0));
        if self.hover == Some(Target::Paste) {
            canvas.rounded(paste, 22.0, Ink(if ink == DARK { WHITE } else { DARK }, 0.12));
        }
        let label = match self.lines.len() {
            0 => "Paste".into(),
            1 => "Paste 1 line".into(),
            count => format!("Paste {count} lines"),
        };
        let place = (paste.x, paste.y + 13.0, paste.w);
        canvas.text(fonts, &label, place, sans(14.0, 600, 18.0), Fit::Center, Ink(ink, 1.0));
        if let Some(clear) = clear {
            canvas.rounded(
                clear,
                22.0,
                if self.hover == Some(Target::Clear) { Ink(WHITE, 0.2) } else { QUIET },
            );
            let place = (clear.x, clear.y + 13.0, clear.w);
            canvas.text(fonts, "Clear lines", place, sans(14.0, 500, 18.0), Fit::Center, Ink(MAIN, 1.0));
        }
        canvas.origin = origin;
        Some(())
    }

    fn titles(&self) -> (&'static str, String) {
        let details = &self.face.details;
        let title = match self.face.kind {
            Kind::Text => "Text",
            Kind::Link => "Link",
            Kind::Color(_) => "Colour",
            Kind::Code(language) => language.name(),
        };
        let details = match self.text.lines().count() {
            _ if self.partial => "Loading the rest".into(),
            _ if self.code().is_none() => details.clone(),
            1 => format!("1 line, {details}"),
            count => format!("{count} lines, {details}"),
        };
        (title, details)
    }

    fn lines(&self, canvas: &mut Canvas, fonts: &mut Fonts) {
        let Some(language) = self.code() else { return };
        let first = ((self.scroll.1 - 10.0) / LINE).max(0.0) as usize;
        let scale = canvas.scale;
        for (index, line) in self.text.lines().enumerate().skip(first).take((BOX.h / LINE) as usize + 2) {
            let y = 10.0 + index as f32 * LINE - self.scroll.1;
            let chosen = self.lines.contains(&index);
            if chosen {
                canvas.rounded(area(0.0, y, BOX.w, LINE), 0.0, Ink(THEME.code, 0.24));
            } else if self.hover == Some(Target::Line(index)) {
                canvas.rounded(area(0.0, y, BOX.w, LINE), 0.0, Ink(WHITE, 0.08));
            }
            let end = line.char_indices().nth(MAX_LINE).map_or(line.len(), |(index, _)| index);
            let line = line[..end].replace('\t', "    ");
            let colored: Vec<(&str, Option<u32>)> = parts(&line, language)
                .into_iter()
                .map(|(text, part)| (text, Some(part_color(part))))
                .collect();
            if !colored.is_empty() {
                let shaped = fonts.shape(&colored, mono(13.0, LINE), 1e5, Fit::Line, scale);
                canvas.glyphs(fonts, &shaped, (40.0 - self.scroll.0, y), Ink(MAIN, 1.0));
            }
            // Numbers stay in view, so the code goes under them.
            if self.scroll.0 > 0.0 {
                canvas.replace_area(
                    area(0.0, y, 34.0, LINE),
                    if chosen { Ink(0x4b4838, 1.0) } else { Ink(0x20242a, 1.0) },
                );
            }
            let ink = Ink(if chosen { THEME.code } else { 0xaab4c0 }, 1.0);
            canvas.text(fonts, &(index + 1).to_string(), (0.0, y, 28.0), mono(13.0, LINE), Fit::Right, ink);
        }
    }
}

/// Of a line of code.
const MAX_LINE: usize = 500;

fn part_color(part: Part) -> u32 {
    match part {
        Part::Plain => MAIN,
        Part::Keyword => 0xf5b5c6,
        Part::Function => 0xa9d0ee,
        Part::Text => 0xb4dcc0,
        Part::Number => 0xf6dc6b,
        Part::Comment => 0xaab4c0,
    }
}

/// Where a way to write the colour is, from the corner of the window.
fn value(index: usize) -> Area {
    area(BOX.x + 16.0, BOX.y + BOX.h - 16.0 - 150.0 + index as f32 * 52.0, BOX.w - 32.0, 46.0)
}

fn values(canvas: &mut Canvas, fonts: &mut Fonts, color: [u8; 3], hover: Option<Target>) {
    for (index, text) in color_values(color).into_iter().enumerate() {
        let place = value(index);
        let button = area(place.x - BOX.x, place.y - BOX.y, place.w, place.h);
        canvas.rounded(
            button,
            14.0,
            Ink(0x0d1e32, if hover == Some(Target::Value(index)) { 0.7 } else { 0.55 }),
        );
        let ink = Ink(MAIN, 1.0);
        canvas.text(
            fonts,
            &text,
            (button.x + 16.0, button.y + 13.0, 250.0),
            mono(14.0, 20.0),
            Fit::Line,
            ink,
        );
        let place = (button.x + button.w - 76.0, button.y + 15.0, 60.0);
        canvas.text(fonts, "Paste", place, sans(12.0, 500, 16.0), Fit::Right, ink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(text: &str) -> Face {
        let item = vstack_ipc::Item { id: "a".into(), text: text.into(), pinned: false, formats: Vec::new() };
        Face::new(&item, Kind::of(text), "Kate", 0)
    }

    #[test]
    fn the_mouse_finds_lines_values_and_buttons() {
        let (none, two) = (BTreeSet::new(), BTreeSet::from([0, 1]));
        let code = face("def a(b):\n    return b");
        let mut preview = Preview {
            face: &code,
            text: "def a(b):\n    return b",
            partial: false,
            lines: &none,
            scroll: (0.0, 0.0),
            hover: None,
            mirrored: false,
        };
        assert_eq!(preview.target((100.0, 20.0)), Some(Target::Header));
        assert_eq!(preview.target((380.0, 20.0)), Some(Target::Close));
        assert_eq!(preview.target((100.0, 75.0)), Some(Target::Line(0)));
        assert_eq!(preview.target((100.0, 100.0)), Some(Target::Line(1)));
        assert_eq!(preview.target((100.0, 130.0)), None);
        assert_eq!(preview.target((350.0, 510.0)), Some(Target::Paste));
        preview.lines = &two;
        assert_eq!(preview.target((350.0, 510.0)), Some(Target::Clear));
        let blue = face("#2F6FB0");
        preview.face = &blue;
        assert_eq!(preview.target((100.0, 75.0)), None);
        assert_eq!(preview.target((100.0, 400.0)), Some(Target::Value(1)));
    }
}
