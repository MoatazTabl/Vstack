//! Small files that must survive a logout, and the settings of KDE.

use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

/// The path of a file in Vstack's state folder.
pub fn file(name: &str) -> Option<PathBuf> {
    let state = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from).filter(|folder| folder.is_absolute());
    let state = state.or_else(|| Some(std::env::home_dir()?.join(".local/state")))?;
    Some(state.join("vstack").join(name))
}

/// The folder with the settings of all programs.
pub fn config() -> Option<PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|folder| folder.is_absolute());
    config.or_else(|| Some(std::env::home_dir()?.join(".config")))
}

/// Whether the user turned animations off in System Settings.
pub fn is_calm() -> bool {
    let Some(folder) = config() else { return false };
    let settings = fs::read_to_string(folder.join("kdeglobals")).unwrap_or_default();
    let factor = settings.lines().find_map(|line| line.strip_prefix("AnimationDurationFactor="));
    factor.and_then(|factor| factor.trim().parse::<f32>().ok()) == Some(0.0)
}

/// Whether KDE's windows are light. Qt doesn't tell, because it doesn't load the theme of KDE here.
pub fn is_light() -> bool {
    let config = config().unwrap_or_default();
    // The second file has what the global theme wants, the first what the user picked instead.
    let files =
        [config.join("kdeglobals"), config.join("kdedefaults/kdeglobals"), "/etc/xdg/kdeglobals".into()];
    let files = files.map(|file| fs::read_to_string(file).unwrap_or_default());
    let background = |text: &String| brightness(value(text, "Colors:Window", "BackgroundNormal")?);
    // Without colours there is only the name of their file. KDE is light if there is none either.
    let named = || {
        let name = files.iter().find_map(|text| value(text, "General", "ColorScheme"))?;
        let schemes = format!("color-schemes/{name}.colors");
        let mut folders = vec![std::env::home_dir()?.join(".local/share"), "/usr/local/share".into()];
        folders.push("/usr/share".into());
        folders.iter().find_map(|folder| background(&fs::read_to_string(folder.join(&schemes)).ok()?))
    };
    files.iter().find_map(background).or_else(named).is_none_or(|brightness| brightness > 0.5)
}

/// A value in one of KDE's files with settings.
fn value<'a>(text: &'a str, group: &str, key: &str) -> Option<&'a str> {
    let is_group = |line: &str| line.strip_prefix('[').and_then(|line| line.strip_suffix(']')) == Some(group);
    let lines = text.lines().skip_while(|line| !is_group(line.trim())).skip(1);
    let mut lines = lines.take_while(|line| !line.starts_with('['));
    lines
        .find_map(|line| line.split_once('=').filter(|(name, _)| name.trim() == key))
        .map(|(_, value)| value.trim())
}

/// From 0 to 1, of a colour such as `61,61,62` or `#3d3d3e`.
fn brightness(color: &str) -> Option<f32> {
    let parts: Vec<u8> = match color.strip_prefix('#') {
        Some(digits) => {
            let digits = u32::from_str_radix(digits, 16).ok()?;
            digits.to_be_bytes()[1..].to_vec()
        }
        None => color.split(',').take(3).map(|part| part.trim().parse().ok()).collect::<Option<_>>()?,
    };
    let [red, green, blue] = parts[..] else { return None };
    Some((0.299 * f32::from(red) + 0.587 * f32::from(green) + 0.114 * f32::from(blue)) / 255.0)
}

/// Replace the file in one step, so it is never half written. Delete it if there is no text.
pub fn write(file: &Path, text: &str) -> io::Result<()> {
    if text.is_empty() {
        return match fs::remove_file(file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    }
    if let Some(folder) = file.parent() {
        DirBuilder::new().recursive(true).mode(0o700).create(folder)?;
    }
    let new = file.with_extension("new");
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true).mode(0o600);
    options.open(&new)?.write_all(text.as_bytes())?;
    fs::rename(new, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_scheme_is_light_or_dark() {
        let scheme = "[Colors:View]\nBackgroundNormal=1,2,3\n\n[Colors:Window]\nBackgroundAlternate=0,0,0\nBackgroundNormal=239, 240,241\n[General]\nColorScheme=Breeze Light\n";
        assert_eq!(value(scheme, "Colors:Window", "BackgroundNormal"), Some("239, 240,241"));
        assert_eq!(value(scheme, "General", "ColorScheme"), Some("Breeze Light"));
        assert_eq!(value(scheme, "Colors:Window", "ColorScheme"), None);
        let light = |color| brightness(color).map(|brightness| brightness > 0.5);
        assert_eq!(
            ["239, 240,241", "61,61,62", "#eff0f1", "#3d3d3e"].map(light),
            [true, false, true, false].map(Some)
        );
        assert_eq!(["", "1,2", "#", "a,b,c"].map(light), [None; 4]);
    }
}
