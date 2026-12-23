#!/bin/bash
# Tries the installed KDE version in a hidden KWin on Wayland, with its own settings and history:
#     cargo build -p vstack-kde --example press && tests/kde/run.sh target/debug/examples/press
# Needs kwin, kwrite and wl-clipboard. Not as root.
set -u
if [ -z "${VSTACK_TEST_HOME:-}" ]; then
    press=$(realpath "$1")
    VSTACK_TEST_HOME=$(mktemp -d)
    trap 'rm -rf "$VSTACK_TEST_HOME"' EXIT
    mkdir -m 700 "$VSTACK_TEST_HOME/run"
    env -u WAYLAND_DISPLAY -u DISPLAY -u XDG_CONFIG_HOME -u XDG_DATA_HOME -u XDG_STATE_HOME -u XDG_CACHE_HOME \
        VSTACK_TEST_HOME="$VSTACK_TEST_HOME" HOME="$VSTACK_TEST_HOME" XDG_RUNTIME_DIR="$VSTACK_TEST_HOME/run" \
        XDG_CURRENT_DESKTOP=KDE XDG_SESSION_TYPE=wayland LANG=C.UTF-8 \
        timeout 100 dbus-run-session -- bash "$(realpath "$0")" "$press"
    exit
fi

press=$1
note=$HOME/note.txt
open='key 125+42+47' # Meta+Shift+V, by position
failed=0
mkdir -p ~/.config ~/.local/share/applications
printf '[Layout]\nUse=true\nLayoutList=us,ara\n' > ~/.config/kxkbrc
printf '[Desktop Entry]\nType=Application\nName=press\nExec=%s\nX-KDE-Wayland-Interfaces=org_kde_kwin_fake_input\n' \
    "$press" > ~/.local/share/applications/press.desktop

kwin_wayland --version
kwin_wayland --virtual --width 1280 --height 720 --no-lockscreen --socket vstack-test > ~/kwin.log 2>&1 &
for _ in $(seq 100); do [ -S "$XDG_RUNTIME_DIR/vstack-test" ] && break; sleep 0.1; done
export WAYLAND_DISPLAY=vstack-test QT_QPA_PLATFORM=wayland
sleep 2
VSTACK_DEBUG=1 vstack-kde 2> ~/vstack.log &
echo start > "$note"
kwrite "$note" > ~/kwrite.log 2>&1 &
sleep 4

check() { # name, expected text
    "$press" key 29+31 wait 500 # Ctrl+S
    local text; text=$(tail -n +2 "$note")
    if [ "$text" = "$2" ]; then echo "PASS $1"; else echo "FAIL $1: expected '$2', got '$text'"; failed=1; fi
}
press() { "$press" "$@" || failed=1; }

for text in one two three; do printf $text | wl-copy; sleep 0.4; done
printf secret | wl-copy --type x-kde-passwordManagerHint; sleep 0.3
press move 640,360 click wait 300 $open wait 500 key 28 wait 500
check 'Enter pastes the latest copy, not a password' three
press $open wait 400 key 108 wait 100 key 28 wait 500
check 'Down and Enter paste an older copy' threetwo
press $open wait 400 key 1 wait 300 key 45 wait 200
check 'Esc closes without pasting' threetwox
press $open wait 400 move 5,5 click wait 300 move 640,360 wait 100 key 21 wait 200
check 'a click outside closes without pasting' threetwoxy
press $open wait 400 key 108 wait 100 down 28 wait 2000 up 28 wait 500
check 'a held Enter pastes once' threetwoxythree
dbus-send --session --print-reply --dest=org.kde.keyboard /Layouts org.kde.KeyboardLayouts.setLayout uint32:1 > /dev/null
sleep 0.3
press $open wait 400 key 108 wait 100 key 28 wait 500
check 'works while the Arabic layout is active' threetwoxythreetwo

if [ $failed = 1 ]; then tail -n 30 ~/vstack.log ~/kwin.log ~/kwrite.log | grep -v XKB-; fi
exit $failed
