# Vstack

Clipboard history in a compact popup beside the mouse pointer. Built first for GNOME Shell 50 on Wayland.

**Status: milestone 2.** Copies text, formatted text (HTML, RTF), and pastes it back exactly, with or without formatting. Images and files come in milestone 4.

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
| Enter or click | Paste with formatting |
| Shift+Enter or Shift+click | Paste as plain text |
| Any letter | Search |
| Ctrl+P | Pin |
| Delete | Remove |
| Esc or click outside | Close |

## Known limits

- History is kept in memory only: it is lost when you log out or **lock the screen**. Milestone 3 stores it.
- Keeps the latest 200 copies. A copy over 100 KB is not saved, and you get a notice.
- Passwords are skipped only if the app marks them (`x-kde-passwordManagerHint`). Others are saved like any text.
- Formatted pastes need Xwayland and a small helper process, started with the first formatted copy. Without it, Vstack pastes plain text.
- VS Code's built-in terminal can't be told apart from its editor.
- App-private formats are not saved, so spreadsheet formulas may paste as values. Copies with RTF only are skipped.

## Test

```sh
gjs -m tests/position.test.js   # popup placement
gjs -m tests/history.test.js    # history rules
tests/e2e/run.sh [folder]       # real shell, no window; saves screenshots and logs
```

The second command runs headless GNOME Shells with throwaway settings. It checks all screen corners on two monitors, 150% scaling, keyboard, mouse, search, latency, and real copying and pasting with US and Arabic layouts into a GTK app, Ptyxis and GNOME Terminal.

Vstack logs each open as `Vstack: first paint … ms`, measured from the hotkey handler to the first paint.
