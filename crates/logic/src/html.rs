//! The text of a web page or a part of one, for apps that copy nothing else.

/// Not perfect, but good enough to find it again and to paste it as plain text. The formatting is kept beside it.
pub fn to_text(html: &str) -> String {
    let mut text = String::new();
    let mut rest = html;
    while let Some(at) = rest.find(['<', '&']) {
        text.push_str(&rest[..at]);
        rest = &rest[at..];
        rest = if rest.starts_with('&') { entity(rest, &mut text) } else { tag(rest, &mut text) };
    }
    text.push_str(rest);
    if text.ends_with('\n') {
        text.pop();
    }
    text
}

/// Goes past a tag, and past what is inside it if nobody sees that.
fn tag<'a>(html: &'a str, text: &mut String) -> &'a str {
    if html.starts_with("<!--") {
        return html.find("-->").map_or("", |end| &html[end + 3..]);
    }
    let Some(end) = html.find('>') else {
        text.push('<');
        return &html[1..];
    };
    let after = &html[end + 1..];
    let inside = &html[1..end];
    let is_end = inside.starts_with('/');
    let name =
        inside.trim_start_matches('/').split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or("");
    let name = name.to_ascii_lowercase();
    match name.as_str() {
        "style" | "script" | "head" if !is_end => {
            // Of the same length, so the places are the same.
            let small = after.to_ascii_lowercase();
            let close = small.find(&format!("</{name}"));
            close.map_or("", |start| after[start..].find('>').map_or("", |end| &after[start + end + 1..]))
        }
        "br" => {
            text.push('\n');
            after
        }
        "p" | "div" | "li" | "tr" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "pre" if is_end => {
            text.push('\n');
            after
        }
        _ => after,
    }
}

/// Reads one like `&amp;` or `&#39;`. What isn't one stays as it is.
fn entity<'a>(html: &'a str, text: &mut String) -> &'a str {
    let known = html.find(';').filter(|&end| end <= 10).and_then(|end| {
        let name = &html[1..end];
        let letter = match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            "nbsp" => '\u{a0}',
            _ => {
                let number = name.strip_prefix('#')?;
                let code = match number.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16),
                    None => number.parse(),
                };
                char::from_u32(code.ok()?)?
            }
        };
        Some((letter, end))
    });
    let (letter, end) = known.unwrap_or(('&', 0));
    text.push(letter);
    &html[end + 1..]
}

#[cfg(test)]
mod tests {
    use super::to_text;

    #[test]
    fn tags_become_lines_and_entities_letters() {
        let html = "<style>x{}</style><p>a &lt;b&gt;&#39;</p><div>  c<br>d&#x41;</div>";
        assert_eq!(to_text(html), "a <b>'\n  c\ndA");
        let html =
            "<HTML><HEAD><title>no</title></HEAD><!-- <p>no</p> --><b class=\"x\">مرحبا</b>&nbsp;you</HTML>";
        assert_eq!(to_text(html), "مرحبا\u{a0}you");
    }

    #[test]
    fn what_is_broken_stays() {
        for text in ["&#99999999;", "a & b", "&whatever;", "1 < 2", "&", "<", "&مرحبا;", "&#xd800;"] {
            assert_eq!(to_text(text), text);
        }
        assert_eq!(to_text("a<script>never closed"), "a");
        assert_eq!(to_text("a<!-- never closed"), "a");
        assert_eq!(to_text("<img src=x>"), "");
    }
}
