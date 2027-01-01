# Roadmap

Vstack grows from a clipboard history into one small app with several modules: the clipboard, network speed, a file shelf, sending to other devices, and flyouts for media, volume and lock keys. The [README](README.md) describes what works today. Work stops for review after each milestone.

It has two aims, in this order:

1. **Light and fast.** It uses almost no processor time and little memory, and the clipboard popup never gets slower because of another module.
2. **The quickest way to move things** between apps and devices.

## Modules

Every module can be turned off, and works without the others.

| Module | What it does | Status |
|---|---|---|
| Clipboard | History, search, preview, pasting in order | Works on KDE and GNOME. Early versions on Windows and macOS |
| Network speed | Which apps are downloading or uploading, and how fast | Works on KDE and GNOME. Not tried on real Windows and macOS |
| File shelf | Holds files, images, text and links while you go where they belong | Milestone 7 |
| LocalSend | Sends to and receives from phones and computers nearby | Milestone 8 |
| Media | What is playing, its controls, and what comes next | Milestone 9 |
| Volume | The volume of the system and of each app | Milestone 9 |
| Lock keys | Shows when Caps Lock, Num Lock or Scroll Lock changes | Milestone 9 |
| System | Processor, memory, disks, temperatures, battery and programs, as in btop | Works on KDE and GNOME. Not tried on real Windows and macOS. More in milestone 6c |
| Devices | Hardware inventory, link rates, observed changes and reports | Separate module under development in milestone 6c |
| Panel widget | Media, the visualizer and the network speed in the taskbar, panel or menu bar | Milestone 10 |

Every feature is for KDE, GNOME, Windows and macOS. All of them show the same windows, so each feature is built once. On GNOME (`vstack-gnome`) a small extension does what no other program may: see copies, place a window beside the pointer, and press keys.

## Low use of processor and memory

This is part of every milestone, not something for the end. A module that is over a limit isn't done.

**Three states.** Each module is always in one of them:

- **Off:** nothing is loaded. No thread, no connection, no memory.
- **Waiting:** it only listens for events of the system, such as a new copy or a new track. It never looks at something again and again.
- **Visible:** it may do its full work, such as drawing or measuring, and stops when it is hidden.

**Limits.** These are targets. `tests/measure.sh` measures the first two.

Where it was before the modules, version 0.1.0 on a Mac with macOS 27: 0.10% to 0.13% of one core and 65 MB while nothing was visible, with an empty history. In the test on GitHub the popup was drawn after 17 ms, and after 352 ms the slowest time. With the clipboard as a module it is 0.05% and 66 MB, and 0.03% and 30 MB while that is off. These numbers vary a little each time.

On KDE, with an empty history: 0.00% and 62 MB before the modules, 60 MB with the clipboard as a module, and 35 MB while that is off, without the daemon. The popup was drawn after 31 ms before and after (median of 50), and within 43 and 37 ms in 95 of 100 cases. Windows is still to be measured.

On macOS the clipboard needs a timer, four times a second: the system tells nobody about a copy.

| | Target |
|---|---|
| Processor, nothing visible | Below 0.1% of one core on average, and no timers, except for the network module |
| Memory, only the clipboard, nothing visible | Not more than before the modules |
| Memory, all modules on, nothing visible | Below 100 MB for all programs of Vstack together |
| From the key press to the first picture of the clipboard | Below 50 ms in 95 of 100 cases, with all modules on |
| Network speed, while visible | Below 1% of one core |
| System, while visible | Below 2% of one core |
| Visualizer, while music plays | Below 3% of one core, and nothing when it is paused or hidden |
| Memory after a day of use | The same as after the first hour, within 10 MB |

- Memory is counted with shared parts split between the programs that use them (PSS on Linux).
- A script measures all of this, and its numbers are compared before and after each module.
- Windows, pictures and helpers are only made when they are needed, and given back afterwards.

## How it is built

| Part | What it does | Network |
|---|---|---|
| Main program | The popup, flyouts, shelf, tray icon and settings | None. It may ask the kernel about connections, but can't make any. That needs one more line in its service: `AF_NETLINK` |
| `vstack-daemon` | The history | None |
| `vstack-net` | The speed test and LocalSend. Runs only while it is needed | Internet for the speed test, otherwise only the local network |
| Panel widget | A small widget for Plasma, and a program of its own on Windows, so a crash there can't touch the clipboard | None |

- `crates/app` does two things now: it holds the window together, and it is the clipboard. These are split into a shell and a clipboard module. The shell has the windows, tray, shortcuts, settings, theme and translations, which all modules share.
- What a module decides is tested without a window, as in `crates/logic`. Each system only adds what it does differently.
- A module that fails is turned off with a notice. The others go on.
- All texts can be translated. English and Arabic come first, with the layout from right to left.

## Milestone 4: a stable base

**Checks**
- The checks that failed on GitHub have fixes. Run all of them once by hand, to see that they pass, also on Windows and macOS.
- On Windows, the latest copy came late in the test. The popup selects it now when it arrives. Find out from the log why it is late.
- Then resume the checks: the quick ones with every change, and all of them once a week. That is prepared in `ci.yml`.
- Run the extension's JavaScript unit tests on GitHub too. Prepared in `ci.yml`.

**History** (done)
- Recognise more secrets: addresses with a password or token in them, `Bearer` lines, `NAME=token`, and card numbers.
- An older Vstack refuses to open the history of a newer one, and leaves it as it is.
- The search index is only in memory. See "Clipboard" below.

**Release**
- A license, and version 0.1. GitHub makes, signs and publishes a release when a version tag is pushed, and Vstack updates itself on Windows and macOS. For Arch Linux each release has a repository for pacman.
- Later the Arch package in the AUR.
- Measure processor use, memory and the time to open, as the starting point for the limits above. Done on macOS and KDE, still to do on Windows.

**Done when** all checks pass, and Vstack was used every day for a week without a problem.

## Milestone 5: the shell and its modules

- Split `crates/app` into the shell and the clipboard module, without changing what the user sees. Done.
- The three states, with a test that a module which is off costs nothing. Done, but switching was not tried on Windows so far.
- A page in the settings to turn modules on and off. New modules start off after an update. Done.
- Shared settings: on which screen, light or dark, how see-through, and no drop while a game or a video fills the screen. Done. Not tried on real Windows and macOS. The popup still opens over a game when the shortcut is pressed. KDE and GNOME blur what is behind the windows.
- Translations, with Arabic, written from the right. Done. A native speaker should still read all texts once.

**Done when** the clipboard works as before, opens as fast, and needs no more memory.

## Milestone 6: network speed

The smallest new module, so it also proves that the three states work.

- The total speed, down and up.
- A list of the apps that use the network now, with their icon and speed, the fastest first.
- How much each app has used since the module was opened.
- How much each app and the whole computer used on each day, for 3 months. That has to be counted all the time, so while the module is on it looks every 3 seconds, and every second while its page is visible. It never looks at what is sent or where to.
- A speed test: latency, jitter, download and upload. Only when the user starts it, in a program of its own (`vstack-net`).
- A small speed in the panel is possible, but off by default: it is the one thing that has to measure all the time.

**How, on each system**

| | Total | For each app |
|---|---|---|
| KDE | From `/proc/net/dev` | A helper with two rights, `vstack-traffic`, puts a small program (eBPF) into the kernel, which adds up the bytes of each socket. `sock_diag` and `/proc` tell which app has it. Without the helper, only the TCP connections of the user: the kernel counts those by itself |
| Windows | From the system | From Windows' events for each packet (ETW), over TCP and UDP. Needs an administrator, so it is optional and a small program of its own |
| macOS | From the system | What `nettop` uses, over TCP and UDP. No special rights |

- Tried on Linux as a normal user: one look at 314 connections took 0.44 ms of processor time, and the speed was right. The app of a connection is only looked for when that is new, first in the programs that had some before. Looking through all of about 320 processes takes 17 ms.
- Not done by copying every packet to a program, as the helper of KDE's System Monitor does. That has used a whole core with many connections. The kernel only adds up lengths, and Vstack reads the sums.
- **What it can't tell:** on Linux, the use of other people on the same computer, and parts of the headers of packets. The rest of the total is shown as "Other", never guessed. Programs of the system, such as pacman, are named if only one can be meant. An app that uses a VPN which is a program itself, such as OpenVPN, counts for both.
- **To find out:** whether the name and progress of a file that is downloading can be shown too. The kernel doesn't know them. Plasma does for some apps, such as Dolphin, and for browsers with its add-on.

**Done so far**
- KDE: each app over TCP and UDP, also those of the system. The helper was tried in a virtual machine, with its real service: two programs over UDP, one of them root's, and one over TCP were each within 4% of their speed, and nothing stayed in the kernel afterwards. With a video on YouTube in Chrome there, 91% of the packets were UDP, and Chrome got about 99% of the bytes. Still to try on a real desktop.
- Without the helper: each app over TCP. Tried in a virtual machine with downloads and an upload of a known speed: within 5%, apart from the first second. On a real desktop with VS Code too. Still to try with Firefox, Chromium and Steam.
- Without the helper, what a connection carried between the last look and its end counts for no app, only for "Other". That is at most 3 seconds.
- If the kernel was updated and the computer wasn't restarted, the kernel can't load the part that tells. The page says that, and shows the total.
- macOS: each app. The saved use and the speed test were not tried there yet.
- Windows: each app over TCP and UDP, once the user allowed the helper `vstack-traffic` to run as an administrator. It ends with Vstack. The permission is remembered with a task in Windows' Task Scheduler. Only compiled so far, never run: try it on a real computer.

**Done when** a download over TCP in Firefox, Chromium and Steam is shown with the right speed, within 10%, and it needs less than 0.1% of one core while it is hidden.

**Also done**
- A graph of the last 7, 30 or 90 days, for everything or one app, and a scale on the live one.
- Search and sort the apps, and save the numbers as CSV.
- Warnings for a day, a month and each app, and for new apps.
- The speed of each network, such as Wi-Fi and a VPN.
- The speed test leaves out pauses of the connection and tells how long they were, and measures latency while the line is busy.
- GNOME: the whole module, tried in GNOME Shell 51.
- Windows: the page and the speeds were tried in Wine. The use of each app was not.

## Themes (done)

- 11 packs of colours, each for light and dark windows, and files of the user. All are in `ui/packs.mjs`.
- Tried on KDE and in GNOME Shell 51. On Windows and macOS the interface is the same as on KDE, but it wasn't run there.

## Milestone 6b: the system (done, not tried on real Windows and macOS)

What btop shows, in a page of its own. It measures nothing while it isn't visible.

- Processor: all and each core, frequency, temperature, load, time since the start, and watts where that is possible.
- Memory and swap. Disks: how full, and how fast they read and write. Battery.
- Graphics cards: use, memory, temperature and watts. Asking keeps a sleeping NVIDIA card awake, so an idle one is left alone, and shown as asleep.
- Programs: search, sort, a tree, details, pause the list, follow one, end one, send it a signal, and change its priority. Grouped by app, with the network use of each beside its processor and memory.
- What needs more rights is not shown yet: watts on Linux, temperatures on Windows.

**Done when** it runs on all four systems, its numbers match those of btop, and it needs less than 2% of one core while visible.

**Measured** on KDE in a virtual session, where the processor also draws: 3% of one core while the page is visible, and 0.1% once it is closed. Still to measure on a real desktop.

## Milestone 6c: more for the system page

Ideas from [Argus](https://github.com/Ray-lea/Argus), a task manager for Windows. Only the ideas: its code is under the AGPL, so none of it is copied. When this comes relative to the other milestones is still open.

**1. Ports and files in use**
- Search for a port such as 8080 and see which program listens on it, and which are connected to it.
- Drop a file or folder on the page and see which programs use it.
- End one of those programs from there.
- It only looks when asked, so it costs nothing while the page is closed.

**2. What starts by itself**
- See the apps that start at login, and turn them off or on again.
- See the services, and start or stop them, or choose whether they start with the computer. Where that needs more rights, the system asks for the password.

**3. What was busy before**
- Pick a moment in the last days, and see which programs used the processor, memory, disk and network most.
- This has to measure all the time, unlike the rest of the page. So it is optional and off at first, and says what it costs. First step: measure that, and decide how often it looks and how long it keeps the numbers.
- It stays on this computer, and can be deleted.

**4. Devices**

Ideas from [Plugged](https://github.com/TriptoAfsin/plugged), which shows what is connected to a computer. Its code is under the AGPL too, so none of it is copied.

The inventory lives in a separate Devices module. It lists what is plugged in, what needs attention, free ports, and what came and went, and can watch while Vstack runs, which is off at first. Linux tells the most, the [guide](docs/guide.md) says what other systems can't. Windows and macOS are still to be tried on a real computer, and so is the KDE version.

Still open:

- SD cards in a built-in reader can't be ejected on Linux yet.
- The diagnosis of a USB device on Windows and macOS. The speed test works there, but is untried.
- A mark on the tray icon while there is a problem.
- Which devices get PCIe lanes from the processor and which share the chipset's, and where on the computer each port is.
- Windows: free ports, Wi-Fi details, Bluetooth battery, screen refresh rates, and devices and drivers that are left over.
- macOS: ports, free ports, connected Bluetooth devices and screen refresh rates.
- The Bluetooth codec, and wear of a drive.
- Perhaps: a command for the terminal, and several computers in one view through a shared folder.

**5. Smaller things**
- Disk health, from what the disk itself reports. That may need more rights.
- Rules, such as always starting an app with a low priority.

The access for AI programs that both have is left out, see "Decided against".

**Done when** each part works on KDE, GNOME, Windows and macOS, or the guide says what a system can't do, and the page needs no more than before while it is closed and both the history and the notice about drives are off.

## Milestone 7: the file shelf

- Drop files, folders, images, text and links on it, go somewhere else, and drag them out again. One, several or all.
- Three ways to open it: the edge of the screen, a shortcut, and the tray icon.
- Put a copy from the clipboard on the shelf, and copy from the shelf.
- Preview, pin, undo, and copy or move when dragging out.
- It only remembers where a file is. Removing it from the shelf never deletes the file. Only what has no file, such as an image from a web page, is saved until it is removed.
- A file that was moved or deleted is marked, and stays until the user removes it.
- Text is dragged out as text, not as a file.

**So far:** all of the above, and several shelves, zipping, and halving or converting pictures. On GNOME the shortcut needs the clipboard to be on. A picture from a web page is only kept if the browser hands it over, because Vstack downloads nothing. Web pictures were tried on GNOME only, with Chrome. A test drags text to the shelf and out of it, also from the edge, on KDE and GNOME. Files between real apps, Windows and macOS are still to be tried.

It also tidies itself: what another app took leaves, and the empty shelf closes. Files that were dropped together are one stack, and several things can be chosen with a tick. A key can't be used for that: the shelf doesn't take the keyboard from the app in front, and on Wayland it doesn't see Ctrl or Shift then.

**Later:** sharing by an online link. It needs a server to hold the files, and would be the first thing to send anything of the user's away, so it has to be decided first what server and whose.

**Still open:** changing the shortcut in Vstack's settings.

**Done when** files go between Dolphin, Firefox, Chromium, VS Code and a chat app, on two screens.

## Milestone 8: LocalSend

- Send a copy, or what is on the shelf, to any device with the LocalSend app.
- Then receive: files land in Downloads, or in a folder that the user picks for all or for one transfer, and on the shelf, text on the clipboard.
- While the module is on, others can ask to send something, from the start of Vstack. That can be limited to 10 minutes, or turned off. Every transfer has to be accepted.
- Names of files are cleaned, the free space is checked first, and what was only half received is deleted.
- A hidden password is never sent without asking.
- `vstack-net` starts when it is needed and ends by itself. It looks for devices only while the list of them is open.
- If the LocalSend app is running already, both want the same port. Vstack says so.
- Later, perhaps: a QR code with an address, so a phone can fetch a file without an app.

**So far:** all of the above except the QR code, as the module "Share". A small window sends with one click on a device, and a card in the corner of the screen asks before anything comes. It works in both directions with the official LocalSend program for the command line (1.19.2), with texts, folders and a file of 2 GB, while `vstack-net` stays below 5 MB. A test on KDE and GNOME sends and receives between two of our own. Phones, Windows and macOS are still to be tried.

**Done when** it works in both directions with the official app on Android and iPhone, also with a file of 2 GB, while memory stays the same.

## Milestone 9: flyouts

Everything that [FluentFlyout](https://fluentflyout.com/) does, built from scratch. Its code is under the GPL, so none of it is copied.

**Media**
- Cover, title, artist, play, pause, next and back. Seek, shuffle and repeat where the player allows it.
- "Up next" when the track changes. It goes away after a few seconds.
- Choose which apps count as players, and what to show if there are several.
- On KDE through MPRIS. Covers from the internet are off by default, because the main program has no network.

**Volume**
- The volume of the system and of each app, mute, and the choice of the output.
- Plasma shows its own volume popup, and turning that off also hides its others. So this flyout is optional.

**Lock keys**
- A short notice for Caps Lock, Num Lock and Scroll Lock.

**For all of them**
- Layouts, the place on the screen, how long they stay, and the color of the cover as an accent.
- They never take the focus.

**Done when** it works with Spotify, Firefox, Chromium and VLC, and a player that crashes leaves nothing behind.

## Milestone 10: the panel widget

- A widget for the Plasma panel: the track with its controls, and if wanted the network speed. Long titles can scroll, and it can hide while nothing plays.
- A visualizer that moves with the sound. It listens only while music plays and the widget is visible.
- A click opens the flyout, the shelf or the clipboard.

## Milestone 11: Windows

One interface for every system, made with Qt, in `ui/`. Each system only gets its own window placement, shortcut, copy detection and paste.

- First the clipboard on a real computer: how fast it opens, the look of the glass, several screens with different scaling, and pasting into Office, browsers and terminals. Vstack opens in about 45 ms in the tests on GitHub.
- Check that typing never gets slower because of Win+V, which needs to see every key.
- Update it on a real computer: so far that was only tried with Wine.
- An installer, and a signature so that Windows doesn't warn.
- Starting Vstack again while it runs should open the popup.
- Then the modules, in the same order as on KDE. Media comes from the media controls of Windows.
- The widget in the taskbar comes last. Windows has no official way for that, and updates may break it.

## Milestone 12: macOS

- First the clipboard on a real Mac. It pastes in the tests on GitHub. The shortcut is Control+Command+V, because Command+V pastes there.
- Try an update there: macOS may not let one app replace another without asking.
- A signature, which needs a paid Apple developer account.
- Then the shelf, LocalSend and network speed, with an icon in the menu bar.
- Media comes last. Since macOS 15.4 apps can't ask what is playing without a way around it, and that may stop working.

## Later

**Search text inside screenshots**
- Find an image by the words in it, in Arabic or English.
- Runs on this computer only, in the background, never while the popup opens.
- Needs a text recognition program such as Tesseract, so it is optional and off by default.
- First step: measure accuracy, speed and memory on real screenshots, then decide whether to build it.

## Clipboard

What the module can do, and what is left. It is the same on every system; what can't be is in the table "What differs" of the [guide](docs/guide.md#what-differs).

**Still to do**
- Skip blank lines in the preview, and label copies that contain only spaces. Pasting stays exact.
- Try input methods such as Chinese in the search field.
- The shortcut in keyboard layouts where the V key gives neither V nor ر, which is what Arabic gives.
- Test in a real session, and paste into browsers, VS Code, Files and LibreOffice.
- Test with a screen reader.
- The first open after start sometimes takes more than 16 ms. Measure it in a real session and fix it if it happens there.

**GNOME, when there is time**
- Notice when another extension uses Super+V too, and say so.
- A `.deb` package for Ubuntu.
- GNOME 50 and 51 lose the end of a large copy that a program hands over in parts, so Vstack hands it over whole. Report that to GNOME.

### Privacy and limits

**Pause capture** (done)
- Pause for 10 minutes, or until turned back on. The popup shows when capture is paused.
- Copies made while paused are never saved, not even after resuming.

**Excluded apps** (done)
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

### Search, undo and pasting in order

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

### Images, files and full view

**Images** (done)
- Saved and pasted byte for byte, never resized or recompressed.
- Each is a file beside the database. The full image is loaded only when pasting or viewing.

**Files** (done)
- Pasted with their exact name, type and path. Vstack stores where the file is, not its contents.
- A file that was moved or deleted is marked.
- A cut file is pasted from history as a copy, never moved.

**View the full copy**
- A key opens the selected copy in full: long text with scrolling, or a large image.
- Esc goes back to the list. Enter pastes.
- Opening the popup must not get slower because of it.

**Edit before pasting** (done)
- Text can be edited in the full view. The edit is saved as a new copy, so the original stays exact.

**Filter by type** (done, as tabs)
- One key switches between all, text, links, images and files. It works together with search, which finds old links, images and files too.

**Small actions** (done)
- Open a link, show a color next to its code, and remove tracking codes from a web address.
- Show a link or text as a QR code, for a phone.
- Save an image as a file, or paste the path of one, for programs in a terminal.
- All of it works offline. Only opening a link starts another app.

**Size limit** (done)
- 50 MB per copy, instead of 100 KB.

**Less memory**
- On KDE and GNOME everything is drawn without the graphics card, and what is as large as the screen is given back a second after the popup closed. Vstack needs 54 MB instead of 207 MB then, or instead of 905 MB with a 4K screen, without the daemon and measured where the processor also does the work of a graphics card. Done.
- From the shortcut to the first picture of the popup it takes about 11 ms on KDE, after 17 ms before. The popup is drawn as soon as its place is known, without waiting for the screen, and the times in the list are updated while KDE looks for the mouse. Done.
- Windows and macOS still use the graphics card. Windows sends clicks through a window where that is see-through, if the program draws it.
- The daemon takes over formatted pasting from the separate helper process, which uses about 21 MB.

### The design

Tinted glass, one color per kind of copy, and a preview that drips out of the list like honey. GNOME has no blur for windows, so the extension draws it. This is the first of eight designs. The others have their own drawings in `ui/Look*.qml`, and share everything that happens on a click or a key.

**Done:** the list with its tabs, search, actions, and the preview for text, code, links, colors, images and files.

**Timeline** (done)
- Scroll back through the history by day, with a heading for each day.
- Each copy shows the icon of the app it came from, where the system tells which app that is. Otherwise it keeps the icon of its kind. Done.
- The KDE version already saves the app's name and the time of each copy. Copies from before that have no app.

**Copy feedback**
- A tiny droplet beside the pointer when a copy is saved. Nothing appears for copies that are skipped, such as passwords, or while paused. Done.
- It never takes the focus or a click, and it doesn't move if animations are turned off in the system.
- On KDE a small KWin script tells where the pointer is. On Wayland an app only learns that while its own window is under it, so other systems need their own way.

### What the systems share

Qt was the only one of the toolkits tried on KDE that opened in under 50 ms on every screen setup and got every step of typing Arabic right. The others were iced, GPUI, Slint, GTK, a web view and Electron.

What the systems share is tested on Linux, Windows and macOS. Apart from `crates/app`, it has no window system, Qt or D-Bus in it:

- `crates/core`: the history file and its search.
- `crates/service`: limits, passwords that expire, and removals that can be undone.
- `crates/app`: what the popup and the settings do, on KDE, Windows and macOS. This one needs Qt.
- `crates/logic`: the list, tabs, links, paste order, QR codes, and changes that wait for the service.

## Decided against

- Quick paste with Ctrl+1 to 9
- Syncing between devices in the background: Vstack only sends something when you ask it to
- AI features
- Notes, a calendar, tasks and a camera mirror: they don't move things between apps or devices
- Tags and scripting: pins, tabs for each kind and good search cover most of it
