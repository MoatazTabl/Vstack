//! Copied files. The history keeps where they are, not what is in them. Paths have `/` on every system,
//! which Windows and Qt understand too.

use crate::words::count;
use std::collections::HashMap;
use std::fs;

pub use vstack_kind::URI_LIST;
/// What file managers of GNOME and others want. It starts with "copy" or "cut".
pub const GNOME_FILES: &str = "x-special/gnome-copied-files";

/// What is at a path, or none if it was moved or deleted.
pub type Known = HashMap<String, Option<Found>>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    /// None for a folder.
    pub size: Option<u64>,
}

/// The addresses in a list, without its comments.
pub fn uris(list: &[u8]) -> Vec<String> {
    let list = String::from_utf8_lossy(list);
    list.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(Into::into)
        .collect()
}

/// Whether these are links to web pages, and not files.
pub fn is_web(uris: &[String]) -> bool {
    uris.iter().all(|uri| uri.starts_with("http://") || uri.starts_with("https://"))
}

/// The path of a file on this computer. Others are left as they are.
pub fn path(uri: &str) -> String {
    let Some(rest) = uri.strip_prefix("file://") else { return uri.into() };
    let encoded = rest.find('/').map_or(rest, |start| &rest[start..]); // there may be a host name
    let (mut bytes, mut rest) = (Vec::new(), encoded.as_bytes());
    while let Some((&byte, after)) = rest.split_first() {
        let code = after.get(..2).filter(|_| byte == b'%');
        let code = code.and_then(|code| u8::from_str_radix(str::from_utf8(code).ok()?, 16).ok());
        bytes.push(code.unwrap_or(byte));
        rest = if code.is_some() { &after[2..] } else { after };
    }
    match String::from_utf8(bytes) {
        Ok(path) if has_drive(&path[1.min(path.len())..]) => path[1..].into(), // file:///C:/a
        Ok(path) => path,
        Err(_) => uri.into(),
    }
}

/// Whether it starts with something like `C:/`. Elsewhere, that is a usual name.
fn has_drive(path: &str) -> bool {
    cfg!(windows) && matches!(path.as_bytes(), [drive, b':', b'/', ..] if drive.is_ascii_alphabetic())
}

fn home() -> Option<String> {
    let home = std::env::home_dir()?.into_os_string().into_string().ok()?;
    let home = if cfg!(windows) { home.replace('\\', "/") } else { home };
    (home.len() > 1).then_some(home)
}

/// For the list and the search. Without the home folder, or its name would find every file.
pub fn shorten(path: &str) -> String {
    let inside = home().and_then(|home| path.strip_prefix(&home)?.strip_prefix('/').map(String::from));
    inside.map_or_else(|| path.into(), |rest| format!("~/{rest}"))
}

/// The opposite of `shorten`. None if it isn't on this computer.
pub fn expand(short: &str) -> Option<String> {
    match short.strip_prefix("~/") {
        Some(rest) => home().map(|home| format!("{home}/{rest}")),
        None => (short.starts_with('/') || has_drive(short)).then(|| short.into()),
    }
}

/// The name and the folder.
pub fn split(short: &str) -> (&str, &str) {
    let short = short.strip_suffix('/').unwrap_or(short);
    match short.rsplit_once('/') {
        Some((folder, name)) => (name, if folder.is_empty() { "/" } else { folder }),
        None => (short, ""),
    }
}

/// Look at each of them. May take long, if one is on another computer.
pub fn look(paths: Vec<String>) -> Known {
    let found = |path: &String| {
        let file = fs::metadata(expand(path)?).ok()?;
        Some(Found { size: (!file.is_dir()).then_some(file.len()) })
    };
    paths.into_iter().map(|path| (path.clone(), found(&path))).collect()
}

/// Whether Qt can show it. Guessed from the name.
pub fn is_picture(name: &str) -> bool {
    let end = name.rsplit_once('.').map(|(_, end)| end.to_ascii_lowercase());
    end.is_some_and(|end| {
        ["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "ico", "tif", "tiff"].contains(&end.as_str())
    })
}

pub fn size(bytes: u64) -> String {
    match bytes {
        0..1000 => count("%n bytes", bytes),
        1000..1_000_000 => format!("{} KB", bytes.div_ceil(1000)),
        1_000_000..1_000_000_000 => format!("{:.1} MB", bytes as f64 / 1e6),
        _ => format!("{:.1} GB", bytes as f64 / 1e9),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_of_files_is_understood() {
        let list = b"# from a test\r\nfile:///tmp/a%20b%25/%D9%85.pdf\r\nfile://host/etc\r\nsmb://nas/x\r\n";
        let paths: Vec<String> = uris(list).iter().map(|uri| path(uri)).collect();
        assert_eq!(paths, ["/tmp/a b%/م.pdf", "/etc", "smb://nas/x"]);
        assert_eq!(path("file:///100%"), "/100%");
        assert!(is_web(&["https://example.com".into()]) && !is_web(&uris(list)));
    }

    #[test]
    fn the_home_folder_is_left_out() {
        let home = home().unwrap();
        let path = format!("{home}/a/b.png");
        assert_eq!(shorten(&path), "~/a/b.png");
        assert_eq!(expand("~/a/b.png"), Some(path));
        assert_eq!(shorten(&format!("{home}x/b")), format!("{home}x/b"));
        assert_eq!((split("~/a/b.png"), split("/b/")), (("b.png", "~/a"), ("b", "/")));
        assert_eq!((expand("/etc"), expand("smb://nas/x")), (Some("/etc".into()), None));
    }

    #[test]
    #[cfg(windows)]
    fn drives_are_understood() {
        assert_eq!(path("file:///C:/a%20b.png"), "C:/a b.png");
        assert_eq!(expand("C:/a"), Some("C:/a".into()));
        assert_eq!(split("C:/a/b"), ("b", "C:/a"));
        assert!(!home().unwrap().contains('\\'));
    }

    #[test]
    fn missing_files_are_noticed() {
        let known = look(vec!["/".into(), "/nowhere/a".into()]);
        assert_eq!((known["/"], known["/nowhere/a"]), (Some(Found { size: None }), None));
        assert_eq!(
            (size(999), size(1001), size(1_234_567)),
            ("999 bytes".into(), "2 KB".into(), "1.2 MB".into())
        );
        assert!(is_picture("a.JPG") && !is_picture("png"));
    }
}
