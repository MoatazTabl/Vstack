# Roadmap

What is left to build. Milestones 1 to 3 are done; the [README](README.md) describes what works today. Work stops for review after each milestone, and between the parts of milestone 4.

## Milestone 4, first: fixes from the review

Found by trying everyday cases after milestone 3.

**Popup**
- Only 5 one-line copies fit at once, because the icons are stacked. Put them side by side, so about 8 fit.
- Skip blank lines in the preview, and label copies that contain only spaces. Pasting stays exact.
- Add a small search icon to the header, so people know they can type to search.
- Home, End, Page Up and Page Down move through the list.
- The search box keeps its height when typing Arabic.

**Checks**
- Run the extension's JavaScript unit tests on GitHub too.

## Milestone 4, second: privacy and limits

**Pause capture** (done on KDE, still to do on GNOME)
- Pause for 10 minutes, or until turned back on. The popup shows when capture is paused.
- Copies made while paused are never saved, not even after resuming.

**Excluded apps** (done on KDE, still to do on GNOME)
- Copies made in these apps are not saved. The list starts empty: password managers are recognised anyway, and what comes from them is hidden and deleted after a minute.
- Needed because Vstack can only skip passwords that the app marks.
- First step: check how reliably the shell can tell which app a copy came from. The focused window may not be the source.

**Passwords and keys** (done)
- What is certainly one is covered in the list and deleted a minute after its last use, unless it is pinned: copies from password managers, keys with a known form, and what the user says is one.
- Also inside an address, a header or a variable that was copied alone. Without a known form it is only hidden, like the numbers of payment cards.
- One-time codes have a setting of their own, off at first.
- Not found: a key in the query of an address (`?key=`). Many of those are public, and deleting them would be worse.
- What only looks like one is covered, but never deleted. The user can say that it isn't one.
- It can be turned off.

**One-time codes**
- Short numeric codes are deleted after a few minutes. Optional and off by default, because it will sometimes guess wrong.
- Pinned copies are never deleted this way.

## Milestone 4, part A: better search, undo and pasting in order

**Search typed in the wrong keyboard layout** (done)
- `lvpfh` typed with the English layout finds "مرحبا", and `اثممخ` finds "hello".
- They come below the exact matches, and only if there are fewer than ten of those.
- Covers the US and standard Arabic layouts.

**Show where the match is** (done)
- When the match is outside the start of the text, the card shows the lines around it.
- The matching words are highlighted.
- Only the card changes. Pasting still gives the full, exact copy.

**Typos, names in code and first letters** (done)
- Similar matches come below a few exact ones, the fewest typos first. Also in the other keyboard layout.
- Names such as `getUserProfile` and `user-profile` are split into their words. `gco` finds "git checkout".
- The words of all copies are in memory for that, about 2 MB for 5,000 short copies.

**Apps and days** (done)
- "firefox invoice", "firefox yesterday" and الخميس. English and Arabic names.

**Arabic digits** (done)
- 2026 finds ٢٠٢٦, and the other way round. What was saved before is indexed again once.

**Search index in memory** (done)
- It replaces the index of SQLite. Both found the same in 150 random histories. The history file is a third to a half smaller, and is converted once.
- It needs more memory: about 3 MB instead of 1 MB for 5,000 short copies, and 15 MB instead of 6 MB if each has 1.2 KB.
- `cargo bench -p vstack-core --bench indexes` measures it.

**Small pictures of images** (done)
- Saved the first time an image is in the list, so that scrolling doesn't read the large ones again.

**Undo delete** (done)
- Ctrl+Z brings back the last delete or "Clear all" for 10 seconds, with pins and order.
- It uses the physical key, so it works with the Arabic layout.
- Deleted copies are wiped from the database when the 10 seconds end. If the daemon stops before that, it wipes them on the next start. They never come back by themselves.

**Paste several in order** (done)
- Select a few copies in the popup. Each paste then gives the next one, for example to fill in a form.
- A pill at the top of the screen shows the next one, and its × cancels the rest. So does a new copy.

## Milestone 4, part B: images, files and full view

**Images** (done on KDE)
- Saved and pasted byte for byte, never resized or recompressed.
- Each is a file beside the database. The full image is loaded only when pasting or viewing.

**Files** (done on KDE)
- Pasted with their exact name, type and path. Vstack stores where the file is, not its contents.
- A file that was moved or deleted is marked.
- A cut file is pasted from history as a copy, never moved.

**View the full copy**
- A key opens the selected copy in full: long text with scrolling, or a large image.
- Esc goes back to the list. Enter pastes.
- Opening the popup must not get slower because of it.

**Edit before pasting** (done)
- Text can be edited in the full view. The edit is saved as a new copy, so the original stays exact.

**Filter by type** (done on KDE, as tabs)
- One key switches between all, text, links, images and files. It works together with search, which finds old links, images and files too.

**Small actions** (done on KDE)
- Open a link, show a color next to its code, and remove tracking codes from a web address.
- Show a link or text as a QR code, for a phone.
- Save an image as a file, or paste the path of one, for programs in a terminal.
- All of it works offline. Only opening a link starts another app.

**Size limit** (done on KDE)
- 50 MB per copy, instead of 100 KB.

**Less memory**
- The daemon takes over formatted pasting from the separate helper process, which uses about 21 MB.

## The new design

Tinted glass, one color per kind of copy, and a preview that drips out of the list like honey. KDE comes first; GNOME keeps its current look until then.

**Done on KDE:** the list with its tabs, search, actions, and the preview for text, code, links, colors, images and files.

**Still to do, in this order**
- Send a copy to a phone with LocalSend.

**Timeline** (done on KDE)
- Scroll back through the history by day, with a heading for each day.
- Each copy shows the icon of the app it came from, where the system tells which app that is. Otherwise it keeps the icon of its kind. Done on KDE.
- The KDE version already saves the app's name and the time of each copy. Copies from before that have no app.

**Copy feedback**
- A tiny droplet beside the pointer when a copy is saved. Nothing appears for copies that are skipped, such as passwords, or while paused. Done on KDE.
- It never takes the focus or a click, and it doesn't move if animations are turned off in the system.
- On KDE a small KWin script tells where the pointer is. On Wayland an app only learns that while its own window is under it, so other systems need their own way.

## Milestone 5: ready for daily use

- More settings for GNOME: its page only has the switches for hiding passwords, keys and one-time codes.
- Notice when another GNOME extension uses Super+V too, and say so.
- Top bar icon for GNOME: pause capture, clear history, settings.
- Start at login.
- A `.deb` package for Ubuntu.
- Publish the Arch package in the AUR, so CachyOS can install it by name. Needs a public repository and a license.
- Test in a real session, and paste into browsers, VS Code, Files and LibreOffice.
- Test with a screen reader.
- The first open after start sometimes takes more than 16 ms. Measure it in a real session and fix it if it happens there.

## Milestone 6: other systems

One interface for every system, made with Qt, in `ui/`. The history, search and list are Rust. Each system only gets its own window placement, shortcut, copy detection and paste.

Qt was the only one of the toolkits tried on KDE that opened in under 50 ms on every screen setup and got every step of typing Arabic right. The others were iced, GPUI, Slint, GTK, a web view and Electron.

What the systems share is tested on Linux, Windows and macOS. Apart from `crates/app`, it has no window system, Qt or D-Bus in it:

- `crates/core`: the history file and its search.
- `crates/service`: limits, passwords that expire, and removals that can be undone.
- `crates/app`: what the popup and the settings do, on KDE, Windows and macOS. This one needs Qt.
- `crates/logic`: the list, tabs, links, paste order, QR codes, and changes that wait for the service.

**KDE Plasma:** an early version in `crates/kde` works on Wayland. Next, in this order:

- Try input methods such as Chinese in the search field.
- Copies that carry only HTML.
- The shortcut in keyboard layouts where the V key gives neither V nor ر, which is what Arabic gives.

**GNOME:** check whether the extension can show the same popup instead of its own. GNOME doesn't let other programs place a window beside the pointer.

**Windows:** an early version in `crates/desktop`. It was tried with Wine, where the popup is drawn after 37 ms, and has a test for real Windows. Next, in this order:

- Try it on a real computer: how fast it opens, the look of the glass, several screens with different scaling, and pasting into Office, browsers and terminals.
- Update it on a real computer: so far that was only tried with Wine.
- An installer, and a signature so that Windows doesn't warn.
- Starting Vstack again while it runs should open the popup.

**macOS:** the same program, with its own `ui/mac.mm`. The shortcut is Control+Command+V, because Command+V pastes there. It has never run on a real Mac yet, so that is next, and then an update there: macOS may not let one app replace another without asking. Then a signature, which needs a paid Apple developer account.

## Milestone 7: search text inside screenshots

- Find an image by the words in it, in Arabic or English.
- Runs on this computer only, in the background, never while the popup opens.
- Needs a text recognition program such as Tesseract, so it is optional and off by default.
- First step: measure accuracy, speed and memory on real screenshots, then decide whether to build it.

## Decided against

- Quick paste with Ctrl+1 to 9
- Syncing between devices in the background: Vstack only sends a copy when you ask it to
- AI features
- Tags, scripting and themes: pins, tabs for each kind and good search cover most of it
