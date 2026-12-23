# Roadmap

What is left to build. Milestones 1 to 3 are done; the [README](README.md) describes what works today. Work stops for review after each milestone, and between the parts of milestone 4.

## Milestone 4, first: fixes from the review

Found by trying everyday cases after milestone 3.

**Bugs**
- Pinned copies older than the latest 200 disappear from the list after a screen lock or login. They are still stored, and search finds them. They must always be listed.
- If the history file is damaged, the daemon stops and nobody is told. Show a notice, keep the damaged file, and keep saving new copies.
- Clearing is slow with large texts: eight texts of 100 KB took 1.7 s, and the extension waits 5 s at most. Clearing a big history must not time out, and the file must shrink afterwards.

**Popup**
- Only 5 one-line copies fit at once, because the icons are stacked. Put them side by side, so about 8 fit.
- Skip blank lines in the preview, and label copies that contain only spaces. Pasting stays exact.
- Add a small search icon to the header, so people know they can type to search.
- Home, End, Page Up and Page Down move through the list.
- The search box keeps its height when typing Arabic.

**Checks**
- Run the extension's JavaScript unit tests on GitHub too.

## Milestone 4, part A: better search and undo

**Search typed in the wrong keyboard layout**
- `lvpfh` typed with the English layout finds "مرحبا", and `اثممخ` finds "hello".
- Order: exact matches first. If there are none, the same keys in the other layout. If there are still none, similar words.
- Covers the US and standard Arabic layouts.

**Show where the match is**
- When the match is outside the start of the text, the card shows the lines around it.
- The matching words are highlighted.
- Only the card changes. Pasting still gives the full, exact copy.

**Undo delete**
- Ctrl+Z brings back the last delete or "Clear all" for 10 seconds, with pins and order.
- It uses the physical key, so it works with the Arabic layout.
- Deleted copies are wiped from the database when the 10 seconds end. If the daemon stops before that, it wipes them on the next start. They never come back by themselves.

**Fixes**
- The first typo search after a new copy takes about 10 ms. Target: under 5 ms.
- "Clear all" can't be reached with the keyboard.
- The "paste as plain text" icon has no tooltip.

## Milestone 4, part B: images, files and limits

**Images**
- Saved and pasted byte for byte, never resized or recompressed.
- The daemon makes the thumbnails. The full image is loaded only when pasting or viewing.

**Files**
- Pasted with their exact name, type and path. Vstack stores where the file is, not its contents.
- A file that was moved or deleted shows as unavailable.
- A cut file is pasted from history as a copy, never moved.

**View the full copy**
- A key opens the selected copy in full: long text with scrolling, or a large image.
- Esc goes back to the list. Enter pastes.
- Opening the popup must not get slower because of it.

**Limits**
- 50 MB per copy. In total: 10,000 copies, 30 days and 1 GB.
- The 1 GB counts the real size on disk. With the search index, 100 KB texts took 5.6 times their own size in a small test.
- The oldest unpinned copies are removed first. Pinned ones never expire.

**Less memory**
- The daemon takes over formatted pasting from the separate helper process, which uses about 21 MB.

## Milestone 5: ready for daily use

- Settings page, including the shortcut.
- Top bar icon: pause capture, clear history, settings.
- Start at login.
- A `.deb` package for Ubuntu.
- Test in a real session, and paste into browsers, VS Code, Files and LibreOffice.
- Test with a screen reader.
- The first open after start sometimes takes more than 16 ms. Measure it in a real session and fix it if it happens there.

## Milestone 6: other systems (plan only)

KDE, then Windows, then macOS. They reuse the Rust core and get their own popup, shortcut, copy detection and paste.

## Milestone 7: search text inside screenshots

- Find an image by the words in it, in Arabic or English.
- Runs on this computer only, in the background, never while the popup opens.
- Needs a text recognition program such as Tesseract, so it is optional and off by default.
- First step: measure accuracy, speed and memory on real screenshots, then decide whether to build it.

## Decided against

- A list of apps to ignore
- Quick paste with Ctrl+1 to 9
- Syncing between devices: Vstack doesn't use the network
- AI features
