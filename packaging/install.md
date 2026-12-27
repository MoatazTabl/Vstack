
### Install

| System | Download | Then |
|---|---|---|
| **Windows 10 or 11** | `Vstack-@VERSION@-windows.zip` | Unpack it, start `Vstack.exe`, and press Win+V |
| **macOS 13 or newer** | `Vstack-@VERSION@.dmg` | Drag Vstack to your Applications, open it, and press Control+Command+V |
| **Arch Linux, CachyOS** | Nothing by hand, see below | Log out and back in, and press Meta+V |

Windows and macOS warn at the first start, because Vstack isn't signed by a developer that they know. On Windows choose "More info", then "Run anyway". On macOS open System Settings, Privacy & Security, and choose "Open anyway".

On Arch Linux and CachyOS, add this to the end of `/etc/pacman.conf`:

```ini
[vstack]
SigLevel = Optional TrustAll
Server = https://github.com/MoatazTabl/Vstack/releases/latest/download
```

Then run `sudo pacman -Syu vstack-kde` on KDE Plasma, or `sudo pacman -Syu vstack` on GNOME. On GNOME, log out and back in, run `gnome-extensions enable vstack@moataztabl.github.io` once, and press Super+V.

### Updates

On Windows and macOS, Vstack finds new versions by itself. On Linux they come with your system updates.
