# Developing

What is planned is in the [roadmap](../ROADMAP.md).

## How it works

- **Daemon** (`crates/daemon`): owns the full history. D-Bus starts it when needed. If it is down, changes wait and are sent in order later.
- **App** (`crates/app`): what the popup and the settings do, on every system. `app.rs` is the shell, and `clipboard.rs` is the clipboard, a module that can be turned off. Each of them only adds what the system does differently.
- **KDE version** (`crates/kde`): the clipboard, the shortcut and pasting on KDE Plasma. `tests/linux/run.sh kde` tries it in a hidden KDE session.
- **GNOME version** (`crates/gnome`): the same for GNOME, together with the extension (`extension/`). The extension tells it about new copies, places its windows and presses the keys. What is pasted goes on the clipboard through Xwayland. `tests/linux/run.sh gnome` tries it in a hidden GNOME session.
- **Linux** (`crates/linux`): what these two share.
- **Windows and macOS version** (`crates/desktop`): the same for these two, with the history in the same program.
- **Interface** (`ui`): the popup, made with Qt, the same everywhere. `kde.cpp`, `gnome.cpp`, `windows.cpp` and `mac.mm` are what each system needs. `desktop.cpp` is for both Windows and macOS.
- **Kinds** (`crates/kind`): tells links, code, colors, images and files apart, for the history and the popup.
- **Core** (`crates/core`): SQLite storage and search, for every platform.

## Try it safely

This opens a separate GNOME Shell window with its own settings, so it can't change your session:

```sh
sudo pacman -S --needed mutter-devkit rust   # CachyOS, Arch
sudo apt install mutter-dev-bin              # Ubuntu, and Rust from https://rustup.rs
dev/devkit.sh
```

Press Super+V inside that window.

## Test

```sh
gjs -m tests/position.test.js   # popup placement
gjs -m tests/packs.test.js      # theme packs
cargo test                      # storage, search and the rules of the popup
cargo test -p vstack-service    # also random histories; SEED=7 repeats one of them
cargo bench -p vstack-core      # search over 5,000 items, and the index with up to 100,000
tests/linux/run.sh kde          # the installed version, in a hidden KDE session; its parts are explained in the file
tests/linux/run.sh gnome        # the same in a hidden GNOME session
tests/measure.sh path/to/vstack  # processor time and memory while nothing is visible, on macOS and Linux
tests/desktop/mac.sh Toolbelt.app pictures                          # on a Mac; fills the clipboard and presses keys
cargo run -p vstack-desktop --example try -- path/to/vstack.exe   # the same on Windows
```

The random histories copy, pin, remove, undo, clear and restart in any order, with the popup's own list against a real history file. They check that no pinned copy is lost and that nothing wiped comes back.

The tests for KDE and GNOME are the same ones, against real compositors with throwaway settings: the popup, two screens, keyboard, mouse, search, both layouts, pasting in order, images and files, editing, links, the first start, the shortcut, excluded apps, the modules, the daemon being killed and coming back, and a damaged history. On GNOME they also paste into GNOME Terminal, and Ptyxis where systemd runs.

With `VSTACK_DEBUG=1` Vstack logs how long each opening takes, from the shortcut to the first frame.

## Release a version

1. Set the new `version` in `Cargo.toml`, run `cargo check` so that `Cargo.lock` has it too, and add a part for it at the top of `CHANGELOG.md`. That becomes the text of the release.
2. Push that to `main`, and then its tag: `git tag v0.2.0 && git push origin v0.2.0`. Or press "Run workflow" under "Actions", "Release".

GitHub then runs every check on every system. Only if all of them pass, it signs the files and publishes them, and every Vstack finds the new version. It needs the secrets `VSTACK_KEY` (the text of the secret key file) and `VSTACK_KEY_PASSWORD`. Everybody who can write to this repository can publish a version.


The Ubuntu 26.04 runner builds both Linux desktops and runs `bash packaging/ubuntu.sh gnome` and `bash packaging/ubuntu.sh kde`. The Windows runner needs NSIS in addition to Qt. The installer and portable ZIP use the same files. Keep the Windows and macOS update ZIPs in the release.

For publisher signatures, set these additional release secrets. Without them the desktop builds use the existing unsigned Windows and locally signed macOS paths.

- Windows uses `WINDOWS_CERTIFICATE` (base64 PFX) and `WINDOWS_CERTIFICATE_PASSWORD` with SignTool. The certificate must allow signing on the runner.
- macOS uses `MAC_CERTIFICATE` (base64 Developer ID Application P12), `MAC_CERTIFICATE_PASSWORD`, `APPLE_ID`, `APPLE_TEAM_ID` and `APPLE_APP_PASSWORD` (an app-specific password). The workflow signs and notarizes the app and disk image and staples both tickets.
