<p align="center"><img src="assets/icons/vstack-1024.png" width="96" alt=""></p>
<h1 align="center">Vstack</h1>
<p align="center">Everything you copied, beside your mouse pointer.<br>For KDE Plasma, GNOME, Windows and macOS.</p>

![The popup with code, text, a link, an image and a color, and the preview of the code beside it](docs/media/preview.png)

Press the shortcut, pick a copy, and it is pasted into the app you came from. Text, code, links, colors, images and files each have their own look, preview and actions.

- **Fast and small.** On KDE the popup opens in about 11 ms, and Vstack needs under 60 MB while it is closed.
- **Search that forgives.** It finds typos, the wrong keyboard layout, Arabic with or without its marks, apps and days.
- **Edit, pin, undo, and paste in order.** Also as plain text, or links without their tracking codes.
- **Private.** The history stays on your computer. Passwords are hidden, and those from password managers are deleted after a minute or never saved. [What is saved, and how](docs/privacy.md)
- **English and Arabic,** in light and dark, with 11 color themes.

## Eight designs

Vstack, Liquid glass, Minimal, Retro, Terminal, Edgerunner, Paper and Bold. Each has its own windows, buttons and lists.

![The popup in all eight designs](docs/media/designs.png)

## Search and share

![Searching for "gti log" finds "git log"](docs/media/search.png)

![A link as a QR code, for a phone to scan](docs/media/qr-code.png)

## More than a clipboard

More pages, which are off until you want them: **Network** shows the speed and what each app used, **System** your processor, memory, disks and programs, and **Devices** what is plugged in. The **Shelf** holds files while you go where they belong, and **Share** sends to phones and computers with LocalSend.

![How much each app used the network in 30 days, with sample data](docs/media/network.png)

## Install

Choose your package on the [latest release](https://github.com/MoatazTabl/Vstack/releases/latest) page. For builds before the first release, see the [installation guide](docs/guide.md).

| System | Package |
|---|---|
| Ubuntu 26.04, Wayland | Install the GNOME or KDE `.deb` with `sudo apt install ./filename.deb` |
| Arch Linux or CachyOS, Wayland | Install [the pacman package](docs/guide.md#arch-linux-and-cachyos) for your desktop |
| Windows 10 or 11 | Run Setup, or unpack the portable ZIP and start `Vstack.exe` |
| macOS 13 or newer | Open the DMG and drag Toolbelt to Applications. Grant Accessibility access for pasting. |

On Linux, log out and back in. On GNOME, open **Toolbelt → Vstack → Enable extension**. The network counter for non-TCP traffic is [optional](docs/privacy.md).

| | KDE Plasma | GNOME | Windows | macOS |
|---|---|---|---|---|
| **Open Vstack** | Meta+V | Super+V | Win+V | Control+Command+V |

Then: arrow keys to choose, Enter to paste, Tab for actions, or just type to search. [All keys](docs/guide.md#keys)

## More

- [Guide](docs/guide.md): every feature, what differs between the systems, and known limits
- [Privacy](docs/privacy.md)
- [Developing](docs/developing.md): how it works, tests and releases
- [Roadmap](ROADMAP.md): what comes next
- [Changes](CHANGELOG.md)
