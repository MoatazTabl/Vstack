//! How each kind of copy is shown and pasted. What it is comes from `vstack-kind`.

use vstack_ipc::Item;
pub use vstack_kind::{Kind, Language, Tab, is_code};

pub fn of_item(item: &Item) -> Kind {
    let small = item.formats.iter().map(|(mime, _)| mime);
    Kind::of_formats(small.chain(item.large.iter().map(|(mime, _)| mime)), &item.text)
}

/// A colour in the three ways it can be pasted.
pub fn color_values([r, g, b]: [u8; 3]) -> [String; 3] {
    let [red, green, blue] = [r, g, b].map(|part| f32::from(part) / 255.0);
    let (max, min) = (red.max(green).max(blue), red.min(green).min(blue));
    let (light, range) = ((max + min) / 2.0, max - min);
    let saturation = if range == 0.0 { 0.0 } else { range / (1.0 - (2.0 * light - 1.0).abs()) };
    let hue = match max {
        _ if range == 0.0 => 0.0,
        _ if max == red => ((green - blue) / range).rem_euclid(6.0),
        _ if max == green => (blue - red) / range + 2.0,
        _ => (red - green) / range + 4.0,
    };
    let hue = (hue * 60.0).round() as u32 % 360;
    [
        format!("#{r:02X}{g:02X}{b:02X}"),
        format!("rgb({r}, {g}, {b})"),
        format!("hsl({hue}, {:.0}%, {:.0}%)", saturation * 100.0, light * 100.0),
    ]
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Plain,
    Keyword,
    Function,
    Text,
    Number,
    Comment,
}

const KEYWORDS: &[&str] = &[
    "and",
    "as",
    "async",
    "await",
    "break",
    "case",
    "class",
    "const",
    "continue",
    "def",
    "do",
    "elif",
    "else",
    "enum",
    "except",
    "export",
    "extends",
    "false",
    "False",
    "finally",
    "fn",
    "for",
    "from",
    "function",
    "if",
    "impl",
    "import",
    "in",
    "is",
    "lambda",
    "let",
    "loop",
    "match",
    "mod",
    "mut",
    "new",
    "None",
    "not",
    "null",
    "or",
    "pass",
    "pub",
    "raise",
    "return",
    "self",
    "static",
    "struct",
    "switch",
    "this",
    "throw",
    "trait",
    "true",
    "True",
    "try",
    "type",
    "undefined",
    "use",
    "var",
    "void",
    "where",
    "while",
    "with",
    "yield",
];
const SQL_KEYWORDS: &[&str] = &[
    "and", "as", "asc", "by", "create", "delete", "desc", "distinct", "from", "group", "having", "in",
    "inner", "insert", "into", "is", "join", "left", "like", "limit", "not", "null", "on", "or", "order",
    "primary", "key", "select", "set", "table", "update", "values", "where",
];

/// The parts of one line, in order. Together they are the whole line.
pub fn parts(line: &str, language: Language) -> Vec<(&str, Part)> {
    let comment: &[&str] = match language {
        Language::Python | Language::Shell => &["#"],
        Language::Sql => &["--"],
        Language::Html => &["<!--"],
        Language::Css => &["/*"],
        Language::Json => &[],
        _ => &["//", "/*"],
    };
    let mut parts: Vec<(&str, Part)> = Vec::new();
    let mut at = 0;
    while at < line.len() {
        let rest = &line[at..];
        let first = rest.chars().next().unwrap_or(' ');
        let run = |test: &dyn Fn(char) -> bool| rest.find(|c| !test(c)).unwrap_or(rest.len());
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let (length, part) = if comment.iter().any(|mark| rest.starts_with(mark)) {
            (rest.len(), Part::Comment)
        } else if matches!(first, '"' | '\'' | '`') {
            let mut escaped = false;
            let end = rest.char_indices().skip(1).find(|&(_, c)| {
                let ends = c == first && !escaped;
                escaped = c == '\\' && !escaped;
                ends
            });
            match end {
                Some((end, _)) => {
                    let key = language == Language::Json && rest[end + 1..].trim_start().starts_with(':');
                    (end + 1, if key { Part::Function } else { Part::Text })
                }
                None => (1, Part::Plain), // an apostrophe, or a lifetime
            }
        } else if first.is_ascii_digit() {
            (run(&|c| word(c) || c == '.'), Part::Number)
        } else if word(first) {
            let end = run(&word);
            let name = &rest[..end];
            let keyword = match language {
                Language::Sql => SQL_KEYWORDS.contains(&name.to_ascii_lowercase().as_str()),
                Language::Shell | Language::Html | Language::Css => false,
                _ => KEYWORDS.contains(&name),
            };
            let command = language == Language::Shell && parts.iter().all(|(part, _)| part.trim().is_empty());
            let called = language != Language::Shell && rest[end..].starts_with('(');
            let part = if keyword {
                Part::Keyword
            } else if called || command {
                Part::Function
            } else {
                Part::Plain
            };
            (end, part)
        } else if language == Language::Shell && first == '-' && line[..at].ends_with(' ') {
            (run(&|c| word(c) || c == '-'), Part::Number)
        } else {
            (first.len_utf8(), Part::Plain)
        };
        match parts.last_mut() {
            // Neighbours of the same colour are drawn together.
            Some((text, Part::Plain)) if part == Part::Plain => *text = &line[at - text.len()..at + length],
            _ => parts.push((&rest[..length], part)),
        }
        at += length;
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_what_a_copy_is() {
        let code = |text: &str| match Kind::of(text) {
            Kind::Code(language) => language.name(),
            other => panic!("{text:?} is {other:?}"),
        };
        assert_eq!(code("def overtime_pay(hours, rate):\n    return hours"), "Python");
        assert_eq!(code("{\"status\":\"ok\",\"items\":3}"), "JSON");
        assert_eq!(code("cargo build --release"), "Shell");
        assert_eq!(code("sudo pacman -S git"), "Shell");
        assert_eq!(code("fn main() {\n    println!(\"hi\");\n}"), "Rust");
        assert_eq!(code("const a = 1;"), "JavaScript");
        assert_eq!(code("<p>\n  hi</p>"), "HTML");
        assert_eq!(code("SELECT * FROM users"), "SQL");
        assert_eq!(code(".a {\n  color: red;\n}"), "CSS");
        assert_eq!(code("#include <stdio.h>"), "C");
        assert_eq!(code("x = compute(3);\ny = x;"), "Code");
        for text in [
            "Thanks, I will send the update tonight.",
            "أهلاً، الملف جاهز للمراجعة",
            "git is a tool. I like it",
            "Select one from the list",
            "import taxes rose; exports fell",
            "let me know = later",
            "Update the plan\nand set it",
            "[1]",
            "12345",
            "",
            "Hello (see below)",
            "https://example.com is nice",
            "#123",
        ] {
            assert_eq!(Kind::of(text), Kind::Text, "{text:?}");
        }
        assert_eq!(Kind::of(" https://github.com/localsend/protocol\n"), Kind::Link);
    }

    #[test]
    fn reads_and_writes_colors() {
        let blue = Kind::Color([0x2f, 0x6f, 0xb0]);
        assert_eq!(Kind::of("#2F6FB0"), blue);
        assert_eq!(Kind::of("rgb(47, 111, 176)"), blue);
        assert_eq!(Kind::of("#fff"), Kind::Color([255; 3]));
        assert_eq!(color_values([0x2f, 0x6f, 0xb0]), ["#2F6FB0", "rgb(47, 111, 176)", "hsl(210, 58%, 44%)"]);
        assert_eq!(color_values([0, 0, 0])[2], "hsl(0, 0%, 0%)");
        assert_eq!(Kind::of("hsl(0, 100%, 50%)"), Kind::Color([255, 0, 0]));
        for text in ["#ggg", "#12345", "rgb(300, 0, 0)", "rgb(1, 2)", "hsl(1, 2, 3)"] {
            assert_eq!(Kind::of(text), Kind::Text, "{text:?}");
        }
    }

    #[test]
    fn the_parts_of_a_line_are_the_whole_line() {
        let line = "    return min(hours, 8) # \"first\" مرحبا";
        let found = parts(line, Language::Python);
        assert_eq!(found.iter().map(|(text, _)| *text).collect::<String>(), line);
        assert_eq!(found[1], ("return", Part::Keyword));
        assert_eq!(found[3], ("min", Part::Function));
        assert_eq!(found.last().unwrap(), &("# \"first\" مرحبا", Part::Comment));
        assert_eq!(parts("{\"a\": 'x", Language::Json)[1], ("\"a\"", Part::Function));
        assert_eq!(parts("it's", Language::Other), [("it's", Part::Plain)]);
    }
}
