//! What a copy is. Text, code, links and colours are guessed from the text.

use vstack_ipc::Item;

use crate::files::URI_LIST;
use crate::large::is_image;

/// Enough to tell what it is.
const CHARS: usize = 4000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Text,
    Code(Language),
    Link,
    Color([u8; 3]),
    Image,
    Files,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Language {
    Python,
    Rust,
    JavaScript,
    Json,
    Shell,
    Html,
    Css,
    Sql,
    C,
    Other,
}

impl Language {
    pub fn name(self) -> &'static str {
        match self {
            Self::Python => "Python",
            Self::Rust => "Rust",
            Self::JavaScript => "JavaScript",
            Self::Json => "JSON",
            Self::Shell => "Shell",
            Self::Html => "HTML",
            Self::Css => "CSS",
            Self::Sql => "SQL",
            Self::C => "C",
            Self::Other => "Code",
        }
    }
}

/// The tabs above the list.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Tab {
    #[default]
    All,
    Text,
    Code,
    Links,
    Images,
    Files,
    Pinned,
}

impl Tab {
    pub const ALL: [Self; 7] =
        [Self::All, Self::Text, Self::Code, Self::Links, Self::Images, Self::Files, Self::Pinned];

    pub fn shows(self, kind: Kind, pinned: bool) -> bool {
        match self {
            Self::All => true,
            Self::Text => matches!(kind, Kind::Text | Kind::Color(_)),
            Self::Code => matches!(kind, Kind::Code(_)),
            Self::Links => kind == Kind::Link,
            Self::Images => kind == Kind::Image,
            Self::Files => kind == Kind::Files,
            Self::Pinned => pinned,
        }
    }
}

impl Kind {
    pub fn of_item(item: &Item) -> Self {
        let small = item.formats.iter().map(|(mime, _)| mime);
        Self::of_formats(small.chain(item.large.iter().map(|(mime, _)| mime)), &item.text)
    }

    pub fn of_formats<'a>(mimes: impl Iterator<Item = &'a String>, text: &str) -> Self {
        for mime in mimes {
            if is_image(mime) {
                return Self::Image;
            } else if mime == URI_LIST {
                return Self::Files;
            }
        }
        Self::of(text)
    }

    pub fn of(text: &str) -> Self {
        let end = text.char_indices().nth(CHARS).map_or(text.len(), |(index, _)| index);
        let start = text[..end].trim();
        if let Some(color) = color(start) {
            Self::Color(color)
        } else if is_link(start) {
            Self::Link
        } else {
            language(start, end == text.len()).map_or(Self::Text, Self::Code)
        }
    }
}

fn is_link(text: &str) -> bool {
    let start = ["https://", "http://", "www."].into_iter().find(|start| text.starts_with(start));
    start.is_some_and(|start| text.len() > start.len()) && !text.contains(char::is_whitespace)
}

/// `#2F6FB0`, `#fff`, `rgb(47, 111, 176)` or `hsl(210, 58%, 44%)`.
fn color(text: &str) -> Option<[u8; 3]> {
    if let Some(hex) = text.strip_prefix('#') {
        // `#123` is more likely a number of something.
        let short = hex.len() == 3 && hex.contains(|c: char| c.is_ascii_alphabetic());
        if !(short || hex.len() == 6) || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        let digit = |index: usize| u8::from_str_radix(&hex[index..=index], 16).unwrap_or(0);
        let part = |n: usize| if short { digit(n) * 17 } else { digit(2 * n) * 16 + digit(2 * n + 1) };
        return Some([part(0), part(1), part(2)]);
    }
    let lower = text.to_ascii_lowercase();
    let (name, rest) = lower.strip_suffix(')')?.split_once('(')?;
    let parts: Vec<&str> = rest.split([',', ' ']).filter(|part| !part.is_empty()).collect();
    let [a, b, c] = parts[..] else { return None };
    match name {
        "rgb" => Some([a.parse().ok()?, b.parse().ok()?, c.parse().ok()?]),
        "hsl" => {
            let hue: f32 = a.trim_end_matches("deg").parse().ok()?;
            let percent = |part: &str| {
                part.strip_suffix('%')?.parse::<f32>().ok().filter(|n| (0.0..=100.0).contains(n))
            };
            let (saturation, light) = (percent(b)? / 100.0, percent(c)? / 100.0);
            let part = |n: f32| {
                let k = (n + hue.rem_euclid(360.0) / 30.0) % 12.0;
                let amount = saturation * light.min(1.0 - light);
                ((light - amount * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)) * 255.0).round() as u8
            };
            Some([part(0.0), part(8.0), part(4.0)])
        }
        _ => None,
    }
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

const COMMANDS: &[&str] = &[
    "apt",
    "brew",
    "bun",
    "cargo",
    "cd",
    "chmod",
    "chown",
    "cp",
    "curl",
    "docker",
    "gh",
    "git",
    "grep",
    "kubectl",
    "ls",
    "makepkg",
    "mkdir",
    "mv",
    "node",
    "npm",
    "npx",
    "pacman",
    "paru",
    "pip",
    "pnpm",
    "podman",
    "python",
    "python3",
    "rm",
    "rsync",
    "scp",
    "ssh",
    "sudo",
    "systemctl",
    "tar",
    "wget",
    "yarn",
    "yay",
];
/// What follows a command, if it isn't an option or a path.
const SUBCOMMANDS: &[&str] = &[
    "add", "build", "checkout", "clone", "commit", "compose", "diff", "fetch", "fmt", "init", "install",
    "log", "merge", "pull", "push", "remove", "restart", "run", "start", "status", "stop", "switch", "test",
    "update",
];

fn is_command(line: &str) -> bool {
    let line = line.strip_prefix("$ ").unwrap_or(line);
    let mut words = line.split_whitespace();
    let mut first = words.next();
    if first == Some("sudo") {
        first = words.next();
    }
    let known = first.is_some_and(|word| COMMANDS.contains(&word)) || line.starts_with("./");
    known
        && (line.starts_with("./")
            || words.any(|word| {
                word.starts_with(['-', '~', '/', '.']) || word.contains('/') || SUBCOMMANDS.contains(&word)
            }))
}

/// `let name = ...` or `let name: type = ...`, but not a sentence that starts with "let".
fn is_assignment(line: &str) -> bool {
    let mut words = line.split_whitespace().skip(1);
    let name = words.next().unwrap_or_default();
    name.ends_with(':')
        || name.starts_with(['{', '['])
        || words.next().is_some_and(|word| word.starts_with('='))
}

/// The language, if it looks like code at all.
fn language(text: &str, complete: bool) -> Option<Language> {
    let object =
        (text.starts_with('{') && text.ends_with('}')) || (text.starts_with('[') && text.ends_with(']'));
    if object && complete && text.len() > 2 && serde_json::from_str::<serde_json::Value>(text).is_ok() {
        return text.contains(['"', '{']).then_some(Language::Json);
    }
    if text.starts_with("#!") {
        return Some(if text.lines().next()?.contains("python") {
            Language::Python
        } else {
            Language::Shell
        });
    }
    let lower = text.get(..text.len().min(200)).unwrap_or(text).to_ascii_lowercase();
    if lower.starts_with("<!doctype") || (text.starts_with('<') && text.contains("</") && text.ends_with('>'))
    {
        return Some(Language::Html);
    }
    let sql =
        [("select ", " from "), ("insert into ", " values"), ("update ", " set "), ("create table ", "(")];
    if sql.iter().any(|(start, then)| lower.starts_with(start) && lower.contains(then))
        && text.contains(['*', ';', '=', '(', '_'])
    {
        return Some(Language::Sql);
    }

    let lines: Vec<&str> = text.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
    let any = |test: &dyn Fn(&str) -> bool| lines.iter().any(|line| test(line));
    let starts = |starts: &[&str], line: &str| starts.iter().any(|start| line.starts_with(start));
    if any(&|line| {
        (starts(&["def ", "class ", "async def "], line) && line.ends_with(':'))
            || (line.starts_with("from ") && line.contains(" import "))
    }) {
        return Some(Language::Python);
    }
    if any(&|line| {
        (starts(&["fn ", "pub fn ", "pub(crate) fn ", "async fn "], line) && line.contains('('))
            || (starts(&["impl", "pub struct ", "pub enum ", "let mut ", "#[derive("], line)
                && line.ends_with(['{', ';', ']']))
            || (starts(&["use "], line) && line.contains("::"))
    }) {
        return Some(Language::Rust);
    }
    if any(&|line| {
        line.starts_with("#include") || starts(&["int main(", "void "], line) && line.contains('(')
    }) {
        return Some(Language::C);
    }
    if any(&|line| {
        (starts(&["const ", "let ", "var "], line) && is_assignment(line))
            || (starts(&["function ", "async function ", "export "], line) && line.contains(['(', '{', '=']))
            || (line.starts_with("import ") && (line.contains(" from '") || line.contains(" from \"")))
            || line.contains("=> {")
            || line.contains("console.log(")
    }) {
        return Some(Language::JavaScript);
    }
    if any(&|line| line.ends_with('{')) && any(&|line| line.contains(": ") && line.ends_with(';')) {
        return Some(Language::Css);
    }
    if !lines.is_empty() && lines.iter().all(|line| is_command(line) || line.starts_with("# ")) {
        return Some(Language::Shell);
    }
    // Something else, if most lines end or read like code.
    let marks = lines.iter().filter(|line| {
        line.ends_with(['{', '}', ';'])
            || line.ends_with("):")
            || line.ends_with(");")
            || starts(&["//", "/*", "return ", "if (", "for ("], line)
            || line.split_once(" = ").is_some_and(|(name, _)| !name.contains(' '))
            || ["()", "::", "->", "=="].iter().any(|mark| line.contains(mark)) && !line.ends_with('.')
    });
    let marks = marks.count();
    (marks * 2 >= lines.len().max(2) || (lines.len() == 1 && text.ends_with(");"))).then_some(Language::Other)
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
