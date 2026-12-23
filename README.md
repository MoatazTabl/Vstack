# Vstack

Clipboard history in a compact popup beside the mouse pointer. Built first for GNOME Shell 50 on Wayland.

**Status: milestone 1.** The popup works with 10 sample cards. It does not read the clipboard or paste yet.

## Try it safely

This opens a separate GNOME Shell window with its own settings, so it can't change your session:

```sh
sudo apt install mutter-dev-bin
dev/devkit.sh
```

Press Super+Shift+V inside that window.

| Key | Action |
|---|---|
| Super+Shift+V | Open or close |
| Up, Down, mouse wheel | Move through the list |
| Enter or click | Choose a card (only closes the popup for now) |
| Ctrl+P | Pin |
| Delete | Remove |
| Esc or click outside | Close |

## Test

```sh
gjs -m tests/position.test.js   # popup placement
tests/e2e/run.sh [folder]       # real shell, no window; saves screenshots and logs
```

The second command runs headless GNOME Shells with throwaway settings. It checks all screen corners on two monitors, 150% scaling, keyboard, mouse and latency.

Vstack logs each open as `Vstack: first paint … ms`, measured from the hotkey handler to the first paint.
