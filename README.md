# Vstack

Clipboard history in a compact popup beside the mouse pointer. The same on KDE Plasma, GNOME Shell 50 and 51 (both on Wayland), Windows and macOS.

**Status: milestone 3.** Copies text, formatted text (HTML, RTF), images and files, stores them, and pastes them back exactly, with or without formatting. Every system has the same popup, settings and features. What still differs is under [What differs](#what-differs).

## Milestones

| | Milestone | Status |
|---|---|---|
| 1 | Popup beside the mouse, with sample cards | Done |
| 2 | Real copy and paste, with or without formatting | Done |
| 3 | Stored history, full search, automatic checks | Done |
| 4 | A stable base: checks that pass, more secrets recognised, version 0.1 | Next |
| 5 | The shell: every feature becomes a module that can be turned off | Works on KDE, GNOME and macOS. Translations are planned |
| 6 | Network: the speed and use of each app, and a speed test | Works on KDE and GNOME. New on macOS and Windows, and not tried on real ones yet |
| 6b | System: processor, memory, disks, graphics, battery and programs | Works on KDE and GNOME. New on macOS and Windows, and not tried on real ones yet |
| 7 | File shelf | Planned |
| 8 | Send and receive with LocalSend | Planned |
| 9 | Flyouts for media, volume and lock keys | Planned |
| 10 | Panel widget and visualizer | Planned |
| 11 | Windows | Early version of the clipboard |
| 12 | macOS | First version of the clipboard, not tried on a real Mac yet |

Details are in the [roadmap](ROADMAP.md).

## Install on CachyOS or Arch Linux: KDE Plasma (early version)

CachyOS installs KDE Plasma unless you chose another desktop. You need Plasma 6.4 or newer on Wayland: `echo $XDG_SESSION_TYPE` must say `wayland`.

```sh
sudo pacman -S --needed base-devel git
git clone https://github.com/MoatazTabl/Vstack.git
cd Vstack/packaging/arch-kde
makepkg -si
```

Log out and back in, then press Meta+V. That key opened KDE's own clipboard history before; Vstack takes it over once, when it first starts. You can pick other keys in Vstack's settings, which tell you if something else uses them already.

- **Works:** everything in the table of keys below, "Clear all", several screens, scaling, Arabic and English keyboards. The glass is see-through from Plasma 6.7 on, if the blur effect is on, and solid before that.
- **Images and files:** images are saved and pasted byte for byte. Of copied files, Vstack only keeps where they are, and tells you if one was moved or deleted. Pasting them always copies, also if they were cut.
- **Images as files:** the actions of an image (Tab) save it in your Pictures folder, or paste the path of a file with it, which is handy for programs in a terminal. That file is only for this session: it is private, and deleted at logout, or earlier together with the copy.
- **Tabs:** text (with colors), code, links, images, files and pinned copies. Vstack guesses the kind from the text, so it is sometimes wrong. That never changes what is pasted.
- **Older copies:** scroll down to go back through the whole history. Each day before today has a heading.
- **QR code:** "Show QR code" in the actions (Tab) lets a phone scan a link or a text of up to about 1,000 letters, or half of that in Arabic. Short ones have the logo in the middle. It is made on your computer, so it needs no network. Passwords and keys don't have it.
- **Links:** open one in your browser from its actions, or paste it without the tracking codes that Vstack knows, such as `utm_source`. The saved copy stays as it was.
- **Modules:** the settings have a page to turn the clipboard off. Nothing is saved then, and the shortcut is free for other programs. The history stays, but passwords and keys that aren't pinned are deleted at once.
- **Network:** a page in Toolbelt shows how fast the network is used now, and how much each app and the whole computer used today and in the last 7, 30 or 90 days. Click a day or an app in the graph to see only that. "Test speed" measures latency, also while the line is busy, download and upload. "Warnings and more" tells you when the computer or an app used more than you want, or when a new app uses the network, and saves everything as a CSV file. This module is off at first.
- **System:** another page shows what the processor, memory, disks, graphics cards and battery do. Click one for details. Below are your apps with their processor, memory, disk and network use, or every program, also as a tree. Search and sort them, and click one to quit it, force it to quit, send it a signal, follow it, or change its priority. It only looks while the page is open, and is off at first too.
- **What the system page can't show:** Linux only tells root how many watts the processor uses, and Windows only tells administrators the temperature. On Windows there are no signals.
- **Tray icon:** a click opens Toolbelt, the window with every module. Its menu can open the clipboard history, pause or resume saving, clear the history, and open the settings.
- **First start:** a window explains the most important keys and what happens to your copies. The settings show it again.
- **Arabic:** all texts and the whole layout, from the right. Vstack follows the language of the system, or the one you pick in the settings.
- **Several screens:** the popup opens beside the mouse, or always in the middle of the screen that you pick on the page "Popup" of the settings.
- **Games and videos:** while one fills the screen, no drop falls beside the pointer. The shortcut still opens the popup.
- **Designs:** eight, each with its own windows, buttons, tabs and lists. Vstack; Liquid glass, which bends what is behind it at its edges; Minimal; Retro, like a program from the nineties; Terminal; Edgerunner; Paper; and Bold. Pick one in the settings under Design.
- **Themes:** light, dark, or like the system, each in the colors of Vstack or of one of 11 packs: Catppuccin, Dracula, Everforest, Flexoki, Gruvbox, Kanagawa, Nord, Rosé Pine, Solarized, Tokyo Night and High contrast. Pick them on the page "Themes" of the settings.
- **Your own theme:** put a file such as `~/.config/vstack/themes/mine.json` beside the settings (`themes` in Vstack's settings folder on Windows and macOS). It is listed after the others when you open the settings again:

  ```json
  {"name": "Mine", "dark": {"glass": "#102030", "main": "#ffffff", "code": "#ffee00", "link": "#00eeff", "image": "#00ff88", "file": "#ff66aa"}}
  ```

  `glass` is the background and `main` the text. `light` can be there too, with colors for light windows, and `second`, `hint` and `text` for the quieter text and for copies of text. Colors that would be hard to read as text are made lighter or darker.
- **Settings:** the language, the shortcut, the screen, the theme, how see-through it is, how much history to keep, whether to hide passwords, keys and one-time codes, excluded apps, animations, and the drop beside the pointer. Open them from the list, with the button beside the search or Ctrl+comma, or from the tray icon.
- **Shortcut:** click "Change" and press the new keys. Vstack names what uses them already, and only takes them if you want that. Keys that are needed to type, copy or paste are refused.
- **Excluded apps:** copies made in these apps are never saved. Wayland doesn't tell which app a copy comes from, so Vstack goes by the app that has the focus, or had it half a second before.
- **After an update:** if a part of the old version is still running, the list says so and has a button to restart it.
- **Preview:** shows the whole copy beside the list. In code, click lines to paste only those. In a color, pick how to write it. Images can be shown in their real size.
- **App names:** each copy shows the app that had the focus when it was made, which isn't always the right one. The name is saved with the copy.
- **Pause:** the button next to "Clear all" stops saving copies for 10 minutes. "Keep paused" makes it last until you resume, also after a logout, and a notice reminds you at login. Copies made while paused are never saved. KDE's own clipboard history still keeps them.
- **Permission:** the package's desktop file lets Vstack press the paste keys and see which app is focused. KDE doesn't ask you about it.
- **Turn off:** `systemctl --user stop vstack-kde`. **Remove:** `sudo pacman -R vstack-kde`. Your history stays in `~/.local/share/vstack`.

Vstack only presses the paste keys in the window that you came from. If that is gone, or doesn't get the focus back, nothing is pasted, and Vstack tells you that the copy waits on the clipboard. An app that hands over nothing for 10 seconds has stopped answering, so its copy isn't saved. Large copies may take longer, as long as they go on.

KDE's own clipboard history keeps working next to it, in the system tray, and keeps its own list. After removing Vstack, give it Meta+V back in System Settings if you want to. Removing a copy in Vstack doesn't remove it there. KDE also puts its latest copy back on the clipboard at login. Vstack doesn't save that again. Your own first copy can be mistaken for it in the 15 seconds after login or a restart of Plasma; copy it again if it is missing.

## Windows and macOS (early versions)

Both show the same popup, list, search and settings as on KDE. Download them from the [latest release](https://github.com/MoatazTabl/Vstack/releases/latest).

- **Windows 10 or 11:** unpack the folder, and start `Vstack.exe`. Then press Win+V. That key opened the clipboard history of Windows before; Vstack takes it over, and you can pick other keys in its settings.
- **macOS 13 or newer:** open the `.dmg`, move Vstack to your Applications, and open it. Then press Control+Command+V. macOS asks once whether Vstack may control the computer (Accessibility), which it needs to paste for you. Without it, the copy waits on the clipboard for Command+V.
- **The first warning:** both systems warn, because neither version is signed by a developer that they know. On Windows choose "More info", then "Run anyway". On macOS open System Settings, Privacy & Security, and choose "Open anyway".
- **Start by itself:** choose "Open at login" in the menu of the icon, in the tray or the menu bar.
- **Updates:** once a day Vstack asks GitHub for a new version, downloads it, and tells you when it is ready. It is installed when Vstack starts again, or at once with "Restart to update" in the menu of the icon. In the settings you can choose "Only tell me" or "Off". Vstack only takes versions that are signed with its own key. If a new one can't start on Windows, the old one comes back. macOS may ask for the Accessibility permission again after an update.
- **Your history** is in `%LOCALAPPDATA%\Vstack` on Windows, and in `~/Library/Application Support/Vstack` on macOS.
- **Windows:** Vstack can't paste into a program that runs as administrator. The copy waits on the clipboard then.

## What differs

Everything not in this table is the same everywhere.

| | KDE Plasma | GNOME | Windows, macOS |
|---|---|---|---|
| Glass | Blurred from Plasma 6.7 on | Blurred by the extension | Solid |
| Liquid glass | Bends what is behind it. For that KDE gives Vstack a picture of the screen when the popup opens, which stays in memory until it closes | The extension bends it, without a picture | On Windows as on KDE. On macOS only the shine is drawn, because Apple would ask whether Vstack may record the screen |
| Images | Byte for byte | Byte for byte | Saved as PNG |
| Images pasted as a file | Deleted at logout | Deleted at logout | Deleted at the next start |
| Excluding an app | Any installed app | Any installed app | Only while it runs |
| Icon | System tray | Top bar | Tray or menu bar |
| Needs | Nothing else | The extension in the package, turned on | Accessibility permission on macOS |
| New versions | With the system's updates | With the system's updates | Vstack finds them itself |

## Install on CachyOS or Arch Linux: GNOME

Check that you use GNOME with `gnome-shell --version`.

```sh
sudo pacman -S --needed base-devel git
git clone https://github.com/MoatazTabl/Vstack.git
cd Vstack/packaging/arch
makepkg -si
```

Log out and back in, then turn it on:

```sh
gnome-extensions enable vstack@moataztabl.github.io
```

Then press Super+V. Everything in the list for KDE above works here too, with the same popup, preview, tabs, actions and settings.

- **The extension is needed:** GNOME lets no other program see what you copy, open a window beside the pointer, or press the paste keys. It only does that. The rest is the program `vstack-gnome`, which starts at login. If the extension is off, a notice tells you.
- **Icon:** it is in the top bar. A click opens its menu, with "Open Vstack", "Open Toolbelt", pause, "Clear all" and the settings.
- **Coming from an older Vstack:** your history, shortcut, theme and colors stay. The page for the extension in GNOME's Extensions app is gone; its switches are in Vstack's settings.
- **Update:** `git pull`, then `makepkg -si` again, and log out and back in.
- **Remove:** `sudo pacman -R vstack`. Your history stays in `~/.local/share/vstack`, so delete that folder too if you don't want it.
- **New GNOME version:** CachyOS gets new GNOME versions early. pacman won't update to GNOME 52 while this Vstack is installed, because it hasn't been tested there. Update Vstack first, or remove it.
- **Shortcut does nothing:** another extension may use Super+V too. GNOME's own message list also did. Vstack leaves it Super+M, and gives Super+V back when you turn Vstack off. You can pick other keys in Vstack's settings, which name what uses them already.

## Try it safely

This opens a separate GNOME Shell window with its own settings, so it can't change your session:

```sh
sudo pacman -S --needed mutter-devkit rust   # CachyOS, Arch
sudo apt install mutter-dev-bin              # Ubuntu, and Rust from https://rustup.rs
dev/devkit.sh
```

Press Super+V inside that window.

| Key | Action |
|---|---|
| Super+V (Meta+V on KDE) | Open or close. Moves the popup if the mouse is somewhere else by now |
| Up, Down, mouse wheel | Move through the list |
| Enter or click | Paste with formatting |
| Shift+Enter or Shift+click | Paste as plain text |
| Any letter | Search. You can also move the cursor, select and correct what you typed |
| Right, Left | Open or close the preview, while the search is empty |
| Ctrl+Down, Ctrl+Up | Go to the next or previous day |
| Ctrl+O | Open the selected link in the browser |
| Ctrl+comma | Open the settings |
| Tab | Actions, such as pasting code on one line |
| Ctrl+Tab | Next tab |
| Ctrl+E | Change the text before pasting it. Enter pastes, Shift+Enter starts a new line, Esc goes back. The changed text is saved as a copy of its own; the original stays |
| Ctrl+P | Pin |
| Ctrl+Shift+P | Pause for 10 minutes, or resume |
| Delete | Remove, while the cursor is at the end of the search |
| Ctrl+Z | Bring back what you removed in the last 10 seconds, also after "Clear all" |
| Ctrl+Shift+Delete | "Clear all" |
| Ctrl+Enter, or a click on its icon | Add the copy to the paste order, or take it out. Enter then starts: each Ctrl+V gives the next copy |
| Esc or click outside | Close |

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

### Search

Search looks for each word you type, also inside longer words, in the full history. In a tab, it looks through everything that the tab shows, however old it is. It ignores case, Arabic spelling variants (أ/ا, ة/ه, ى/ي, tashkeel) and which digits you use (2026 or ٢٠٢٦). The best matches come first, and the newest first within each kind:

1. **Exact:** copies with everything you typed, first those that have it in one piece.
2. **The other keyboard layout,** US or Arabic: `lvpfh` finds "مرحبا".
3. **Apps and days:** `firefox invoice` finds copies from Firefox with "invoice" in them, and `firefox yesterday` in the Images tab finds the images from then. The days are `today`, `yesterday`, `monday` to `sunday`, and اليوم, امبارح, أمس and الأحد to السبت. A weekday is the last one, never today.
4. **Typos,** the fewest first: `userprofle` finds "getUserProfile". A word of three letters may only have two of them swapped: `gti` finds "git".
5. **First letters** of words that follow each other, if you type three to five: `gco` finds "git checkout".

The other layout, typos and first letters are only used if there are fewer than ten exact matches. They never find a copy that is hidden as a password.

The day of a copy is when you last copied **or pasted** it, the same as in the headings of the list. Copies from before Vstack remembered the app are not found by it.

## Privacy

- The history is in `~/.local/share/vstack/history.db` on Linux. Only your user can read it, but it is **not encrypted**. Besides each copy, it holds what kind it is, the app it came from, when it was copied and last pasted, and how often it was pasted. For copies from before Vstack remembered that, it stays unknown.
- Passwords are skipped if the app marks them, in the way that each system has for it (`x-kde-passwordManagerHint` on Linux).
- Other passwords are shown as dots, and deleted for good a minute after you last copied or pasted them. Pin one to keep it. These are: everything copied while a password manager has the focus (KeePassXC, Bitwarden, 1Password and others, listed in `crates/core/src/secret.rs`) or from its extension in Chromium, Chrome and similar browsers, keys in a form that only keys have, such as those of GitHub, and whatever you call a password. Such a key also counts inside an address (`https://KEY@github.com/a/b.git`), a header (`Authorization: Bearer KEY`) or a variable (`export NAME=KEY`), if that is all you copied.
- Something that only looks like a password is shown as dots too, but **never deleted**, because that is a guess. That includes an address with a password in it (`postgres://user:pass@host/db`), a token or password in a header or variable, and the numbers of payment cards.
- A longer text, a command or code is never hidden because of a password in it. Nor are placeholders, such as `${TOKEN}`.
- **One-time codes:** the settings can also hide copies of only 6 to 8 digits, and delete them five minutes after you last used them. This is off at first, because dates and order numbers look the same.
- **You decide:** "It's a password" and "Not a password" are in the actions (Tab). "Not a password" stays, also if you copy the same thing again.
- **What Vstack can't know:** a simple password, such as `sunshine`, that you copy from a note, from an extension in Firefox, or from a password field after making it visible. Say that it's a password, or pause Vstack first. While a password field shows dots, browsers copy nothing from it, and the password managers built into Chromium and Firefox mark what they copy.
- To turn all this off, use the page "Privacy" of the settings.
- **After going back to an older Vstack:** it doesn't open a history that a newer one made, and doesn't change it either. It tells you once to update. Versions from before this was added can't tell.
- **The search index** is only in memory. An update from a version that kept it in the history file removes it from there once, which needs some free space on the disk.
- Deleting a password from Vstack doesn't take it off the clipboard, or out of KDE's own clipboard history.
- Deleted copies are overwritten in the file after about 10 seconds, so you can still undo it until then. If the background service stops before that, they are overwritten when it starts again. Backups and SSDs may still hold old data.
- A damaged history file is kept as `history-damaged-1.db` in the same folder. Vstack never changes or deletes it, not even with "Clear all", so remove it yourself when you don't need it.
- Vstack itself never uses the network. On Linux its services aren't allowed to: for the network page the popup's service may only ask how much each connection carried. Two separate small programs do, and they know nothing about your copies:
  - `vstack-net` runs only while you test the speed. It sends zeros to Cloudflare and loads zeros from there, up to about 1 GB on a fast network. Cloudflare sees your IP address.
  - `vstack-update`, only on Windows and macOS, gets new versions from GitHub. GitHub sees your IP address then. You can turn it off in the settings.
- **Network use:** while that module is on, Vstack saves how many bytes each app used on each day, for 3 months, in a file that only you can read. Never where to, or what. The page has a button to delete it.
- **On Linux** counting all of an app's traffic, such as video in browsers, needs more rights than an app has. The package installs a small helper for that, `vstack-traffic`. systemd starts it when the network module is turned on, as a user of its own without any other rights, and it ends with that. It puts a counter into the kernel that adds up the lengths of packets for each app, and never looks at what is in them or where they go. Every program on your computer may ask it, but it tells nothing about other people. To turn it off: `sudo systemctl mask --now vstack-traffic.socket`. Then only TCP is counted for each app.
- **On Windows** the names of the apps need an administrator. "Show apps" asks for that once, and starts the helper `vstack-traffic`, which only counts, and ends with Vstack. Windows tells it the program and the length of each packet, and also the addresses, which it only uses to leave out what stays inside your computer. To start it later without a question, a copy is put into `C:\Program Files\Vstack helper`, and a task called "Vstack network use" into Windows' Task Scheduler. Other programs of yours could start it too, but only learn how much each app used. Delete the task and the folder to take the permission back. Without administrator rights of your own, Windows asks after each start.
- Opening a link asks your desktop to start your browser, only when you choose it. Logs never contain what you copied.

## Known limits

- **History limits:** 5,000 copies, 15 days since a copy was last copied or pasted, and 500 MB on disk. The oldest unpinned copies are removed first, for good. Pinned ones never are. The latest 200 copies only go when they are too old. You can change the limits in the settings; lowering one deletes older copies after a minute. The choice is in `~/.local/share/vstack/limits`.
- The heading of a day, and its place in the list, come from when a copy was last copied or pasted.
- Copies made while the daemon is down are lost if you log out before it is back. Removals are not.
- If the daemon can't save a change, you get a notice, and it is tried again later. Other changes still go through, except after "Clear all": everything newer waits for it.
- If the history file is damaged, Vstack starts a new one with the copies that are still in the popup, and you get a notice. Older copies stay in the damaged file.
- Text over 64 KB can't be edited before pasting.
- A copy over 50 MB is not saved, and you get a notice.
- Anything over 64 KB, and every image, is a file of its own in `~/.local/share/vstack/history.files`. It is passed on as an open file, so it never has to fit in the memory of Vstack. It is overwritten and deleted together with its copy. A large image also has a small picture for the list beside it, which is deleted with it, or as soon as the image is hidden.
- On GNOME, pasting anything but plain text needs Xwayland, which the package brings.
- A copy that has only HTML gets its text from that, without the exact look of tables and lists.
- VS Code's built-in terminal can't be told apart from its editor.
- App-private formats are not saved, so spreadsheet formulas may paste as values. Copies with RTF only are skipped.

## Release a version

1. Set the new `version` in `Cargo.toml`, run `cargo check` so that `Cargo.lock` has it too, and add a part for it at the top of `CHANGELOG.md`. That becomes the text of the release.
2. Push that to `main`, and then its tag: `git tag v0.2.0 && git push origin v0.2.0`. Or press "Run workflow" under "Actions", "Release".

GitHub then runs every check on every system. Only if all of them pass, it signs the files and publishes them, and every Vstack finds the new version. It needs the secrets `VSTACK_KEY` (the text of the secret key file) and `VSTACK_KEY_PASSWORD`. Everybody who can write to this repository can publish a version.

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
