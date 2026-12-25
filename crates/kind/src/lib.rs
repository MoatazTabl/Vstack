//! What a copy is. Text, code, links and colours are guessed from the text. The history saves it, so that every
//! link can be found, and the popup goes by the same rules. Also how both compare text.

mod text;

pub use text::{Rank, fold, fold_char, is_arabic_digit, is_plain_arabic};

pub const URI_LIST: &str = "text/uri-list";

/// Whether this looks like a code that is sent to log in once.
pub fn is_code(text: &str) -> bool {
    let text = text.trim();
    (6..=8).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_digit())
}

pub fn is_image(mime: &str) -> bool {
    mime.starts_with("image/")
}

/// Enough to tell what it is.
pub const CHARS: usize = 4000;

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

    /// For who can't have this type.
    pub fn name(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Text => "text",
            Self::Code => "code",
            Self::Links => "links",
            Self::Images => "images",
            Self::Files => "files",
            Self::Pinned => "pinned",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tab| tab.name() == name)
    }

    /// The names of the kinds that it shows. Nothing if that doesn't depend on the kind.
    pub fn kinds(self) -> &'static [&'static str] {
        match self {
            Self::All | Self::Pinned => &[],
            Self::Text => &["text", "color"],
            Self::Code => &["code"],
            Self::Links => &["link"],
            Self::Images => &["image"],
            Self::Files => &["files"],
        }
    }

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
    /// The kind with this name. `guess` comes from only a part of the text, and tells the rest if it is right.
    pub fn named(name: &str, guess: Self) -> Self {
        match name {
            _ if guess.name() == name => guess,
            "text" => Self::Text,
            "code" => Self::Code(Language::Other),
            "link" => Self::Link,
            "image" => Self::Image,
            "files" => Self::Files,
            _ => guess, // a colour is always short enough to see all of it
        }
    }

    /// As the history saves it. Never change one of these: older histories have them.
    pub fn name(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Code(_) => "code",
            Self::Link => "link",
            Self::Color(_) => "color",
            Self::Image => "image",
            Self::Files => "files",
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_shows_the_kinds_that_it_names() {
        let kinds =
            [Kind::Text, Kind::Code(Language::C), Kind::Link, Kind::Color([0; 3]), Kind::Image, Kind::Files];
        for tab in Tab::ALL {
            assert_eq!(Tab::named(tab.name()), Some(tab));
            if !tab.kinds().is_empty() {
                for kind in kinds {
                    assert_eq!(
                        tab.shows(kind, false),
                        tab.kinds().contains(&kind.name()),
                        "{tab:?} {kind:?}"
                    );
                }
            }
        }
        assert_eq!(Tab::named("else"), None);
    }

    #[test]
    fn codes_have_6_to_8_digits_and_nothing_else() {
        assert!(["123456", " 1234567\n", "12345678"].iter().all(|text| is_code(text)));
        assert!(
            ["", "12345", "123456789", "12 34 56", "123-456", "12345a", "١٢٣٤٥٦"]
                .iter()
                .all(|text| !is_code(text))
        );
    }

    #[test]
    fn a_name_counts_more_than_a_guess() {
        assert_eq!(Kind::named("link", Kind::Text), Kind::Link);
        assert_eq!(Kind::named("code", Kind::Code(Language::C)), Kind::Code(Language::C));
        assert_eq!(Kind::named("code", Kind::Link), Kind::Code(Language::Other));
        assert_eq!(Kind::named("", Kind::Link), Kind::Link, "an older history doesn't tell");
    }
}
