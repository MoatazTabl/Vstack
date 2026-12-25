//! What is released, and whether that is really from us.

use std::collections::BTreeMap;
use std::fmt;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::str::FromStr;

use minisign_verify::{PublicKey, Signature};
use serde::{Deserialize, Serialize};

/// Such as 1.2.3.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Version([u32; 3]);

impl FromStr for Version {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let parts: Option<Vec<u32>> = text.split('.').map(|part| part.parse().ok()).collect();
        let parts = parts.and_then(|parts| parts.try_into().ok());
        parts.map(Self).ok_or_else(|| format!("{text:?} is no version"))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [major, minor, patch] = self.0;
        write!(to, "{major}.{minor}.{patch}")
    }
}

/// `latest.json`
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Release {
    pub version: String,
    /// By system.
    pub programs: BTreeMap<String, Program>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Program {
    /// Its name, next to `latest.json`.
    pub file: String,
    pub size: u64,
    pub signature: String,
}

impl Release {
    /// Only if it is signed.
    pub fn read(text: &[u8], signature: &str, key: &str) -> Result<Self, String> {
        check(text, signature, key)?;
        let release: Self = serde_json::from_slice(text).map_err(|error| error.to_string())?;
        let is_name = |file: &str| {
            let is_plain = |c: char| c.is_ascii_alphanumeric() || ".-_".contains(c);
            !file.starts_with('.') && !file.is_empty() && file.chars().all(is_plain)
        };
        match release.programs.values().find(|program| !is_name(&program.file)) {
            Some(program) => Err(format!("{:?} is no name for a file", program.file)),
            None => Ok(release),
        }
    }
}

/// Whether this was signed with the secret part of the key.
pub fn check(mut data: impl Read, signature: &str, key: &str) -> Result<(), String> {
    let wrong = |error: minisign_verify::Error| format!("the signature is wrong: {error}");
    let key = PublicKey::from_base64(key).map_err(wrong)?;
    let signature = Signature::decode(signature).map_err(wrong)?;
    let mut verifier = key.verify_stream(&signature).map_err(wrong)?;
    let mut part = vec![0; 1 << 16];
    loop {
        match data.read(&mut part).map_err(|error| error.to_string())? {
            0 => return verifier.finalize().map_err(wrong),
            size => verifier.update(&part[..size]),
        }
    }
}

pub(crate) fn check_file(file: &Path, program: &Program, key: &str) -> Result<(), String> {
    let file = File::open(file).map_err(|error| error.to_string())?;
    let size = file.metadata().map_err(|error| error.to_string())?.len();
    if size != program.size {
        return Err(format!("the update has {size} bytes instead of {}", program.size));
    }
    check(file, &program.signature, key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_compared_by_number() {
        let version = |text: &str| text.parse::<Version>().unwrap();
        assert!(version("0.10.0") > version("0.9.9"));
        assert!(version("1.0.0") > version("0.99.99"));
        assert_eq!(version("1.2.3").to_string(), "1.2.3");
        for wrong in ["", "1", "1.2", "1.2.3.4", "1.2.x", "v1.2.3", "1.2.-3", "../1.2"] {
            assert!(wrong.parse::<Version>().is_err(), "{wrong}");
        }
    }
}
