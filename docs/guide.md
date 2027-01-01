# Guide

Everything about using Vstack. What is saved and how it is protected is in [Privacy](privacy.md).

[KDE Plasma](#kde-plasma) · [GNOME](#gnome) · [Windows and macOS](#windows-and-macos-early-versions) · [What differs](#what-differs) · [Keys](#keys) · [Search](#search) · [Known limits](#known-limits)

## Packages

Download from the [latest release](https://github.com/MoatazTabl/Vstack/releases/latest). Before the first release, use the artifacts from a successful [CI run](https://github.com/MoatazTabl/Vstack/actions). Unpack the outer artifact ZIP first. The Ubuntu packages are in `Vstack-ubuntu`, Windows in `Vstack-windows`, and macOS in `Vstack-mac`.

### Ubuntu 26.04

Use Wayland on amd64. Download the `.deb` starting with `vstack-` for GNOME 50 or `vstack-kde-` for Plasma 6.4 or later. In Downloads, run `sudo apt install ./filename.deb` with the exact filename. Log out and back in. On GNOME, open Toolbelt and select **Enable extension**. For removal use `sudo apt remove vstack` or `sudo apt remove vstack-kde`. Your history and settings stay in your account.

If you previously installed a private copy under `~/.local`, its user services and GNOME extension take precedence. Stop that copy and move its service files and extension aside before switching to the package.

### Arch Linux and CachyOS

For releases, add the following to the end of `/etc/pacman.conf` and use the package for your desktop. The repository uses HTTPS and the release checksums. Pacman accepts unsigned packages from this repository.

```ini
[vstack]
SigLevel = Optional TrustAll
Server = https://github.com/MoatazTabl/Vstack/releases/latest/download
```

Run `sudo pacman -Syu vstack` for GNOME or `sudo pacman -Syu vstack-kde` for Plasma. The source build instructions below also work before a release.

## KDE Plasma

CachyOS installs KDE Plasma unless you chose another desktop. You need Plasma 6.4 or newer on Wayland: `echo $XDG_SESSION_TYPE` must say `wayland`.

```sh
sudo pacman -S --needed base-devel git
git clone https://github.com/MoatazTabl/Vstack.git
cd Vstack/packaging/arch-kde
makepkg -si
```

Log out and back in, then press Meta+V. That key opened KDE's own clipboard history before; Vstack takes it over once, when it first starts. You can pick other keys in Vstack's settings, which tell you if something else uses them already.

- **Works:** everything in the table of keys below, "Clear all", several screens, scaling, Arabic and English keyboards. The glass is see-through from Plasma 6.7 on, if the blur effect is on, and solid before that.
- **Images and files:** Vstack keeps the original bytes when the clipboard supplies a supported image format. Windows and macOS also offer a bitmap for apps that need one. Of copied files, Vstack only keeps where they are, and tells you if one was moved or deleted. Pasting them always copies, also if they were cut.
- **Images as files:** the actions of an image (Tab) save it in your Pictures folder, or paste the path of a file with it, which is handy for programs in a terminal. The temporary file goes away when you delete the copy or when the session ends. Pictures you save stay in your Pictures folder.
- **Show in file manager:** select a file or image and press Ctrl+O (Command+O on macOS), choose the action under Tab, or click **Show in folder** in the preview. Vstack selects the original files that still exist. For a screenshot or other image copied as pixels, it selects the same temporary file used by **Paste as file path**.
- **Tabs:** text (with colors), code, links, images, files and pinned copies. Vstack guesses the kind from the text, so it is sometimes wrong. That never changes what is pasted.
- **Older copies:** scroll down to go back through the whole history. Each day before today has a heading.
- **QR code:** "Show QR code" in the actions (Tab) lets a phone scan a link or a text of up to about 1,000 letters, or half of that in Arabic. Short ones have the logo in the middle. It is made on your computer, so it needs no network. Passwords and keys don't have it.
- **Links:** open one in your browser from its actions, or paste it without the tracking codes that Vstack knows, such as `utm_source`. The saved copy stays as it was.
- **Modules:** the settings have a page to turn the clipboard off. Nothing is saved then, and the shortcut is free for other programs. The history stays, but passwords and keys that aren't pinned are deleted at once.
- **Network:** a page in Toolbelt shows how fast the network is used now, and how much each app and the whole computer used today and in the last 7, 30 or 90 days. Click a day or an app in the graph to see only that. "Test speed" measures latency, also while the line is busy, download and upload. "Warnings and more" tells you when the computer or an app used more than you want, or when a new app uses the network, and saves everything as a CSV file. This module is off at first.
- **System:** another page shows what the processor, memory, disks, graphics cards and battery do. Click one for details. Below are your apps with their processor, memory, disk and network use, or every program, also as a tree. The Port column in Apps and Programs shows local ports that the system reports. It refreshes while the page is visible and the list is running. Select a row to see live processor and memory trends, the command line and executable, its parent chain, and available process actions. The module is off at first.
- **System:** drop a local file or folder anywhere on the page to see which programs use it. For a port, type its number or `port:8001` in the search field and press Enter or click the port button. The list shows TCP listeners, established connections at either end of the port, and local UDP endpoints. The Port column lists the numbers on each program's matching sockets. Select a program for its details and actions. Click Refresh to check again or Back to return to your list. Permissions can hide programs. On Windows, folder searches check files inside the folder, up to 2,048 paths. A program holding only the directory open may be missed.
- **System → process inspector:** choose **Actions → Quit this process** to stop the selected PID. To stop a supervisor and its workers, open **Tree**, select the supervisor from the parent chain, then choose **Review quit tree**. The list shows each process in scope. Vstack checks that the reviewed tree still matches before sending quit requests. On Windows the graceful quit uses the system request, which can fail for processes without a window.
- **System → Manage:** Startup apps and Services show the entries the OS makes available. Actions name the entry before applying the change. Linux uses XDG autostart and systemd, macOS uses user LaunchAgents and launchd, and Windows reads startup entries and Windows services. Windows startup controls apply to shortcuts in the current user's Startup folder. Changing protected services requires the OS to authorize the action.
- **System → Manage → Resource history:** turn on recording to keep the top programs by processor, memory and disk use, and app traffic when Network can measure it. It samples once a minute, retains three days locally, and can run while the window is closed. Stop recording or delete the saved history from the same page.
- **Shelf:** turn on this module for a small window that stays at the side of the screen. Drop files, folders, text or links on it, go where they belong, and drag them out again, one at a time, some, or all together. "Put on the shelf" in the actions of a copy (Tab) adds it.
  - **Open it** with "Open shelf" in the menu of the icon or in Toolbelt, with Meta+Shift+X (Control+Command+X on macOS), or by resting a drag at the right edge of the screen. The last two have switches on the shelf's page in Toolbelt. On GNOME the shortcut needs the clipboard to be on.
  - **It tidies itself:** what another app took from the shelf leaves it, and the empty shelf closes. Pinned things stay. Undo at the top brings the others back, also after you open the shelf again, until Vstack ends. If you want everything to stay, turn off "Take off what was dragged out" on the shelf's page in Toolbelt. An image that only the shelf has is kept for a week after it was dragged out, because the app may still use it.
  - **Stacks:** files that you drop together stay together and are dragged as one. Click a stack to see its files and take out only some of them. "Split" shows them one by one again.
  - **Choose some:** rest the mouse on an item and click the circle in its corner. Then click others to choose them too. Drag one of them and all of them go with the mouse, with their number beside them. Or zip them or take them off together.
  - **Several shelves:** "+" makes another, up to nine. "−" removes the shown one, which can be undone.
  - **On each item:** pin it (pinned ones come first and stay when the shelf is cleared), copy it back to the clipboard, open a file or link, or take it off. Rest the mouse on a button to read what it does. Click an item to look at it: pictures and text are shown, and a file can be opened, zipped, halved in size or saved as PNG or JPEG. "Zip all" packs all files together. What is made this way is new and the original stays as it was.
  - **Moving:** dragging out copies. Pick "Move" at the bottom and dragging files moves them instead. What was moved always leaves the shelf, also if it was pinned. Vstack itself never deletes a file of yours.
  - **Pictures from web pages:** drag one onto the shelf and it is kept as a file, if the browser hands over the picture itself, as Chrome does. Otherwise its address is kept. Nothing is downloaded.
- **Share:** turn on this module to send to phones and computers with the free [LocalSend](https://localsend.org) app, and to receive from them. Both have to be in the same network.
  - **Send:** open LocalSend on the other device. Pick "Send to a device" in the actions of a copy (Tab) or on the shelf, and click the device in the window that opens. Enter picks the one that got something last. The window closes once it is sent, and you can click several devices before that. On the page "Share" in Toolbelt, drop files or text on a device, or click it to choose files. If a device wants a PIN, Vstack asks for it. A password needs one more click.
  - **Receive:** others can send to you as soon as Share is on, also after a restart. Choose "Off" or "10 minutes" on the page if you don't want that. The other device finds this computer under the name on the page, which you can change. A card in the corner of the screen asks you to accept or decline each transfer, without taking the keyboard. Files go into Downloads and on the shelf, if that is on. "Change" on the page picks another folder for all of them, and the folder button on the card picks one for that transfer only. If the folder is missing, such as on a disk that is unplugged, they go into Downloads and the card says so. A text goes on the clipboard.
  - **With a firewall,** as on CachyOS, others can only reach you once it lets them in. With ufw: `sudo ufw allow 53317`. With firewalld: `sudo firewall-cmd --permanent --add-port=53317/tcp --add-port=53317/udp && sudo firewall-cmd --reload`. Sending works without that.
  - **If the LocalSend app runs on this computer too,** it has the port that others look for, so some of them may not find Vstack. The page says so.
  - Networks for guests often keep devices apart. Then they can't find each other.
- **Devices:** turn on this module in Toolbelt to see what is connected.
  - **Plugged in** lists USB and connected Bluetooth devices with their port, speed and the hub in between. **Inside the computer** holds the rest.
  - **Needs attention** lists what runs below its speed, such as a USB 3 device in a slow port, a screen below its refresh rate or a cable that only gives 100 Mbps, and drives or drivers with a problem. The buttons at the top count these.
  - Select a device for its details, to look it up online, or to give it a name. Only the model and the numbers of vendor and device are searched for, never a serial number.
  - **Diagnosis** (Linux): select a USB device to see what it can do, what the port, the hubs on the way and the controller can do, what it runs at, and which of them limits it. Also how much power it asks for, how it moves data, and how often it was reset or failed since it was plugged in.
  - **Speed test** of an external drive: writes a temporary file past the computer's own cache, reads it back and deletes it. It shows where writing slows down because the drive's cache is full, and whether the drive or USB is the limit. The full test writes up to 32 GB, which also wears flash memory by that much. Keep the page open, as closing it stops the test.
  - **Eject**, beside an external drive, writes what is left, unmounts it and switches it off. Wait for the notice before you pull it out. A drive the system runs from, or with an unlocked volume still open, is refused.
  - **Free ports and slots** lists empty USB, PCIe, SATA and memory places. **Recent** shows what came and went in the last 30 days. It only sees that while the page is open, unless **Watch while Vstack runs** is on. Then Vstack also notifies about dropouts and new problems.
  - The page notices within about a second that something was plugged in or out. F5 looks again. Search also understands `is:slow`, `is:issue`, `bus:usb` and `speed:<5g`. Export saves a JSON, CSV or Markdown report in Downloads.
  - **What a system can't tell:** Linux shows the most. Windows doesn't show free ports, Wi-Fi details, Bluetooth battery or the fastest refresh rate of screens, and its list takes a few seconds after a change. macOS also shows no ports.
- **Network and System together:** with both modules on, click an active app in Network → Now to follow it in System. Hover over the live graph for download and upload speeds at that point. On Linux the heading shows whether per-app counts cover TCP alone or include UDP.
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

## GNOME

Check that you use GNOME with `gnome-shell --version`.

```sh
sudo pacman -S --needed base-devel git
git clone https://github.com/MoatazTabl/Vstack.git
cd Vstack/packaging/arch
makepkg -si
```

Log out and back in, open **Toolbelt**, and select **Enable extension** on the Vstack page.

Then press Super+V. Everything in the list for KDE above works here too, with the same popup, preview, tabs, actions and settings.

- **The extension is needed:** GNOME lets no other program see what you copy, open a window beside the pointer, or press the paste keys. It only does that. The rest is the program `vstack-gnome`, which starts at login. If the extension is off, a notice tells you.
- **Icon:** it is in the top bar. A click opens its menu, with "Open Vstack", "Open Toolbelt", pause, "Clear all" and the settings.
- **Coming from an older Vstack:** your history, shortcut, theme and colors stay. The page for the extension in GNOME's Extensions app is gone; its switches are in Vstack's settings.
- **Update:** `git pull`, then `makepkg -si` again, and log out and back in.
- **Remove:** `sudo pacman -R vstack`. Your history stays in `~/.local/share/vstack`, so delete that folder too if you don't want it.
- **New GNOME version:** CachyOS gets new GNOME versions early. pacman won't update to GNOME 52 while this Vstack is installed, because it hasn't been tested there. Update Vstack first, or remove it.
- **Shortcut does nothing:** another extension may use Super+V too. GNOME's own message list also did. Vstack leaves it Super+M, and gives Super+V back when you turn Vstack off. You can pick other keys in Vstack's settings, which name what uses them already.

## Windows and macOS (early versions)

Both show the same popup, list, search and settings as on KDE. See [Packages](#packages) for downloads.

- **Windows 10 or 11:** run the Setup executable. It installs for your account, adds a Start menu shortcut and offers startup at login. To remove it, quit Vstack and use Installed apps. For portable use, unpack the Windows ZIP and start `Vstack.exe`. Then press Win+V. That key opened the clipboard history of Windows before; Vstack takes it over, and you can pick other keys in its settings.
- **macOS 13 or newer:** open the `.dmg`, move Toolbelt to your Applications, and open it. Then press Control+Command+V. macOS asks once whether Vstack may control the computer (Accessibility), which it needs to paste for you. Without it, the copy waits on the clipboard for Command+V.
- **The first warning:** unsigned test builds may trigger a warning. On Windows choose "More info", then "Run anyway". On macOS open System Settings, Privacy & Security, and choose "Open anyway".
- **Start by itself:** choose "Open at login" in the menu of the icon, in the tray or the menu bar.
- **Updates:** once a day Vstack asks GitHub for a new version, downloads it, and tells you when it is ready. It is installed when Vstack starts again, or at once with "Restart to update" in the menu of the icon. In the settings you can choose "Only tell me" or "Off". Vstack only takes versions that are signed with its own key. If a new one can't start on Windows, the old one comes back. macOS may ask for the Accessibility permission again after an update.
- **Your history** is in `%LOCALAPPDATA%\Vstack` on Windows, and in `~/Library/Application Support/Vstack` on macOS.
- **Windows:** Vstack can't paste into a program that runs as administrator. The copy waits on the clipboard then.

## What differs

| | KDE Plasma | GNOME | Windows | macOS |
|---|---|---|---|---|
| Glass | System blur from Plasma 6.7 | Extension blur | Blurred popup, solid settings and Toolbelt | System blur |
| Liquid glass | Bends a picture of the screen behind the popup | The extension bends the background live | Bends a picture of the screen behind the popup | Blur and shine without screen recording |
| Images | Original bytes | Original bytes | Original bytes when available, PNG for bitmaps | Original bytes when available, PNG for bitmaps |
| Temporary image paths | Deleted at logout | Deleted at logout | Deleted on exit or the next start after a crash | Deleted on exit or the next start after a crash |
| Excluding an app | Apps in the menu and open apps | Apps in the menu and open apps | Start menu shortcuts to programs and open apps | Apps in Applications folders and open apps |
| Icon | System tray | Top bar | System tray | Menu bar |
| Needs | Nothing else | The bundled extension enabled | Nothing else | Accessibility permission for automatic paste |
| New versions | With the system's updates | With the system's updates | Vstack checks for updates | Vstack checks for updates |

## Keys

| Key | Action |
|---|---|
| Super+V (Meta+V on KDE) | Open or close. Moves the popup if the mouse is somewhere else by now |
| Up, Down, mouse wheel | Move through the list |
| Enter or click | Paste with formatting |
| Shift+Enter or Shift+click | Paste as plain text |
| Any letter | Search. You can also move the cursor, select and correct what you typed |
| Right, Left | Open or close the preview, while the search is empty |
| Ctrl+Down, Ctrl+Up | Go to the next or previous day |
| Ctrl+O | Open a link in the browser or select copied files and photos in the file manager |
| Ctrl+comma | Open the settings |
| Tab | Actions, such as pasting code on one line |
| Ctrl+Tab | Next tab |
| Ctrl+E | Change the text before pasting it. Enter pastes, Shift+Enter starts a new line, Esc goes back. The changed text is saved as a copy of its own; the original stays |
| Ctrl+P | Pin |
| Ctrl+Shift+P | Pause for 10 minutes, or resume |
| Delete | Remove, while the cursor is at the end of the search |
| Ctrl+Z | Bring back what you removed in the last 10 seconds, also after "Clear all" |
| Ctrl+Shift+Delete | "Clear all" |
| Ctrl+Enter, or a click on its icon | Add the copy to the paste order, or take it out. Enter then starts: each Ctrl+V gives the next copy. On GNOME, Ctrl+Shift+V and Shift+Insert do too; pasting from a menu gives the same copy again. A bar at the top shows the next one, with the whole order under it for a few seconds after each paste |
| Esc or click outside | Close |

## Search

Search looks for each word you type, also inside longer words, in the full history. In a tab, it looks through everything that the tab shows, however old it is. It ignores case, Arabic spelling variants (أ/ا, ة/ه, ى/ي, tashkeel) and which digits you use (2026 or ٢٠٢٦). The best matches come first, and the newest first within each kind:

1. **Exact:** copies with everything you typed, first those that have it in one piece.
2. **The other keyboard layout,** US or Arabic: `lvpfh` finds "مرحبا".
3. **Apps and days:** `firefox invoice` finds copies from Firefox with "invoice" in them, and `firefox yesterday` in the Images tab finds the images from then. The days are `today`, `yesterday`, `monday` to `sunday`, and اليوم, امبارح, أمس and الأحد to السبت. A weekday is the last one, never today.
4. **Typos,** the fewest first: `userprofle` finds "getUserProfile". A word of three letters may only have two of them swapped: `gti` finds "git".
5. **First letters** of words that follow each other, if you type three to five: `gco` finds "git checkout".

The other layout, typos and first letters are only used if there are fewer than ten exact matches. They never find a copy that is hidden as a password.

The day of a copy is when you last copied **or pasted** it, the same as in the headings of the list. Copies from before Vstack remembered the app are not found by it.

## Known limits

- **History limits:** 5,000 copies, 15 days since a copy was last copied or pasted, and 500 MB on disk. The oldest unpinned copies are removed first, for good. Pinned ones never are. The latest 200 copies only go when they are too old. You can change the limits in the settings; lowering one deletes older copies after a minute. The choice is in `~/.local/share/vstack/limits`.
- The heading of a day, and its place in the list, come from when a copy was last copied or pasted.
- Copies made while the daemon is down are lost if you log out before it is back. Removals are not.
- If the daemon can't save a change, you get a notice, and it is tried again later. Other changes still go through, except after "Clear all": everything newer waits for it.
- If the history file is damaged, Vstack starts a new one with the copies that are still in the popup, and you get a notice. Older copies stay in the damaged file.
- Text over 64 KB can't be edited before pasting, put on the shelf or sent to a device.
- A copy over 50 MB is not saved, and you get a notice.
- Anything over 64 KB, and every image, is a file of its own in `~/.local/share/vstack/history.files`. It is passed on as an open file, so it never has to fit in the memory of Vstack. It is overwritten and deleted together with its copy. A large image also has a small picture for the list beside it, which is deleted with it, or as soon as the image is hidden.
- On GNOME, pasting anything but plain text needs Xwayland, which the package brings.
- A copy that has only HTML gets its text from that, without the exact look of tables and lists.
- VS Code's built-in terminal can't be told apart from its editor.
- App-private formats are not saved, so spreadsheet formulas may paste as values. Copies with RTF only are skipped.
