//! What the interface shows of an item.

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use vstack_ipc::Item;

use crate::files::{self, Known};
use crate::kind::{Kind, Part, color_values, is_code, parts};
use crate::large::is_image;
use crate::links;
use crate::list::Excerpt;
use crate::qr;
use crate::tr;
use crate::words::{count, is_arabic, list};

/// Of a title.
const TITLE: usize = 200;
/// Of a long text in the preview. The rest is pasted too, but not shown.
const MAX_CHARS: usize = 20_000;
/// Of a line of code.
const MAX_LINE: usize = 500;
/// In the preview.
const MAX_FILES: usize = 200;
/// Of a file that is shown as a picture.
const MAX_PICTURE: u64 = 50_000_000;

/// What is known about an item besides what was copied.
#[derive(Clone, Copy)]
pub struct Around<'a> {
    pub app: &'a str,
    /// Of the app.
    pub icon: &'a str,
    pub used_at: i64,
    pub files: &'a Known,
    /// Set if it shouldn't be shown.
    pub secret: Option<Secret>,
}

/// How sure it is that something is a password or key.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Secret {
    /// It is deleted soon.
    Certain,
    /// It is kept.
    Guessed,
}

impl Secret {
    fn about(self, text: &str, pinned: bool) -> &'static str {
        match self {
            _ if pinned => tr!("Pinned, password or key"),
            Self::Certain if is_code(text) => tr!("Code, deleted soon"),
            Self::Certain => tr!("Password or key, deleted soon"),
            Self::Guessed => tr!("Looks like a password"),
        }
    }
}

/// In the list. `excerpt` is what to show instead of the start of the text, and `place` is the one in the
/// paste order, or 0.
pub fn face(item: &Item, kind: Kind, around: Around, excerpt: Option<&Excerpt>, place: usize) -> Value {
    if let Some(secret) = around.secret {
        return json!({
            "id": item.id,
            "title": "•".repeat(12),
            "place": place,
            "details": secret.about(&item.text, item.pinned),
            "icon": around.icon,
            "kind": "text",
            "secret": true,
            "pinned": item.pinned,
            "used": around.used_at,
        });
    }
    let (text, marks) = excerpt.map_or((&item.text, &[][..]), |(text, marks)| (text, marks));
    let (title, styled) = match kind {
        Kind::Files => {
            let names = item.text.lines().take(20).map(|path| files::split(path).0);
            (names.collect::<Vec<_>>().join(", "), String::new())
        }
        // It is saved in English, so a search finds it in any language.
        Kind::Image if is_arabic() => {
            let sides = text.trim_start_matches("Image").trim();
            (format!("{} \u{2066}{sides}\u{2069}", tr!("Image")), String::new())
        }
        _ => title(text, marks, matches!(kind, Kind::Code(_))),
    };
    let mut details = details(item.pinned, around.app, around.used_at);
    let mut paths = item.text.lines();
    let is_gone = |path: &str| around.files.get(path) == Some(&None);
    let gone = kind == Kind::Files && paths.clone().any(is_gone);
    let number = if kind == Kind::Files { paths.clone().count() } else { 0 };
    if gone {
        details = if number == 1 {
            tr!("Moved or deleted").into()
        } else {
            list(&[&count("%n files", number as u64), tr!("some are gone")])
        };
    } else if number > 1 {
        details = list(&[&count("%n files", number as u64), &details]);
    }
    let first = paths.next().filter(|_| kind == Kind::Files);
    let picture = match first {
        _ if kind == Kind::Image => format!("clip/{}", item.id),
        Some(path) if number == 1 && !gone => picture(path, around.files),
        _ => String::new(),
    };
    json!({
        "id": item.id,
        "rtl": starts_right_to_left(&title),
        "title": title,
        "styled": styled,
        "place": place,
        "details": details,
        "icon": around.icon,
        "picture": picture,
        "file": first.map_or(String::new(), |path| file_icon(path, around.files)),
        "gone": gone && number == 1,
        "kind": name(kind),
        "tracked": kind == Kind::Link && links::clean(&item.text) != item.text.trim(),
        "color": if let Kind::Color(color) = kind { color_values(color)[0].clone() } else { String::new() },
        "pinned": item.pinned,
        "used": around.used_at,
    })
}

/// One line of text: the first one of code, or all of it in one. The second is the same in Qt's styled
/// text, with a line under what is marked, or empty if nothing is.
fn title(text: &str, marks: &[(u32, u32)], is_code: bool) -> (String, String) {
    let mut title: Vec<(char, bool)> = Vec::new();
    for (c, index) in text.chars().zip(0..).skip_while(|(c, _)| c.is_whitespace()) {
        if (is_code && c == '\n') || title.len() >= TITLE {
            break;
        }
        let is_space = c.is_whitespace();
        if is_space && !is_code && title.last().is_some_and(|(last, _)| *last == ' ') {
            continue;
        }
        let marked = marks.iter().any(|&(start, end)| (start..end).contains(&index));
        title.push((if is_space { ' ' } else { c }, marked));
    }
    while title.last().is_some_and(|(last, _)| *last == ' ') {
        title.pop();
    }
    let mut styled = String::new();
    if title.iter().any(|(_, marked)| *marked) {
        for piece in title.chunk_by(|(_, one), (_, other)| one == other) {
            let text = safe(piece.iter().map(|(c, _)| *c));
            styled += &if piece[0].1 { format!("<u>{text}</u>") } else { text };
        }
    }
    (title.iter().map(|(c, _)| c).collect(), styled)
}

/// Where Qt finds the picture that a file is, or empty if it is none.
fn picture(path: &str, known: &Known) -> String {
    // Not while it isn't known whether it is there. Large ones would take long.
    let small =
        known.get(path).copied().flatten().and_then(|file| file.size).is_some_and(|size| size < MAX_PICTURE);
    let path = files::expand(path).filter(|path| small && files::is_picture(path));
    path.map_or(String::new(), |path| format!("file/{path}"))
}

/// The name of an icon, or what to find one for.
fn file_icon(path: &str, known: &Known) -> String {
    match known.get(path).copied().flatten() {
        Some(file) if file.size.is_none() => "folder".into(),
        _ => format!("mime:{}", files::split(path).0),
    }
}

/// In the window beside the list, instead of a password or key.
pub fn covered(item: &Item, secret: Secret, around: Around) -> Value {
    let is_code = secret == Secret::Certain && is_code(&item.text);
    json!({
        "id": item.id,
        "kind": "secret",
        "title": if is_code { tr!("One-time code") } else { tr!("Password or key") },
        "text": match secret {
            _ if item.pinned => tr!("Hidden, but kept because it is pinned."),
            _ if is_code => tr!("Hidden, and deleted five minutes after its last use.\nPin it to keep it."),
            Secret::Certain => tr!("Hidden, and deleted a minute after its last use.\nPin it to keep it."),
            Secret::Guessed => tr!("Hidden, because it looks like a password.\nThat is only a guess, so it is kept."),
        },
        "details": details(item.pinned, around.app, around.used_at),
    })
}

/// In the window beside the list, for a phone to scan. `text` if all of it is here.
pub fn qr(item: &Item, kind: Kind, text: Option<&str>, partial: bool) -> Value {
    let code = text.filter(|_| !partial).and_then(|text| qr::code(text, kind));
    json!({
        "id": item.id,
        "kind": "qr",
        "title": tr!("QR code"),
        "details": match (&code, partial) {
            (_, true) => tr!("Loading the rest"),
            (Some(_), _) if kind == Kind::Link => tr!("Scan it with a phone to open the link"),
            (Some(_), _) => tr!("Scan it with a phone to get the text"),
            (None, _) => "",
        },
        "text": if code.is_none() && !partial { tr!("This copy is too long for a QR code.") } else { "" },
        "code": code,
    })
}

/// In the window beside the list. `partial` if there is more text than this, and it is on its way.
pub fn preview(item: &Item, kind: Kind, around: Around, partial: bool) -> Value {
    let mut details = details(item.pinned, around.app, around.used_at);
    let mut lines = Vec::new();
    let mut longest = 0;
    if let Kind::Code(language) = kind {
        for line in item.text.lines() {
            let end = line.char_indices().nth(MAX_LINE).map_or(line.len(), |(index, _)| index);
            let line = line[..end].replace('\t', "    ");
            longest = longest.max(line.chars().count());
            lines.push(parts(&line, language).into_iter().map(colored).collect::<String>());
        }
        details = list(&[&count("%n lines", lines.len() as u64), &details]);
    }
    if let Some((mime, size)) = item.large.iter().find(|(mime, _)| is_image(mime)) {
        let format = mime.trim_start_matches("image/").trim_end_matches("+xml").to_uppercase();
        let sides = item.text.trim_start_matches("Image").trim();
        details = list(&[sides, &format, &files::size(*size), &details]);
    }
    let paths: Vec<&str> = if kind == Kind::Files { item.text.lines().collect() } else { Vec::new() };
    let of_files = paths.iter().take(MAX_FILES).map(|path| {
        let (name, folder) = files::split(path);
        let about = match around.files.get(*path) {
            Some(None) => tr!("Moved or deleted").into(),
            Some(Some(files::Found { size: Some(size) })) => format!("{}, {folder}", files::size(*size)),
            _ => folder.to_string(),
        };
        let gone = around.files.get(*path) == Some(&None);
        json!({"name": name, "about": about, "gone": gone, "icon": file_icon(path, around.files)})
    });
    let of_files: Vec<Value> = of_files.collect();
    if paths.len() > MAX_FILES {
        details = list(&[&tr!("The first %1 of %2 files", MAX_FILES, paths.len()), &details]);
    } else if paths.len() > 1 {
        details = list(&[&count("%n files", paths.len() as u64), &details]);
    } else if let Some(file) = of_files.first() {
        details = list(&[file["about"].as_str().unwrap_or_default(), &details]);
    }
    if partial {
        details = tr!("Loading the rest").into();
    }
    let text = match kind {
        Kind::Text | Kind::Link => match item.text.char_indices().nth(MAX_CHARS) {
            Some((end, _)) => format!("{}…", &item.text[..end]),
            None => item.text.clone(),
        },
        _ => String::new(), // `lines` or `values`
    };
    json!({
        "id": item.id,
        "kind": name(kind),
        "title": match kind {
            Kind::Text => tr!("Text"),
            Kind::Link => tr!("Link"),
            Kind::Color(_) => tr!("Color"),
            Kind::Code(language) => language.name(),
            Kind::Image => tr!("Image"),
            Kind::Files => if paths.len() == 1 { tr!("File") } else { tr!("Files") },
        },
        "details": details,
        "rtl": starts_right_to_left(&text),
        "text": text,
        "files": of_files,
        "picture": match paths[..] {
            _ if kind == Kind::Image => format!("clip/{}", item.id),
            [path] => picture(path, around.files),
            _ => String::new(),
        },
        "lines": lines,
        "longest": longest,
        "values": if let Kind::Color(color) = kind { color_values(color).to_vec() } else { Vec::new() },
    })
}

fn name(kind: Kind) -> &'static str {
    match kind {
        Kind::Text => "text",
        Kind::Code(_) => "code",
        Kind::Link => "link",
        Kind::Color(_) => "color",
        Kind::Image => "image",
        Kind::Files => "file",
    }
}

/// Text that styled text shows as it is.
fn safe(text: impl Iterator<Item = char>) -> String {
    let mut safe = String::new();
    for char in text {
        match char {
            '&' => safe.push_str("&amp;"),
            '<' => safe.push_str("&lt;"),
            '>' => safe.push_str("&gt;"),
            ' ' => safe.push_str("&nbsp;"), // several spaces would become one
            char => safe.push(char),
        }
    }
    safe
}

/// A piece of code, the way Qt's styled text wants it. `Theme.paint` puts in the colours.
fn colored((text, part): (&str, Part)) -> String {
    let safe = safe(text.chars());
    let name = match part {
        Part::Plain => return safe,
        Part::Keyword => "keyword",
        Part::Function => "function",
        Part::Text => "text",
        Part::Number => "number",
        Part::Comment => "comment",
    };
    format!("<font color=\"{name}\">{safe}</font>")
}

/// The app and the time, as far as they are known.
fn details(pinned: bool, app: &str, used_at: i64) -> String {
    let time = ago(used_at);
    let pinned = if pinned { tr!("Pinned") } else { "" };
    let mut details = list(&[pinned, app, &time]);
    if let Some(first) = details.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    details
}

fn ago(used_at: i64) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs() as i64);
    let minutes = (now - used_at).max(0) / 60;
    match minutes {
        _ if used_at <= 0 => String::new(),
        0 => tr!("just now").into(),
        1..60 => count("%n min ago", minutes as u64),
        60..1440 => count("%n hours ago", minutes as u64 / 60),
        _ => count("%n days ago", minutes as u64 / 1440),
    }
}

/// Whether the first letter is Arabic or Hebrew.
fn starts_right_to_left(text: &str) -> bool {
    let first = text.chars().find(|c| c.is_alphabetic());
    first.is_some_and(
        |c| matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}'),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kind::Language;

    fn item(text: &str, pinned: bool) -> Item {
        Item { id: "a".into(), text: text.into(), pinned, formats: Vec::new(), large: Vec::new() }
    }

    fn around<'a>(app: &'a str, files: &'a Known) -> Around<'a> {
        Around { app, icon: "", used_at: 0, files, secret: None }
    }

    #[test]
    fn details_tell_the_app_and_the_time() {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64;
        assert_eq!(details(false, "Kate", now - 125), "Kate, 2 min ago");
        assert_eq!(details(false, "", now), "Just now");
        assert_eq!(details(true, "Kate", now - 7300), "Pinned, Kate, 2 hours ago");
        assert_eq!(details(false, "", 0), "");
    }

    #[test]
    fn a_title_is_one_line() {
        let title = |kind| {
            face(&item("\n  x = 1\n y", false), kind, around("", &Known::new()), None, 0)["title"].clone()
        };
        assert_eq!(title(Kind::Text), "x = 1 y");
        assert_eq!(title(Kind::Code(Language::Other)), "x = 1");
        assert_eq!(
            face(&item("- مرحبا", false), Kind::Text, around("", &Known::new()), None, 0)["rtl"],
            true
        );
    }

    #[test]
    fn a_title_marks_what_matched() {
        let long = item("something else at the start", false);
        let excerpt = ("…🎉 a\n\n  <b> zebra".to_string(), vec![(3, 4), (9, 10), (12, 17)]);
        let shown = face(&long, Kind::Text, around("", &Known::new()), Some(&excerpt), 2);
        assert_eq!((&shown["title"], &shown["place"]), (&json!("…🎉 a <b> zebra"), &json!(2)));
        assert_eq!(shown["styled"], "…🎉&nbsp;<u>a</u>&nbsp;&lt;<u>b</u>&gt;&nbsp;<u>zebra</u>");
        let code = title("  a\tb = c\n d", &[(4, 5), (10, 12)], true);
        assert_eq!(code, ("a b = c".into(), "a&nbsp;<u>b</u>&nbsp;=&nbsp;c".into()));
    }

    #[test]
    fn files_are_shown_by_name() {
        let mut known = Known::new();
        let one = item("/tmp/a b.png", false);
        let shown = |item: &Item, known: &Known| face(item, Kind::Files, around("Files", known), None, 0);
        assert_eq!(
            (&shown(&one, &known)["title"], &shown(&one, &known)["picture"]),
            (&json!("a b.png"), &json!(""))
        );
        known.insert("/tmp/a b.png".into(), Some(files::Found { size: Some(5000) }));
        assert_eq!(shown(&one, &known)["picture"], "file//tmp/a b.png");
        let two = item("/tmp/a b.png\n/tmp/c", false);
        assert_eq!(shown(&two, &known)["details"], "2 files, Files");
        let list = preview(&two, Kind::Files, around("", &known), false)["files"].clone();
        assert_eq!((&list[0]["about"], &list[1]["name"]), (&json!("5 KB, /tmp"), &json!("c")));
        known.insert("/tmp/c".into(), None);
        assert_eq!(shown(&two, &known)["details"], "2 files, some are gone");
        let mut image = item("Image 2 × 3", false);
        image.large.push(("image/png".into(), 1234));
        assert_eq!(
            preview(&image, Kind::Image, around("Kate", &known), false)["details"],
            "2 × 3, PNG, 2 KB, Kate"
        );
    }

    #[test]
    fn a_qr_code_has_the_whole_text_or_nothing() {
        let link = item("https://example.com", false);
        let shown = |text, partial| qr(&link, Kind::Link, text, partial);
        assert!(shown(Some("https://example.com"), false)["code"]["size"].is_number());
        for missing in [shown(Some("https://exam"), true), shown(None, false)] {
            assert!(missing["code"].is_null());
        }
        assert_eq!(shown(None, false)["text"], "This copy is too long for a QR code.");
    }

    #[test]
    fn code_cannot_become_markup() {
        let shown = preview(
            &item("if a  < b:\n\t\"<b>\"", false),
            Kind::Code(Language::Python),
            around("Kate", &Known::new()),
            false,
        );
        let lines = shown["lines"].as_array().unwrap();
        assert_eq!(lines[0], "<font color=\"keyword\">if</font>&nbsp;a&nbsp;&nbsp;&lt;&nbsp;b:");
        assert!(lines[1].as_str().unwrap().contains("&lt;b&gt;"));
        assert_eq!((&shown["details"], &shown["longest"]), (&json!("2 lines, Kate"), &json!(10)));
    }
}
