//! What the interface shows of an item.

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use vstack_ipc::Item;

use crate::kind::{Kind, Part, color_values, parts};
use crate::list::Excerpt;

/// Of a title.
const TITLE: usize = 200;
/// Of a long text in the preview. The rest is pasted too, but not shown.
const MAX_CHARS: usize = 20_000;
/// Of a line of code.
const MAX_LINE: usize = 500;

/// In the list. `icon` is the one of the app, `excerpt` is what to show instead of the start of the text,
/// and `place` is the one in the paste order, or 0.
pub fn face(
    item: &Item,
    kind: Kind,
    app: &str,
    icon: &str,
    used_at: i64,
    excerpt: Option<&Excerpt>,
    place: usize,
) -> Value {
    let (text, marks) = excerpt.map_or((&item.text, &[][..]), |(text, marks)| (text, marks));
    let (title, styled) = title(text, marks, matches!(kind, Kind::Code(_)));
    json!({
        "id": item.id,
        "rtl": starts_right_to_left(&title),
        "title": title,
        "styled": styled,
        "place": place,
        "details": details(item.pinned, app, used_at),
        "icon": icon,
        "kind": name(kind),
        "color": if let Kind::Color(color) = kind { color_values(color)[0].clone() } else { String::new() },
        "pinned": item.pinned,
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

/// In the window beside the list. `partial` if there is more text than this, and it is on its way.
pub fn preview(item: &Item, kind: Kind, app: &str, used_at: i64, partial: bool) -> Value {
    let mut details = details(item.pinned, app, used_at);
    let mut lines = Vec::new();
    let mut longest = 0;
    if let Kind::Code(language) = kind {
        for line in item.text.lines() {
            let end = line.char_indices().nth(MAX_LINE).map_or(line.len(), |(index, _)| index);
            let line = line[..end].replace('\t', "    ");
            longest = longest.max(line.chars().count());
            lines.push(parts(&line, language).into_iter().map(colored).collect::<String>());
        }
        let count = if lines.len() == 1 { "1 line".into() } else { format!("{} lines", lines.len()) };
        details = format!("{count}, {details}");
    }
    if partial {
        details = "Loading the rest".into();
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
            Kind::Text => "Text",
            Kind::Link => "Link",
            Kind::Color(_) => "Color",
            Kind::Code(language) => language.name(),
        },
        "details": details,
        "rtl": starts_right_to_left(&text),
        "text": text,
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

/// A piece of code, the way Qt's styled text wants it.
fn colored((text, part): (&str, Part)) -> String {
    let safe = safe(text.chars());
    let color = match part {
        Part::Plain => return safe,
        Part::Keyword => "f5b5c6",
        Part::Function => "a9d0ee",
        Part::Text => "b4dcc0",
        Part::Number => "f6dc6b",
        Part::Comment => "aab4c0",
    };
    format!("<font color=\"#{color}\">{safe}</font>")
}

/// The app and the time, as far as they are known.
fn details(pinned: bool, app: &str, used_at: i64) -> String {
    let time = ago(used_at);
    let pinned = if pinned { "Pinned" } else { "" };
    let parts = [pinned, app, time.as_str()].into_iter().filter(|part| !part.is_empty());
    let mut details = parts.collect::<Vec<_>>().join(", ");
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
        0 => "just now".into(),
        1..60 => format!("{minutes} min ago"),
        60..120 => "1 hour ago".into(),
        120..1440 => format!("{} hours ago", minutes / 60),
        1440..2880 => "1 day ago".into(),
        _ => format!("{} days ago", minutes / 1440),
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
        Item { id: "a".into(), text: text.into(), pinned, formats: Vec::new() }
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
        let title = |kind| face(&item("\n  x = 1\n y", false), kind, "", "", 0, None, 0)["title"].clone();
        assert_eq!(title(Kind::Text), "x = 1 y");
        assert_eq!(title(Kind::Code(Language::Other)), "x = 1");
        assert_eq!(face(&item("- مرحبا", false), Kind::Text, "", "", 0, None, 0)["rtl"], true);
    }

    #[test]
    fn a_title_marks_what_matched() {
        let long = item("something else at the start", false);
        let excerpt = ("…🎉 a\n\n  <b> zebra".to_string(), vec![(3, 4), (9, 10), (12, 17)]);
        let shown = face(&long, Kind::Text, "", "", 0, Some(&excerpt), 2);
        assert_eq!((&shown["title"], &shown["place"]), (&json!("…🎉 a <b> zebra"), &json!(2)));
        assert_eq!(shown["styled"], "…🎉&nbsp;<u>a</u>&nbsp;&lt;<u>b</u>&gt;&nbsp;<u>zebra</u>");
        let code = title("  a\tb = c\n d", &[(4, 5), (10, 12)], true);
        assert_eq!(code, ("a b = c".into(), "a&nbsp;<u>b</u>&nbsp;=&nbsp;c".into()));
    }

    #[test]
    fn code_cannot_become_markup() {
        let shown =
            preview(&item("if a  < b:\n\t\"<b>\"", false), Kind::Code(Language::Python), "Kate", 0, false);
        let lines = shown["lines"].as_array().unwrap();
        assert_eq!(lines[0], "<font color=\"#f5b5c6\">if</font>&nbsp;a&nbsp;&nbsp;&lt;&nbsp;b:");
        assert!(lines[1].as_str().unwrap().contains("&lt;b&gt;"));
        assert_eq!((&shown["details"], &shown["longest"]), (&json!("2 lines, Kate"), &json!(10)));
    }
}
