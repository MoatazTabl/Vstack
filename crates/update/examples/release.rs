//! Makes the key for releases, and signs them. See `packaging/release.sh`.
//!
//!     cargo run -p vstack-update --example release -- key <secret key>
//!     cargo run -p vstack-update --example release -- sign <secret key> <version> <folder>
//!
//! The first asks for a password, and prints what belongs in `crates/update/release.pub`. The second signs
//! `Vstack-<version>-windows.zip` and `-macos.zip`, those that are there, and writes `latest.json`.
//! It asks for the password too, unless `VSTACK_KEY_PASSWORD` has it. For tests, `VSTACK_NO_PASSWORD` makes and uses
//! a key without one.

use std::error::Error;
use std::fs::{self, File, OpenOptions};
use std::io::{Cursor, Read, Seek, Write};
use std::path::Path;

use minisign::{KeyAlgorithm, KeyPair, SecretKey, SecretKeyBox};
use vstack_update::{Program, Release, Source, Version};

fn sign(key: &SecretKey, data: impl Read + Seek, about: &str) -> Result<String, Box<dyn Error>> {
    Ok(minisign::sign(None, key, data, Some(about), Some("signature of a Vstack release"))?.into_string())
}

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let is_open = std::env::var_os("VSTACK_NO_PASSWORD").is_some();
    match arguments[..] {
        ["key", secret] => {
            let mut options = OpenOptions::new();
            options.write(true).create_new(true); // never over another key
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            let mut file = options.open(secret)?;
            let pair = if is_open {
                KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519)
            } else {
                KeyPair::generate_encrypted_keypair(KeyAlgorithm::Ed25519, None)
            };
            let pair = pair.inspect_err(|_| drop(fs::remove_file(secret)))?;
            file.write_all(pair.sk.to_box(Some("secret key of Vstack releases"))?.into_string().as_bytes())?;
            println!("{}", pair.pk.to_base64());
        }
        ["sign", secret, version, folder] => {
            let _: Version = version.parse()?;
            let key = SecretKeyBox::from_string(&fs::read_to_string(secret)?)?;
            let password = std::env::var("VSTACK_KEY_PASSWORD").ok();
            let key =
                if is_open { key.into_unencrypted_secret_key() } else { key.into_secret_key(password) }?;
            let mut release = Release { version: version.into(), ..Release::default() };
            for system in ["windows", "macos", "linux"] {
                let file = format!("Vstack-{version}-{system}.zip");
                let Ok(data) = File::open(Path::new(folder).join(&file)) else { continue };
                let (size, signature) = (data.metadata()?.len(), sign(&key, data, &file)?);
                release.programs.insert(system.into(), Program { file, size, signature });
            }
            let text = serde_json::to_string_pretty(&release)?;
            let about = format!("Vstack {version}");
            let signature = sign(&key, Cursor::new(&text), &about)?;
            if !is_open {
                // Or nobody could install it.
                Release::read(text.as_bytes(), &signature, &Source::default().key)
                    .map_err(|error| format!("this isn't the key that Vstack knows: {error}"))?;
            }
            fs::write(Path::new(folder).join("latest.json.minisig"), signature)?;
            fs::write(Path::new(folder).join("latest.json"), text)?;
            println!("Signed: {:?}", release.programs.keys().collect::<Vec<_>>());
        }
        _ => return Err("see the top of crates/update/examples/release.rs".into()),
    }
    Ok(())
}
