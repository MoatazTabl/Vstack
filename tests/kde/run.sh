#!/bin/bash
# Tries the installed KDE version in a hidden KWin on Wayland, with its own settings and history:
#     cargo build -p vstack-kde --example press && tests/kde/run.sh target/debug/examples/press
# Needs kwin, kwrite, wl-clipboard and busctl. Not as root.
set -u
if [ -z "${VSTACK_TEST_HOME:-}" ]; then
    press=$(realpath "$1")
    VSTACK_TEST_HOME=$(mktemp -d)
    trap 'rm -rf "$VSTACK_TEST_HOME"' EXIT
    mkdir -m 700 "$VSTACK_TEST_HOME/run"
    env -u WAYLAND_DISPLAY -u DISPLAY -u XDG_CONFIG_HOME -u XDG_DATA_HOME -u XDG_STATE_HOME -u XDG_CACHE_HOME \
        VSTACK_TEST_HOME="$VSTACK_TEST_HOME" HOME="$VSTACK_TEST_HOME" XDG_RUNTIME_DIR="$VSTACK_TEST_HOME/run" \
        XDG_CURRENT_DESKTOP=KDE XDG_SESSION_TYPE=wayland LANG=C.UTF-8 \
        timeout 170 dbus-run-session -- bash "$(realpath "$0")" "$press"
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
# More than the popup keeps in memory. The oldest one can only be found by the daemon.
seed() {
    busctl --user call io.github.MoatazTabl.Vstack /io/github/MoatazTabl/Vstack io.github.MoatazTabl.Vstack1 \
        Add 'ssba(say)' "$1" "$2" false 1 'text/plain;charset=utf-8' ${#2} $(printf %s "$2" | od -An -tu1) > /dev/null
}
seed oldest zebra
seed pin 'old pin'
busctl --user call io.github.MoatazTabl.Vstack /io/github/MoatazTabl/Vstack io.github.MoatazTabl.Vstack1 \
    SetPinned sb pin true > /dev/null
for n in $(seq 205); do seed "filler$n" "filler$n"; done
# Plasma puts its latest copy back at login. It may have been removed from the history, so it isn't saved.
printf restored | wl-copy
VSTACK_DEBUG=1 vstack-kde 2> ~/vstack.log &
kde=$!
echo start > "$note"
kwrite "$note" > ~/kwrite.log 2>&1 &
sleep 4

check() { # name, expected text
    "$press" key 29+31 wait 500 # Ctrl+S
    local text; text=$(tail -n +2 "$note")
    if [ "$text" = "$2" ]; then echo "PASS $1"; else echo "FAIL $1: expected '$2', got '$text'"; failed=1; fi
}
vstack() { # method, signature and values
    busctl --user call io.github.MoatazTabl.Vstack /io/github/MoatazTabl/Vstack io.github.MoatazTabl.Vstack1 "$@"
}
expect() { # name, pattern, text
    if [[ "$3" == $2 ]]; then echo "PASS $1"; else echo "FAIL $1: got '$3'"; failed=1; fi
}
press() { "$press" "$@" || failed=1; }

for text in one two three; do printf $text | wl-copy; sleep 0.4; done
printf secret | wl-copy --type x-kde-passwordManagerHint; sleep 0.3
press move 640,360 click wait 300 $open wait 500 key 28 wait 500
check 'Enter pastes the latest copy, not a password' three
expect 'what Plasma put back at login is not saved' 'a(ssbas) 0' "$(vstack Search su restored 9)"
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

dbus-send --session --print-reply --dest=org.kde.keyboard /Layouts org.kde.KeyboardLayouts.setLayout uint32:0 > /dev/null
press wait 300 key 29+30 key 28 wait 200 # start again on an empty second line
# The list is now: two three one filler205 ...
press $open wait 400 key 24 key 49 key 18 wait 400 key 28 wait 500
check 'typing "one" finds it' one
press $open wait 400 key 44 key 18 key 48 key 19 key 19 wait 100 key 14 wait 500 key 28 wait 700
check 'finds a copy older than the latest 200, after a correction' onezebra
press $open wait 400 key 111 wait 300 key 28 wait 500
check 'Delete removes the latest copy' onezebraone
press $open wait 400 key 44 key 18 key 48 key 19 wait 500 key 28 wait 500 key 1 wait 200
check 'a removed copy is not found again' onezebraone
press $open wait 400 key 107 wait 200 key 28 wait 500
check 'a pinned copy older than the latest 200 is listed' 'onezebraoneold pin'
# The popup is at 648,282 and the button "Clear all" is at its top right.
press $open wait 400 key 108 key 108 key 108 wait 100 key 29+25 wait 200 move 960,302 wait 100 click wait 700 key 28 wait 500
check 'Clear all keeps the pinned copy' 'onezebraoneold pinthree'
count=$(busctl --user call io.github.MoatazTabl.Vstack /io/github/MoatazTabl/Vstack io.github.MoatazTabl.Vstack1 \
    Search su e 50 | cut -d' ' -f2)
[ "$count" = 1 ] && echo 'PASS the saved history was cleared too' || { echo "FAIL $count copies are left"; failed=1; }

history=~/.local/share/vstack/history.db
login() { # start again, like after a logout
    VSTACK_DEBUG=1 vstack-kde 2>> ~/vstack.log &
    kde=$!
    sleep 1.5
    printf 'put back' | wl-copy; sleep 0.3 # the first copy may be Plasma's
}
press $open wait 400 key 29+42+25 wait 200 key 1 wait 200 # Ctrl+Shift+P
printf 'hidden one' | wl-copy; sleep 0.5
kill $kde; wait $kde 2> /dev/null; login
printf 'hidden two' | wl-copy; sleep 0.5
press $open wait 400 key 29+42+25 wait 200 key 1 wait 200
printf visible | wl-copy; sleep 0.5
expect 'copies made while paused are not saved, not after a restart either' 'a(ssbas) 0' "$(vstack Search su hidden 9)"
expect 'copies are saved again after resuming' 'a(ssbas) 1 *' "$(vstack Search su visible 9)"
kill $kde; wait $kde 2> /dev/null
echo $(($(date +%s) + 5)) > ~/.local/state/vstack/paused
login
printf 'hidden three' | wl-copy; sleep 5
printf 'pause over' | wl-copy; sleep 0.5
expect 'a pause ends by itself' 'a(ssbas) 0 a(ssbas) 1 *' "$(vstack Search su hidden 9) $(vstack Search su 'pause over' 9)"
rm ~/.local/state/vstack/paused

# Let every request to the daemon fail as if it was gone, then remove a copy and log out.
printf unwanted | wl-copy; sleep 0.6
daemon=$(busctl --user status io.github.MoatazTabl.Vstack | sed -n 's/^PID=//p')
kill -STOP "$daemon"
press $open wait 400 key 111 wait 300 key 1 wait 200
kill -9 $kde; wait $kde 2> /dev/null
expect 'a removal waits on disk, without contents' '[[]{"type":"remove","id":"*"}]' "$(cat ~/.local/state/vstack/pending.json)"
kill -9 "$daemon"; sleep 0.3
VSTACK_DEBUG=1 vstack-kde 2>> ~/vstack.log &
kde=$!
sleep 2
expect 'it is done after the next login' 'a(ssbas) 0' "$(vstack Search su unwanted 9)"
expect 'and nothing is left waiting' '' "$(ls ~/.local/state/vstack)"

# Damage the file behind the daemon's back. The latest copies must end up in the new one.
printf before | wl-copy; sleep 0.6
printf 'this is no database, not at all' | dd of="$history" conv=notrunc status=none
rm -f "$history-wal" "$history-shm"
kill -9 "$(busctl --user status io.github.MoatazTabl.Vstack | sed -n 's/^PID=//p')"; sleep 0.3
printf after | wl-copy; sleep 1.5
expect 'a damaged file is kept' "$history" "$(ls ~/.local/share/vstack/history-damaged-1.db | sed 's/-damaged-1//')"
expect 'the new file has the older copies too' 'a(ssba(say)) [3-9]*after*before*three*true*' "$(vstack Recent uu 0 9)"

if [ $failed = 1 ]; then tail -n 30 ~/vstack.log ~/kwin.log ~/kwrite.log | grep -v XKB-; fi
exit $failed
