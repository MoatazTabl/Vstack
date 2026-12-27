
### Install

| System | Download | Then |
|---|---|---|
| **Windows 10 or 11** | `Vstack-@VERSION@-Setup.exe` | Run Setup, launch Vstack, and press Win+V. For portable use, unpack the Windows ZIP. |
| **macOS 13 or newer** | `Vstack-@VERSION@.dmg` | Drag Toolbelt to Applications, open it, grant Accessibility access, and press Control+Command+V |
| **Ubuntu 26.04, GNOME** | `vstack-@VERSION@-ubuntu-26.04-amd64.deb` | Install with apt, log back in, and choose Enable extension in Toolbelt. Press Super+V. |
| **Ubuntu 26.04, Plasma** | `vstack-kde-@VERSION@-ubuntu-26.04-amd64.deb` | Install with apt, log back in, and press Meta+V. |
| **Arch Linux, CachyOS** | Nothing by hand, see below | Log out and back in, and press Meta+V |

On Ubuntu, use Wayland and install the downloaded file with `sudo apt install ./filename.deb`, replacing the filename with the one above.

On Arch Linux and CachyOS, add this to the end of `/etc/pacman.conf`:

```ini
[vstack]
SigLevel = Optional TrustAll
Server = https://github.com/MoatazTabl/Vstack/releases/latest/download
```

Then run `sudo pacman -Syu vstack-kde` on KDE Plasma, or `sudo pacman -Syu vstack` on GNOME. On GNOME, log out and back in, choose Enable extension in Toolbelt, and press Super+V.

### Updates

On Windows and macOS, Vstack finds new versions by itself. On Arch and CachyOS use pacman. On Ubuntu install the newer .deb over the old one.
