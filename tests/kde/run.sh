#!/bin/bash
# Tries the installed KDE version in a hidden KWin on Wayland, with its own settings and history:
#     cargo build -p vstack-kde --example press && tests/kde/run.sh target/debug/examples/press
# With SCREENS=2 it only tries what is different with two screens, with PART=order only undo and
# pasting in order, with PART=images only images, files and long text, with PART=edit only changing a copy
# before it is pasted, and passwords and keys, and with PART=days only older copies, links, the menu in the
# system tray and the settings. That one also needs sqlite3 or python3. PART=start tries the first start, the
# shortcut, excluded apps, and with OLD=folder also an update while the daemon of another build is running.
# PART=modules turns the clipboard and the network off and on, in the window with all modules. With ONLINE=1 it also
# runs a speed test on the internet.
# PART=network looks at what was used in the last weeks, sets a warning, saves a table, and ends a program.
# PART=speed opens the popup 50 times, and tells how long its first frame takes from the shortcut on.
# PART=slow tries apps that answer slowly or not at all, and needs the example `slow` beside `press`.
# With BIN=target/debug it tries the programs in that folder instead of the installed ones.
# Needs kwin, kwrite, wl-clipboard and busctl. Not as root.
set -u
if [ -z "${VSTACK_TEST_HOME:-}" ]; then
    press=$(realpath "$1")
    VSTACK_TEST_HOME=$(mktemp -d)
    trap 'rm -rf "$VSTACK_TEST_HOME"' EXIT
    mkdir -m 700 "$VSTACK_TEST_HOME/run"
    if [ -n "${BIN:-}" ]; then
        BIN=$(realpath "$BIN") packaging=$(dirname "$(realpath "$0")")/../../packaging
        PATH=$BIN:$PATH
        mkdir -p "$VSTACK_TEST_HOME"/{.local/share/applications,run/dbus-1/services}
        sed "s|/usr/bin|$BIN|; /^SystemdService/d" "$packaging/io.github.MoatazTabl.Vstack.service" \
            > "$VSTACK_TEST_HOME/run/dbus-1/services/io.github.MoatazTabl.Vstack.service"
        sed "s|/usr/bin|$BIN|" "$packaging/io.github.MoatazTabl.Vstack.desktop" \
            > "$VSTACK_TEST_HOME/.local/share/applications/io.github.MoatazTabl.Vstack.desktop"
    fi
    env -u WAYLAND_DISPLAY -u DISPLAY -u XDG_CONFIG_HOME -u XDG_DATA_HOME -u XDG_STATE_HOME -u XDG_CACHE_HOME \
        VSTACK_TEST_HOME="$VSTACK_TEST_HOME" HOME="$VSTACK_TEST_HOME" XDG_RUNTIME_DIR="$VSTACK_TEST_HOME/run" \
        XDG_CURRENT_DESKTOP=KDE XDG_SESSION_TYPE=wayland LANG=C.UTF-8 KWIN_SCREENSHOT_NO_PERMISSION_CHECKS=1 \
        timeout 200 dbus-run-session -- bash "$(realpath "$0")" "$press"
    exit $?
fi

press=$1
note=$HOME/note.txt
trap 'kill $(jobs -p) 2> /dev/null' EXIT
open='key 125+47' # Meta+V, by position
failed=0
mkdir -p ~/.config ~/.local/share/applications ~/.local/state/vstack
[ "${PART:-}" = start ] || echo 1 > ~/.local/state/vstack/welcomed # the first start has a part of its own
printf '[Layout]\nUse=true\nLayoutList=us,ara\n' > ~/.config/kxkbrc
printf '[Desktop Entry]\nType=Application\nName=press\nExec=%s\nX-KDE-Wayland-Interfaces=org_kde_kwin_fake_input\n' \
    "$press" > ~/.local/share/applications/press.desktop

# As it was with an earlier version of Vstack: KDE's own clipboard history has Meta+V.
printf '[plasmashell]\nshow-on-mouse-pos=Meta+V\\tMeta+Y,Meta+V,Show Clipboard Items at Mouse Position\n
[vstack]\nopen=Meta+{\\tMeta+Shift+V,Meta+{\\tMeta+Shift+V,Open clipboard history\n' > ~/.config/kglobalshortcutsrc

kwin_wayland --version
kwin_wayland --virtual --width 1280 --height 720 --output-count "${SCREENS:-1}" --no-lockscreen --socket vstack-test > ~/kwin.log 2>&1 &
for _ in $(seq 100); do [ -S "$XDG_RUNTIME_DIR/vstack-test" ] && break; sleep 0.1; done
export WAYLAND_DISPLAY=vstack-test QT_QPA_PLATFORM=wayland
sleep 2
# More than the popup keeps in memory. The oldest one can only be found by the daemon.
seed() {
    busctl --user call io.github.MoatazTabl.Vstack /io/github/MoatazTabl/Vstack io.github.MoatazTabl.Vstack1 \
        Add 'ssba(say)' "$1" "$2" false 1 'text/plain;charset=utf-8' $(printf %s "$2" | wc -c) \
        $(printf %s "$2" | od -An -v -tu1) > /dev/null
}
seed oldest zebra
[ "${PART:-}" = days ] && seed older-link 'https://example.org/filler'
[ "${PART:-}" = days ] && seed link 'https://example.com/?utm_source=a&id=1'
[ "${PART:-}" = edit ] && seed arabic مرحبا
seed pin 'old pin'
busctl --user call io.github.MoatazTabl.Vstack /io/github/MoatazTabl/Vstack io.github.MoatazTabl.Vstack1 \
    SetPinned sb pin true > /dev/null
for n in $(seq 205); do seed "filler$n" "filler$n"; done
if [ "${PART:-}" = days ]; then
    busctl --user call io.github.MoatazTabl.Vstack /io/github/MoatazTabl/Vstack io.github.MoatazTabl.Vstack1 \
        SetLimits uuu 5000 0 500 # or the oldest ones would expire
    day=86400
    sql="UPDATE items SET used_at = used_at - CASE
        WHEN id IN ('oldest', 'older-link', 'link') THEN 400 * $day WHEN id = 'pin' THEN 5 * $day
        WHEN CAST(substr(id, 7) AS INTEGER) <= 100 THEN 3 * $day
        WHEN CAST(substr(id, 7) AS INTEGER) <= 150 THEN $day ELSE 0 END"
    file=~/.local/share/vstack/history.db
    if command -v sqlite3 > /dev/null; then
        sqlite3 "$file" "$sql"
    else
        python3 -c 'import sqlite3, sys; db = sqlite3.connect(sys.argv[1]); db.execute(sys.argv[2]); db.commit()' "$file" "$sql"
    fi
fi
# Plasma puts its latest copy back at login. It may have been removed from the history, so it isn't saved.
printf restored | wl-copy
accel() { # method, signature and values
    busctl --user call org.kde.kglobalaccel /kglobalaccel org.kde.KGlobalAccel "$@"
}
klipper=(4 plasmashell show-on-mouse-pos plasmashell 'Show Clipboard Items at Mouse Position')
accel doRegister as "${klipper[@]}" > /dev/null
accel setShortcutKeys 'asa(ai)u' "${klipper[@]}" 1 4 $((0x10000056)) 0 0 0 2 > /dev/null
klipper_before=$(accel shortcutKeys as "${klipper[@]}")
if [ "${PART:-}" = network ]; then # as if it had been on for some weeks
    mkdir -p ~/.config/vstack
    echo '{"modules": {"clipboard": true, "network": true, "system": true}}' > ~/.config/vstack/settings.json
    today=$(($(date +%s) / 86400 + 2440588)) days=''
    for ago in $(seq 25 -1 1); do
        days+="${days:+,}\"$((today - ago))\":{\"all\":[$((ago * 90000000)),$((ago * 9000000))],\"apps\":{\"web\":[$((ago * 60000000)),1000],\"mail\":[2000000,3000000]}}"
    done
    echo "{\"apps\":{\"web\":{\"name\":\"Web\",\"icon\":\"\"},\"mail\":{\"name\":\"Mail\",\"icon\":\"\"}},\"days\":{$days}}" > ~/.local/state/vstack/usage.json
fi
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
count() { # copies with exactly this text in them, because a search also finds similar ones
    # After the id comes the text, and then a number.
    vstack Search su "$1" 50 | grep -oP -- "\" \"[^\"]*\\Q${1//$'\n'/\\n}\\E[^\"]*\" \\d" | wc -l
}
expect() { # name, pattern, text
    if [[ "$3" == $2 ]]; then echo "PASS $1"; else echo "FAIL $1: got '$3'"; failed=1; fi
}
press() { "$press" "$@" || failed=1; }

if [ "${SCREENS:-1}" = 2 ]; then
    for text in one two; do printf $text | wl-copy; sleep 0.4; done
    # The editor has the focus on the first screen, and the mouse is on the second one. The popup is
    # at 1708,100 there.
    press move 640,360 click wait 300 move 1700,100 wait 300 $open wait 500 move 1900,208 wait 100 click wait 500
    check 'the popup opens on the screen with the mouse' two
    press move 200,100 wait 300 $open wait 500 move 1700,100 wait 200 $open wait 500 move 1900,252 wait 100 click wait 500
    check 'the shortcut moves it to another screen' twoone
    press move 200,100 wait 300 $open wait 500 move 1700,100 click wait 300 key 45 wait 200
    check 'a click on another screen closes it' twoonex
    exit $failed
fi
for text in one two three; do printf $text | wl-copy; sleep 0.4; done
if [ "${PART:-}" = speed ]; then
    press move 640,360 click wait 500
    for _ in $(seq 50); do press $open wait 350 key 1 wait 250; done
    grep -oP 'first frame \K[0-9.]+' ~/vstack.log | sort -n > ~/frames.txt
    count=$(wc -l < ~/frames.txt)
    expect 'every opening is measured' 50 "$count"
    echo "The first frame came $(sed -n "$((count / 2 + 1))p" ~/frames.txt) ms after the shortcut (median of $count)," \
        "95% within $(sed -n "$((count * 95 / 100 + 1))p" ~/frames.txt) ms, the slowest after $(tail -1 ~/frames.txt) ms"
    exit $failed
fi
if [ "${PART:-}" = order ]; then
    found() { count "$1"; }
    paste='key 29+47 wait 600'
    press move 640,360 click wait 300 $open wait 500 key 111 wait 500
    expect 'a deleted copy is gone' 0 "$(found three)"
    press key 29+44 wait 500 key 1 wait 200 $open wait 400 key 28 wait 500
    check 'Ctrl+Z brings it back to its place' three
    expect 'and to the saved history' 1 "$(found three)"
    press $open wait 400 key 29+42+111 wait 700 key 1 wait 300
    expect 'Ctrl+Shift+Delete deletes everything that is not pinned' '0 1' "$(found filler205) $(found 'old pin')"
    press $open wait 400 key 29+44 wait 700 key 1 wait 200 $open wait 400 key 108 key 28 wait 500
    check 'Ctrl+Z also undoes that, after the popup was closed' threetwo
    expect 'in the saved history too' '1 1' "$(found filler205) $(found one)"
    # The list is now: two three one filler205 ...
    press $open wait 400 key 29+28 key 108 key 108 key 29+28 key 103 key 29+28 wait 300 key 28 wait 500
    check 'nothing is pasted when an order starts' threetwo
    press $paste $paste
    check 'each paste gives the next copy' threetwotwoone
    press $paste
    check 'up to the last one' threetwotwoonethree
    press wait 2000
    expect 'and the pill goes away' '*pill hidden' "$(grep 'pill ' ~/vstack.log | tail -1)"
    press $paste
    check 'which then stays on the clipboard' threetwotwoonethreethree
    press key 29+30 key 28 wait 200 $open wait 400 key 29+28 key 108 key 29+28 wait 300 key 28 wait 500 $paste
    printf fresh | wl-copy; sleep 0.5
    press $paste $paste
    check 'a new copy ends the order' threefreshfresh
    # The button is on the pill at the top of the screen.
    press key 29+30 key 28 wait 200 $open wait 400 key 29+28 key 108 key 29+28 wait 300 key 28 wait 500
    press move 767,41 wait 200 click wait 300 $paste $paste
    check 'the button on the pill ends it too' freshfresh
    # A click on the icon of a copy. The popup is at 648,288.
    press key 29+30 key 28 wait 200 move 640,360 wait 100 $open wait 400 move 676,432 wait 100 click wait 200 move 676,388 wait 100 click wait 200
    press key 28 wait 500 $paste $paste
    check 'a click on an icon adds that copy to the order' "$(printf 'threefresh')"
    # Something can be copied while the popup is open, or arrive late.
    press key 29+30 key 28 wait 200 $open wait 400
    printf 'while open' | wl-copy; sleep 0.6
    press key 28 wait 500
    check 'a new copy is selected if nothing was' 'while open'
    press key 29+30 key 28 wait 200 $open wait 400 key 108 wait 100
    printf 'too late' | wl-copy; sleep 0.6
    press key 28 wait 500
    check "a new copy doesn't take the place of what was selected" fresh
    press key 29+30 key 28 wait 200 $open wait 400 key 106 wait 400
    printf 'also late' | wl-copy; sleep 0.6
    press key 28 wait 500
    check 'or of what the preview shows' fresh
    [ $failed = 1 ] && tail -n 30 ~/vstack.log
    exit $failed
fi
if [ "${PART:-}" = edit ]; then
    clean='key 29+30 key 28 wait 200' # empty the editor
    # The list is: three two one filler205 ... The keys 45 and 21 are x and y.
    press move 640,360 click wait 300 $open wait 500 key 29+18 wait 700 key 45 wait 100 key 28 wait 600
    check 'Ctrl+E changes a copy before it is pasted' xthree
    expect 'and saves that beside the original' '1 a(ssba(say)a(st)) 2 "*" "xthree" * "*" "three" *' "$(count xthree) $(vstack Recent uu 0 2)"
    press $clean $open wait 400 key 108 wait 100 key 29+18 wait 600 key 107 key 42+28 key 21 wait 100 key 28 wait 600
    check 'Shift+Enter starts a new line' "$(printf 'three\ny')"
    press $clean $open wait 400 key 29+18 wait 600 key 45 key 1 wait 300 key 28 wait 600
    check 'Esc goes back without a change' "$(printf 'three\ny')"
    press $clean $open wait 400 key 29+18 wait 600 key 28 wait 600
    check 'and Enter without one pastes the copy' "$(printf 'three\ny')"
    expect 'which is still saved once' 1 "$(count $'three\ny')"
    press $clean $open wait 400 key 44 key 18 key 48 key 19 wait 500 key 29+18 wait 800 key 45 key 28 wait 700
    check 'a copy older than the latest 200 can be changed too' xzebra
    # l v p f h, with the Arabic layout in mind
    press $clean $open wait 400 key 38 key 47 key 25 key 33 key 35 wait 600 key 28 wait 700
    check 'a search in the wrong keyboard layout finds it' مرحبا
    # The same with one letter too many.
    press $clean $open wait 400 key 38 key 47 key 25 key 33 key 35 key 35 wait 600 key 28 wait 700
    check 'also with a typo' مرحبا
    printf 'git checkout main' | wl-copy; sleep 0.5; printf getUserProfile | wl-copy; sleep 0.5
    press $clean $open wait 400 key 34 key 46 key 24 wait 600 key 28 wait 700 # g c o
    check 'the first letters of words find a copy' 'git checkout main'
    press $clean $open wait 400 key 25 key 19 key 24 key 33 key 38 key 23 key 18 wait 600 key 28 wait 700 # p r o f l i e
    check 'and a part of a name in code, with a typo' getUserProfile
    press $clean $open wait 400 key 28 wait 600 key 29+30 wait 100

    # How many are deleted soon, and how many are only hidden
    hidden() { vstack Secrets | sed -E 's/"[^"]*"//g; s/[a-z]//g' | xargs; }
    printf 'Summer2024!' | wl-copy; sleep 0.6
    expect 'what looks like a password is hidden, but kept' '0 1' "$(hidden)"
    press $clean $open wait 500 key 106 wait 900 key 28 wait 600
    check 'and can be pasted' 'Summer2024!'
    expect "without ending up in KDE's own history" '*x-kde-passwordManagerHint*' "$(wl-paste --list-types)"
    press $clean $open wait 400 key 29+18 wait 600 key 107 key 14 wait 100 key 28 wait 600
    check 'and changed' Summer2024
    press $clean $open wait 400 key 108 wait 100 key 15 wait 300 key 108 key 108 wait 100 key 28 wait 400 key 1 wait 200
    expect 'the menu says that it is none' '0 0' "$(hidden)"
    printf 'Summer2024!' | wl-copy; sleep 0.6
    expect 'also if it is copied again' '0 0' "$(hidden)"
    printf sunshine | wl-copy; sleep 0.6
    press $open wait 400 key 15 wait 300 key 108 key 108 key 108 wait 100 key 28 wait 400 key 1 wait 200
    expect 'and that a simple word is one' '1 0' "$(hidden)"
    echo moonlight > ~/vault.txt
    kwrite --desktopfile org.keepassxc.KeePassXC ~/vault.txt > ~/vault.log 2>&1 &
    vault=$!
    sleep 2.5
    press key 29+30 wait 100 key 29+46 wait 500
    expect 'a copy from a password manager is one' '2 0' "$(hidden)"
    kill $vault; sleep 0.5
    press move 640,360 click wait 200
    printf 'Winter2022!' | wl-copy; sleep 0.6
    expect 'and a copy after that is not' '2 1' "$(hidden)"
    busctl --user call org.kde.StatusNotifierItem-$kde-1 /MenuBar com.canonical.dbusmenu Event isvu 7 clicked s '' 0
    sleep 0.6
    press key 29+42+15 wait 200 key 29+42+15 wait 200 $(printf 'key 15 %.0s' {1..6}) key 57 wait 600 key 1 wait 300 # the page before the last one
    expect 'the settings turn that off' '0 0' "$(hidden)"
    printf 'Winter2023!' | wl-copy; sleep 0.6
    expect 'for new copies too' '0 0' "$(hidden)"
    printf 482913 | wl-copy; sleep 0.6
    expect 'codes to log in are shown' '0 0' "$(hidden)"
    busctl --user call org.kde.StatusNotifierItem-$kde-1 /MenuBar com.canonical.dbusmenu Event isvu 7 clicked s '' 0
    sleep 0.6
    press key 29+42+15 wait 200 key 29+42+15 wait 200 $(printf 'key 15 %.0s' {1..7}) key 57 wait 600 key 1 wait 300
    printf 482914 | wl-copy; sleep 0.6
    expect 'the settings can hide them, without the other setting' '1 0' "$(hidden)"
    [ $failed = 1 ] && tail -n 30 ~/vstack.log
    exit $failed
fi
if [ "${PART:-}" = images ]; then
    # The list is: three two one filler205 ...
    saved() { find ~/.local/share/vstack/history.files -type f 2> /dev/null | wc -l; }
    same() { # name, type, file
        if wl-paste --no-newline --type "$2" | cmp - "$3"; then echo "PASS $1"; else echo "FAIL $1"; failed=1; fi
    }
    # An image of 2 by 3. What comes after its end is ignored, but has to stay.
    base64 -d > ~/image.png <<< iVBORw0KGgoAAAANSUhEUgAAAAIAAAADCAIAAAA2iEnWAAAAEklEQVR4nGM44OBwwMGBAYUCAFHVB4GMNBGmAAAAAElFTkSuQmCC
    cp ~/image.png ~/large.png
    head -c 3000000 /dev/urandom >> ~/large.png
    head -c 2000000 /dev/urandom | base64 > ~/long.txt
    wl-copy --type image/png < ~/image.png; sleep 0.5
    wl-copy --type image/png < ~/large.png; sleep 0.8
    expect 'images are saved as files' 2 "$(saved)"
    expect 'and found by their name' 'a(ssa(uu)bas) 2 * "Image 2 *' "$(vstack Search su image 9)"
    printf between | wl-copy; sleep 0.4
    press move 640,360 click wait 300 $open wait 500 key 108 wait 100 key 28 wait 700
    same 'a large image is pasted byte for byte' image/png ~/large.png
    [[ "$(wl-paste --list-types)" != *text* ]]; expect 'and not as text' 0 $?
    press $open wait 400 key 108 key 108 wait 100 key 28 wait 700
    same 'a small one too' image/png ~/image.png
    wl-copy --type image/png < ~/large.png; sleep 0.8
    expect 'the same image is saved once' 2 "$(saved)"
    # In a terminal, this path is all that a program needs.
    press $open wait 400 key 15 wait 200 key 28 wait 700
    lent=$(wl-paste --no-newline)
    expect 'an image can be pasted as the path of a file' "$XDG_RUNTIME_DIR/vstack/images/*.png" "$lent"
    if cmp "$lent" ~/large.png; then echo 'PASS which has the whole image'; else echo 'FAIL the lent image'; failed=1; fi
    check 'and the path is typed' "$lent"
    press $open wait 400 key 15 wait 200 key 108 key 28 wait 700 key 15 wait 200 key 31 wait 700 key 1 wait 300
    pictures=(~/Pictures/Vstack*.png)
    expect 'images can be saved as files' 2 "${#pictures[@]}"
    if cmp "${pictures[0]}" ~/large.png; then echo 'PASS byte for byte'; else echo 'FAIL the saved image'; failed=1; fi
    # The list is now: large image between three ...
    kill $kde; wait $kde; vstack-kde 2>> ~/vstack.log &
    kde=$!; sleep 1.5
    press $open wait 500 key 108 wait 100 key 28 wait 700
    same 'an image is still there after a restart' image/png ~/image.png
    wl-copy --type text/plain < ~/long.txt; sleep 0.8
    printf between | wl-copy; sleep 0.4
    press $open wait 500 key 108 wait 100 key 28 wait 900
    same 'a long text is pasted whole' text/plain ~/long.txt
    press key 29+30 key 28 wait 300 # empty the editor
    touch "$HOME/a b.txt"
    printf '#cut\r\nfile://%s/a%%20b.txt\r\nfile:///nowhere/c\r\n' "$HOME" > ~/list
    wl-copy --type text/uri-list < ~/list; sleep 0.5
    printf between | wl-copy; sleep 0.4
    press $open wait 500 key 108 wait 100 key 28 wait 700
    same 'files are pasted as files' text/uri-list ~/list
    printf 'copy\nfile://%s/a%%20b.txt\nfile:///nowhere/c' "$HOME" > ~/copied
    same 'and never moved' x-special/gnome-copied-files ~/copied
    check 'an editor gets the text that came with them' "$(tr -d '\r' < ~/list)"
    head -c 50000001 /dev/zero > ~/huge
    wl-copy --type image/bmp < ~/huge; sleep 1.5
    expect 'nothing over 50 MB is saved' 3 "$(saved)" # two images and the long text
    # Both images in the paste order, then their tab: only they are in it, and "Clear all" ends that.
    press $open wait 400 key 29+15 key 29+15 key 29+15 key 29+15 wait 300 key 29+28 key 108 key 29+28 wait 300 key 28 wait 600
    same 'images can be pasted in order' image/png ~/image.png
    press $open wait 400 key 29+42+111 wait 300 key 1 wait 12500
    expect 'their files are deleted with them' 0 "$(saved)"
    expect 'and so is the one with a path, but not what was saved' '0 2' \
        "$(find "$XDG_RUNTIME_DIR/vstack/images" -type f | wc -l) $(find ~/Pictures -type f | wc -l)"
    # Reading the first image above counted as a paste, so the second one was next.
    same 'but what is on the clipboard stays whole' image/png ~/large.png
    # A white image of 1000 by 800: large enough to keep a small picture for the list.
    small() { find ~/.local/share/vstack/history.files -name '*.small' | wc -l; }
    base64 -d <<< iVBORw0KGgoAAAANSUhEUgAAA+gAAAMgAQAAAACYY3WQAAABcElEQVR42u3NMQEAAAwCIPuX1g579kAB0k+x2+12u91ut9vtdrvdbrfb7Xa73W632+12u91ut9vtdrvdbrfb7Xa73W632+12u91ut9vtdrvdbrfb7Xa73W632+12u91ut9vtdrvdbrfb7Xa73W632+12u91ut9vtdrvdbrfb7Xa73W632+12u91ut9vtdrvdbrfb7Xa73W632+12u91ut9vtdrvdbrfb7Xa73W632+12u91ut9vtdrvdbrfb7Xa73W632+12u91ut9vtdrvdbrfb7Xa73W632+12u91ut9vtdrvdbrfb7Xa73W632+12u91ut9vtdrvdbrfb7Xa73W632+12u91ut9vtdrvdbrfb7Xa73W632+12u91ut9vtdrvdbrfb7Xa73W632+12u91ut9vtdrvdbrfb7Xa73W632+12u91ut9vtdrvdbrfb7Xa73W632+12u91ut9vtdrvdbrfb7Xa73W632+12u/1kxzIwLGgTkxEAAAAASUVORK5CYII= |
        wl-copy --type image/png
    sleep 0.6
    press $open wait 700
    expect 'the list keeps a small picture of a large image' '1 2' "$(small) $(saved)"
    press key 29+42+111 wait 300 key 1 wait 12500
    expect 'which is deleted with it' '0 0' "$(small) $(saved)"
    [ $failed = 1 ] && tail -n 30 ~/vstack.log
    exit $failed
fi
if [ "${PART:-}" = slow ]; then
    slow=$(dirname "$press")/slow
    # An app that needs 1.2 seconds, while something else is copied.
    "$slow" 6 200 firstslow & sleep 0.4
    printf secondfast | wl-copy; sleep 0.3
    expect 'a copy does not wait for a slow one before it' '0 1' "$(count firstslow) $(count secondfast)"
    sleep 1.4
    expect 'the slow one is saved too' '1 1' "$(count firstslow) $(count secondfast)"
    press move 640,360 click wait 300 $open wait 500 key 28 wait 600
    check 'and the newer one stays first' secondfast
    press $open wait 500 key 108 wait 100 key 28 wait 600
    check 'with the older one below it' secondfastfirstslow
    # The pause counts from when something is copied, not from when it was read.
    "$slow" 6 200 thirdslow & sleep 0.4
    press $open wait 400 key 29+42+25 wait 200 key 1 wait 200 # Ctrl+Shift+P
    sleep 1.2
    expect 'what was copied before a pause is saved' 1 "$(count thirdslow)"
    "$slow" 6 200 fourthslow & sleep 0.4
    press $open wait 400 key 29+42+25 wait 200 key 1 wait 200
    sleep 1.4
    expect 'and never what was copied during one' 0 "$(count fourthslow)"
    "$slow" 6 100 hiddenslow secret & sleep 1.2
    "$slow" 6 100 maybeslow emptysecret & sleep 1.2
    expect 'nothing that a password manager marks, even without an answer' '0 0' "$(count hiddenslow) $(count maybeslow)"
    "$slow" 0 0 hungapp & sleep 0.3
    printf plaintext | wl-copy; sleep 0.4
    expect 'an app that never answers holds nothing up' '0 1' "$(count hungapp) $(count plaintext)"
    sleep 10.5
    expect 'and is given up' '*could not read a copy: the app stopped answering*' "$(cat ~/vstack.log)"

    # The window that was in front closes while the popup is open. KDE gives the focus to the one behind it.
    press move 640,360 click wait 200 key 29+30 key 28 wait 300
    echo > ~/other.txt
    kwrite ~/other.txt > /dev/null 2>&1 &
    other=$!; sleep 2.5
    press $open wait 500; kill $other; sleep 0.6
    press key 28 wait 2200
    check 'nothing is pasted into another window' ''
    expect 'the user hears about it' '*nothing was pasted*' "$(cat ~/vstack.log)"
    expect 'and the copy is on the clipboard' plaintext "$(wl-paste --no-newline)"
    press move 640,360 click wait 300 $open wait 500 key 28 wait 600
    check 'the next paste works again' plaintext
    [ $failed = 1 ] && tail -n 30 ~/vstack.log
    exit $failed
fi
if [ "${PART:-}" = days ]; then
    clean='key 29+30 key 28 wait 200' # empty the editor
    # The list is: three two one filler205 ... filler151, 50 from yesterday, 97 of the 100 before, "old pin".
    press move 640,360 click wait 300 $open wait 500 key 29+108 wait 300 key 28 wait 600
    check 'Ctrl+Down goes to the day before' filler150
    expect 'days have headings' "*days: Yesterday|$(LC_ALL=C date -d '3 days ago' +%A)|$(LC_ALL=C date -d '5 days ago' +%A)" \
        "$(grep 'days:' ~/vstack.log | tail -n 1)"
    # Then the first clip from yesterday is the last visible one. The one above the heading is from today.
    press $clean $open wait 400 key 29+108 wait 500 move 760,582 wait 100 click wait 600 move 640,360 wait 100
    check 'a click finds the clip beside a heading' filler151
    press $clean $open wait 400 key 107 wait 500 key 107 wait 400 key 28 wait 700
    check 'the list goes back to the oldest copy' zebra
    press $clean $open wait 400 key 29+15 key 29+15 key 29+15 wait 600 key 15 wait 300 key 108 wait 100 key 28 wait 700
    check 'a tab finds older copies, and a link loses its tracking code' 'https://example.com/?id=1'
    if command -v zbarimg spectacle > /dev/null; then
        press $open wait 400 key 15 wait 200 key 16 wait 900 # "Show QR code"
        spectacle -b -n -f -o ~/qr.png > /dev/null 2>&1
        expect 'a phone can read the QR code of a link' 'https://example.com/?utm_source=a&id=1' \
            "$(zbarimg -q --raw ~/qr.png)"
        press key 1 wait 200 key 1 wait 300
    else
        echo 'SKIP the QR code: needs zbarimg and spectacle'
    fi
    press $open wait 400 key 29+24 wait 900 key 45 wait 200 # Ctrl+O
    expect 'Ctrl+O asks for the browser' "*a link can't be opened*" "$(cat ~/vstack.log)" # there is none here
    check 'and closes the popup' 'https://example.com/?id=1x'
    # More than 50 newer copies contain that word too, but they are no links.
    press $clean $open wait 400 key 29+15 key 29+15 key 29+15 wait 300 key 33 key 23 key 38 key 38 key 18 key 19 \
        wait 900 key 28 wait 700
    check 'a search in a tab finds an old link behind many other matches' 'https://example.org/filler'

    tray() { busctl --user "$1" -- "org.kde.StatusNotifierItem-$kde-1" "${@:2}"; }
    pick() { tray call /MenuBar com.canonical.dbusmenu Event isvu "$1" clicked s '' 0; sleep 0.6; }
    icon() { tray get-property /StatusNotifierItem org.kde.StatusNotifierItem IconName; }
    expect 'the menu in the tray has all entries' '*Open Toolbelt*Pause for 10*Clear all*Delete everything*Settings*' \
        "$(tray call /MenuBar com.canonical.dbusmenu GetLayout iias 0 -1 0)"
    before=$(icon)
    pick 2
    printf 'hidden four' | wl-copy; sleep 0.5
    expect 'the tray pauses' 's "*Vstack-symbolic" s "*Vstack-paused-symbolic" a(ssa(uu)bas) 0' "$before $(icon) $(vstack Search su hidden 9)"
    pick 4
    printf 'shown four' | wl-copy; sleep 0.5
    expect 'and resumes' 's "*Vstack-symbolic" a(ssa(uu)bas) 1 *' "$(icon) $(vstack Search su 'shown four' 9)"
    pick 5
    expect 'one click does not clear the history' 'a(ssa(uu)bas) 1 *' "$(vstack Search su 'shown four' 9)"
    pick 6
    expect 'two do' 'uuu 5000 0 500 a(ssba(say)a(st)) 1 "pin" *' "$(vstack Limits) $(vstack Recent uu 0 9)"

    drops() { grep -c 'drop at' ~/vstack.log; }
    before=$(drops)
    pick 7
    days7="wait 500 key 29+15 wait 200 key 29+15 wait 200 key 15 key 15 key 15 key 15 key 15 key 15 key 57 wait 500" # the third page, and over the five pages
    press $days7
    expect 'the settings change the limits' 'uuu 5000 7 500' "$(vstack Limits)"
    tabs=$(printf 'key 15 %.0s' {1..14})
    press $tabs key 57 wait 500 # over the other limits to Undo, which is only there after a lower limit
    expect 'and take it back' 'uuu 5000 0 500' "$(vstack Limits)"
    press move 938,181 wait 100 click wait 500 key 57 wait 300 # the cross. Undo doesn't get this space any more
    pick 7
    press $days7
    expect 'and are there again after it was closed' 'uuu 5000 7 500' "$(vstack Limits)"
    # The page before, over the five pages to the light theme, and over the dark one to the second pack
    press key 29+42+15 wait 200 $(printf 'key 15 %.0s' {1..7}) key 57 wait 400
    press key 15 key 15 key 15 key 57 wait 400
    [ -n "${PICTURES:-}" ] && spectacle -b -n -f -o "$PICTURES/themes.png" 2> /dev/null
    # The page before that, over the pages and "Change" and the animations to the drop, and Esc
    press key 29+42+15 wait 200 $(printf 'key 15 %.0s' {1..8}) key 57 wait 400 key 1 wait 500
    printf 'no drop' | wl-copy; sleep 0.6
    expect 'and turn the drop off' "$before *\"drop\": false*" "$(drops) $(cat ~/.config/vstack/settings.json)"
    expect 'the theme can be picked' '*"theme": "light"*' "$(cat ~/.config/vstack/settings.json)"
    expect 'and a pack of colours' '*"pack": "catppuccin"*' "$(cat ~/.config/vstack/settings.json)"
    kill "$(busctl --user status io.github.MoatazTabl.Vstack | sed -n 's/^PID=//p')"; sleep 0.5
    expect 'the limits are still there after a restart' 'uuu 5000 7 500' "$(vstack Limits)"
    [ $failed = 1 ] && tail -n 30 ~/vstack.log
    exit $failed
fi
if [ "${PART:-}" = start ]; then
    clean='key 29+30 key 28 wait 200' # empty the editor
    shown() { grep -c "$1 shown" ~/vstack.log; }
    start() { VSTACK_DEBUG=1 vstack-kde 2>> ~/vstack.log & kde=$!; sleep 1.5; }
    settings() {
        busctl --user call "org.kde.StatusNotifierItem-$kde-1" /MenuBar com.canonical.dbusmenu Event isvu 7 clicked s '' 0
        sleep 0.8
    }
    ours() { accel shortcutKeys as 4 vstack open Vstack 'Open clipboard history'; }
    has() { [[ "$(ours) " == *" 4 $(($1)) 0 0 0 "* ]] && echo yes || echo no; }
    state=~/.local/state/vstack/welcomed
    expect 'the first start explains Vstack' '1 no' "$(shown Welcome) $([ -e $state ] && echo yes || echo no)"
    kill $kde; wait $kde 2> /dev/null; start
    expect 'again if nobody closed that' 2 "$(shown Welcome)"
    press key 1 wait 500
    kill $kde; wait $kde 2> /dev/null; start
    expect 'but only once after that' '2 yes' "$(shown Welcome) $([ -e $state ] && echo yes || echo no)"
    printf 'put back' | wl-copy; sleep 0.4 # the first copy may be Plasma's
    printf three | wl-copy; sleep 0.4

    # Tab goes over the four pages to "Change".
    record="wait 200 key 15 key 15 key 15 key 15 key 15 key 15 key 57 wait 400" # over the five pages to "Change"
    settings
    press $record key 125+48 wait 800 key 1 wait 400 # Meta+B
    expect 'another shortcut can be picked' 'yes yes no' "$(has 0x10000042) $(has 0x1000fefb) $(has 0x10000056)"
    press move 640,360 click wait 200 $clean key 125+48 wait 500 key 28 wait 600
    check 'and opens the popup' three
    dbus-send --session --print-reply --dest=org.kde.keyboard /Layouts org.kde.KeyboardLayouts.setLayout uint32:1 > /dev/null
    press wait 300 key 125+48 wait 500 key 28 wait 600
    check 'in the Arabic layout too' threethree
    dbus-send --session --print-reply --dest=org.kde.keyboard /Layouts org.kde.KeyboardLayouts.setLayout uint32:0 > /dev/null
    settings
    press $record key 1 wait 300 key 1 wait 400 key 45 wait 200
    expect 'Esc keeps the shortcut' yes "$(has 0x10000042)"
    check 'and a second one closes the settings' threethreex

    # Meta+Y belongs to KDE's own clipboard history.
    klipper_has() { [[ "$(accel shortcutKeys as "${klipper[@]}") " == *" 4 $((0x10000059)) 0 0 0 "* ]] && echo yes || echo no; }
    settings
    press $record key 125+21 wait 800
    expect 'keys that are in use are not taken at once' 'yes no yes' "$(has 0x10000042) $(has 0x10000059) $(klipper_has)"
    press $(printf 'key 15 %.0s' {1..4}) key 57 wait 800 # over the other rows to "Use anyway"
    expect 'only if the user wants that' 'no yes no' "$(has 0x10000042) $(has 0x10000059) $(klipper_has)"
    press key 1 wait 300
    settings
    press $record key 29+47 wait 600 key 1 wait 400 # Ctrl+V
    expect 'keys that are needed to paste are refused' 'yes no' "$(has 0x10000059) $(has 0x04000056)"
    kill $kde; wait $kde 2> /dev/null; start
    expect 'the shortcut is still there after a restart' 'yes no' "$(has 0x10000059) $(has 0x10000056)"
    open='key 125+21'

    before=$(shown Settings)
    press move 640,360 click wait 200 $open wait 500 key 29+51 wait 900 key 1 wait 400 # Ctrl+comma
    expect 'the popup opens the settings' $((before + 1)) "$(shown Settings)"
    # The popup is at 648,288 and its button for that is left of the one that pauses.
    press $open wait 500 move 863,311 wait 100 click wait 900 key 1 wait 400
    expect 'with a button too' $((before + 2)) "$(shown Settings)"

    copy="$clean key 25 key 24 key 24 key 23" # p o o i
    settings
    press key 29+42+15 wait 200 key 29+42+15 wait 200 $(printf 'key 15 %.0s' {1..8}) key 57 wait 900 # "Add app" on the page before the last one
    press key 37 key 17 key 19 wait 200 key 28 wait 500 key 1 wait 400 # k w r
    expect 'an app can be excluded' '*"id": "org.kde.kwrite"*' "$(cat ~/.config/vstack/settings.json)"
    press move 640,360 click wait 200 $copy key 42+105 key 42+105 key 42+105 key 42+105 key 29+46 wait 600
    expect 'its copies are not saved' 'pooi 0' "$(wl-paste --no-newline) $(count pooi)"
    kill $kde; wait $kde 2> /dev/null; start
    printf 'put back' | wl-copy; sleep 0.4
    press move 640,360 click wait 200 key 42+106 key 42+105 key 29+46 wait 600
    press key 107 key 42+105 key 42+105 key 42+105 key 29+46 wait 600
    expect 'not after a restart either' 'ooi 0' "$(wl-paste --no-newline) $(count ooi)"
    settings
    press key 29+42+15 wait 200 key 29+42+15 wait 200 $(printf 'key 15 %.0s' {1..9}) key 57 wait 500 key 1 wait 400 # "Remove"
    press move 640,360 click wait 200 key 107 key 42+105 key 42+105 key 29+46 wait 600
    expect 'until it is taken off the list' 'oi 1' "$(wl-paste --no-newline) $(count oi)"

    if [ -n "${OLD:-}" ]; then
        service=$XDG_RUNTIME_DIR/dbus-1/services/io.github.MoatazTabl.Vstack.service
        daemon() { busctl --user status io.github.MoatazTabl.Vstack | sed -n 's/^PID=//p'; }
        # The installed package has its service elsewhere, and this one goes before that.
        rm -f ~/new.service
        [ -e "$service" ] && cp "$service" ~/new.service
        mkdir -p "$(dirname "$service")"
        printf '[D-BUS Service]\nName=io.github.MoatazTabl.Vstack\nExec=%s/vstack-daemon\n' "$OLD" > "$service"
        dbus-send --session --print-reply --dest=org.freedesktop.DBus / org.freedesktop.DBus.ReloadConfig > /dev/null
        kill "$(daemon)"; sleep 0.4
        mv ~/.local/share/vstack ~/new-history # the old one runs on what it made itself
        printf 'to the old one' | wl-copy; sleep 0.8
        expect 'a daemon from another build is noticed' "*but the daemon is 'old'*" "$(cat ~/vstack.log)"
        expect 'and still used' 1 "$(count 'to the old one')"
        if [ -e ~/new.service ]; then cp ~/new.service "$service"; else rm "$service"; fi
        dbus-send --session --print-reply --dest=org.freedesktop.DBus / org.freedesktop.DBus.ReloadConfig > /dev/null
        # "Restart" is in the last line of the popup. There is no systemd here, so it can only say that.
        press $open wait 500 move 932,698 wait 100 click wait 900 key 1 wait 300
        expect 'the button asks for a restart' '*the restart failed*' "$(cat ~/vstack.log)"
        kill "$(daemon)"; sleep 0.4
        expect 'the new daemon takes over its history' 1 "$(count 'to the old one')" # starts it
        kill "$(daemon)"; sleep 0.4
        rm -r ~/.local/share/vstack
        mv ~/new-history ~/.local/share/vstack
    fi
    # As if a newer version was here before. Everything is tried again for a while, but that is told once.
    file=~/.local/share/vstack/history.db
    version() { # the four bytes where SQLite keeps it
        printf "\\0\\0\\0\\x$1" | dd of="$file" bs=1 seek=60 conv=notrunc status=none
    }
    was=$(od -An -tx1 -j63 -N1 "$file" | tr -d ' ')
    kill $kde "$(busctl --user status io.github.MoatazTabl.Vstack | sed -n 's/^PID=//p')"; wait $kde 2> /dev/null; sleep 0.3
    version 63
    cp "$file" ~/newer.db
    start
    printf 'for later' | wl-copy; sleep 7
    expect 'a newer history is told about once' 1 "$(grep -c '^vstack: This history was made by a newer Vstack' ~/vstack.log)"
    expect 'and not changed or replaced' 'same 1' "$(cmp "$file" ~/newer.db && echo same) $(ls ~/.local/share/vstack/*.db | wc -l)"
    kill "$(busctl --user status io.github.MoatazTabl.Vstack | sed -n 's/^PID=//p')"; sleep 0.3
    version "$was"
    sleep 6
    expect 'the right version opens it, and saves what waited' '1 1' "$(count 'for later') $(count two)"
    [ $failed = 1 ] && tail -n 40 ~/vstack.log
    exit $failed
fi
if [ "${PART:-}" = network ]; then
    look() { [ -z "${PICTURES:-}" ] || spectacle -b -n -f -o "$PICTURES/$1.png" > /dev/null 2>&1; }
    busctl --user call "org.kde.StatusNotifierItem-$kde-1" /MenuBar com.canonical.dbusmenu Event isvu 10 clicked s '' 0
    sleep 1
    press key 29+15 wait 300 move 667,290 click wait 700
    look network-days
    press move 700,470 click wait 300 move 800,380 click wait 700 # an app and a day
    look network-day
    press move 1007,290 click wait 300 move 986,340 click wait 100 key 6 key 11 wait 200 move 1030,466 click wait 200
    press move 484,528 click wait 800
    look network-warnings
    settings=$(tr -d ' \n' < ~/.config/vstack/settings.json)
    expect 'a warning can be set' '*"limits":{"day":50,"month":0,"app":0,"new_apps":true}*' "$settings"
    table=$(cat ~/Downloads/vstack-network-*.csv)
    expect 'what was used can be saved as a table' '*"Web",60000000,1000*' "$table"

    cp /usr/bin/sleep ~/victim; ~/victim 500 & victim=$!
    press key 29+15 wait 2500 move 855,302 click wait 100 key 47 key 23 key 46 key 20 key 23 key 50 wait 2500
    press move 560,372 click wait 2500
    look system-search
    press move 462,592 click wait 2500
    kill -0 $victim 2> /dev/null; expect 'a program can be ended' 1 $?
    press move 630,302 click wait 300 move 855,302 click key 29+30 key 111 wait 2500
    look system-tree
    expect 'no page has a mistake' '' "$(grep 'qrc:' ~/vstack.log | sort | uniq -c)"
    [ $failed = 1 ] && tail -n 40 ~/vstack.log
    exit $failed
fi
if [ "${PART:-}" = modules ]; then
    clean='key 29+30 key 28 wait 200' # empty the editor
    shown() { grep -c "$1 shown" ~/vstack.log; }
    threads() { ls /proc/$kde/task | wc -l; }
    home() { # the window with all modules, from the tray
        busctl --user call "org.kde.StatusNotifierItem-$kde-1" /MenuBar com.canonical.dbusmenu Event isvu 10 clicked s '' 0
        sleep 0.9
    }
    menu() { busctl --user call -- "org.kde.StatusNotifierItem-$kde-1" /MenuBar com.canonical.dbusmenu GetLayout iias 0 -1 0; }
    chosen() { tr -d ' \n' < ~/.config/vstack/settings.json 2> /dev/null; }
    running() { busctl --user call org.freedesktop.DBus / org.freedesktop.DBus NameHasOwner s io.github.MoatazTabl.Vstack; }
    stop_daemon() { kill "$(busctl --user status io.github.MoatazTabl.Vstack | sed -n 's/^PID=//p')"; sleep 0.4; }
    flip='key 15 key 15 key 15 key 15 key 15 key 57' # over the modules and "Settings" to the switch
    look() { [ -z "${PICTURES:-}" ] || spectacle -b -n -f -o "$PICTURES/$1.png" > /dev/null 2>&1; }

    panels=~/.config/plasma-org.kde.plasma.desktop-appletsrc
    printf '[Containments][1][Applets][2]\nplugin=org.kde.plasma.digitalclock\n' > $panels
    home
    expect 'the tray opens the window with all modules' 1 "$(shown Home)"
    look clipboard-on
    press $flip wait 900
    press key 1 wait 300
    printf 'without a tray' | wl-copy; sleep 0.6
    expect 'without a system tray the clipboard stays on' 1 "$(count 'without a tray')"
    printf '[Containments][1][Applets][2]\nplugin=org.kde.plasma.systemtray\n' > $panels

    key="gh""p_16C7e42F292c6912E7710c838347Ae178B4a"
    printf $key | wl-copy; sleep 0.6
    printf four | wl-copy; sleep 0.6
    has_key() { [[ "$(vstack Recent uu 0 9)" == *$key* ]] && echo yes || echo no; }
    expect 'a key is saved at first' yes "$(has_key)"
    on=$(threads)
    home
    press $flip wait 1500
    look clipboard-off
    expect 'the clipboard can be turned off' '*"clipboard":false*' "$(chosen)"
    press key 1 wait 500
    expect 'which ends its threads' 1 "$(($(threads) < on))"
    expect 'and leaves only two entries in the menu' '*Open Toolbelt*Settings*' "$(menu)"
    [[ "$(menu)" != *'Clipboard history'* ]]; expect 'without the history' 0 $?
    # There is no systemd here, which would stop the daemon.
    expect 'the daemon is asked to stop' '*the daemon still runs*' "$(cat ~/vstack.log)"
    expect 'the key is deleted at once, the other copies stay' 'no 1 1' "$(has_key) $(count four) $(count filler205)"
    stop_daemon
    press move 640,360 click wait 200 $clean $open wait 600 key 1 wait 200 key 45 wait 200
    check 'the shortcut is free, and the app gets it' vx
    printf 'while off' | wl-copy; sleep 0.8
    expect 'and nothing starts the daemon again' 'b false' "$(running)"
    kill $kde; wait $kde 2> /dev/null; VSTACK_DEBUG=1 vstack-kde 2>> ~/vstack.log & kde=$!
    begun=$SECONDS
    sleep 2
    printf 'still off' | wl-copy; sleep 0.8
    expect 'it is still off after a restart' 'b false' "$(running)"

    home
    press $flip wait 2000 key 1 wait 400
    expect 'it can be turned on again' '*"clipboard":true*' "$(chosen)"
    expect 'what was copied before that is not saved' '0 0' "$(count 'while off') $(count 'still off')"
    printf five | wl-copy; sleep 0.6
    press move 640,360 click wait 200 $clean $open wait 600 key 28 wait 600
    check 'the shortcut works again, and new copies are saved' five
    press $open wait 500 key 108 wait 100 key 28 wait 600
    check 'above the older ones' fivefour

    # Faster than the threads of the last time end. What was pasted came from Vstack, so nothing is on the
    # clipboard after that. The next copy still is a new one, once the login is over.
    sleep $((begun + 17 > SECONDS ? begun + 17 - SECONDS : 0))
    home
    press $flip key 57 key 57 key 57 wait 2500 key 1 wait 400
    expect 'off and on twice, quickly' '*"clipboard":true*' "$(chosen)"
    printf six | wl-copy; sleep 0.6
    press move 640,360 click wait 200 $clean $open wait 600 key 28 wait 600
    check 'leaves everything working' six
    expect 'and saves a copy once' 1 "$(count six)"
    [ $(threads) -le $((on + 2)) ]; expect "no thread is left from that ($(threads) after $on)" 0 $?

    home
    press key 29+15 wait 200 $flip wait 2500
    look network-on
    expect 'the network can be turned on' '*"network":true*' "$(chosen)"
    press key 1 wait 1500
    home
    press key 29+15 wait 200 $flip wait 600 key 1 wait 300
    expect 'and be turned off' '*"network":false*' "$(chosen)"
    used=~/.local/state/vstack/usage.json
    if ls -d /sys/class/net/*/device > /dev/null 2>&1; then
        expect 'what was used is saved' '*"days":{"*' "$(cat $used)"
        expect 'only for the user' 600 "$(stat -c %a $used)"
    else
        echo 'SKIP what was used: there is no network here'
    fi
    if [ -n "${ONLINE:-}" ]; then # needs vstack-net beside vstack-kde, and the internet
        home
        # "Network", its page, the switch, and the button for the test
        press key 29+15 wait 200 $flip wait 1500 key 15 key 57 wait 9000
        look speed-test-runs
        for _ in $(seq 40); do [ -e ~/.local/state/vstack/speed-test.json ] && break; sleep 1; done; sleep 0.5
        look speed-test
        expect 'a speed test measures everything' '{"latency":[[]*,"down":*,"up":*,"at":*}' "$(cat ~/.local/state/vstack/speed-test.json)"
        press key 15 key 15 key 15 key 57 wait 600 # over "Now" and "Today" to "7 days"
        look usage
        sleep 1
        press key 1 wait 300
    fi
    home
    press key 29+15 wait 200 key 29+15 wait 200 $flip wait 3500
    look system-on
    expect 'the system page can be turned on' '*"system":true*' "$(chosen)"
    busy=$(threads)
    # The tiles, the modes and the search, which is on the left of the interval and "Pause".
    press key 15 key 57 wait 2500
    look system-processor
    press key 57 wait 300 move 700,440 wait 200 click wait 2500 # a program in the list
    look system-details
    press key 1 wait 900
    expect 'nothing looks at the system when its window is closed' 1 "$(($(threads) < busy))"
    expect 'no page has a mistake' '' "$(grep 'qrc:' ~/vstack.log | sort | uniq -c)"
    [ $failed = 1 ] && tail -n 40 ~/vstack.log
    exit $failed
fi
printf secret | wl-copy --type x-kde-passwordManagerHint; sleep 0.3
press move 640,360 click wait 300 $open wait 500 key 28 wait 500
check 'Enter pastes the latest copy, not a password' three
expect 'what Plasma put back at login is not saved' 'a(ssa(uu)bas) 0' "$(vstack Search su restored 9)"
meta_v="*4 $((0x10000056)) 0 0 0*" meta_y="*4 $((0x10000059)) 0 0 0*"
expect "Meta+V was KDE's own at first" "$meta_v" "$klipper_before"
klipper_after=$(accel shortcutKeys as "${klipper[@]}")
expect 'Vstack took Meta+V over' "$meta_v" "$(accel shortcutKeys as 4 vstack open Vstack 'Open clipboard history')"
[[ "$klipper_after" != $meta_v ]]
expect "and KDE's own only lost that one" "0$meta_y" "$?$klipper_after"
press $open wait 400 key 108 wait 100 key 28 wait 500
check 'Down and Enter paste an older copy' threetwo
press $open wait 400 key 1 wait 300 key 45 wait 200
check 'Esc closes without pasting' threetwox
press $open wait 400 move 5,5 click wait 300 move 640,360 wait 100 key 21 wait 200
check 'a click outside closes without pasting' threetwoxy
press $open wait 400 $open wait 300 key 14 key 45 wait 200
check 'the shortcut closes the popup' threetwoxx
press key 14 key 14 key 45 key 21 wait 100
# It opens at 648,288, then at 208,68. After the second move it is at 664,288, left of the pointer.
press $open wait 400 key 108 move 200,60 wait 200 $open wait 400 move 260,224 wait 100 move 1000,500 wait 100 $open wait 400
press move 760,388 wait 200 click wait 500 move 640,360 wait 100
check 'the shortcut moves the popup to the pointer' threetwoxytwo
press key 14 key 14 key 14 wait 100
press $open wait 400 key 108 wait 100 down 28 wait 2000 up 28 wait 500
check 'a held Enter pastes once' threetwoxythree
dbus-send --session --print-reply --dest=org.kde.keyboard /Layouts org.kde.KeyboardLayouts.setLayout uint32:1 > /dev/null
sleep 0.3
press $open wait 400 key 108 wait 100 key 28 wait 500
check 'works while the Arabic layout is active' threetwoxythreetwo

dbus-send --session --print-reply --dest=org.kde.keyboard /Layouts org.kde.KeyboardLayouts.setLayout uint32:0 > /dev/null
press wait 300 key 29+30 key 28 wait 200 # start again on an empty second line
# The list is now: two three one filler205 ...
# "ne", then the cursor goes back to add the "o" in front.
press $open wait 400 key 49 key 18 key 105 key 105 key 24 wait 400 key 28 wait 500
check 'typing "one" finds it, after a correction at its start' one
press $open wait 400 key 44 key 18 key 48 key 19 key 19 wait 100 key 14 wait 500 key 28 wait 700
check 'finds a copy older than the latest 200, after a correction' onezebra
press $open wait 400 key 111 wait 300 key 28 wait 500
check 'Delete removes the latest copy' onezebraone
press $open wait 400 key 44 key 18 key 48 key 19 wait 500 key 28 wait 500 key 1 wait 200
check 'a removed copy is not found again' onezebraone
press $open wait 400 key 107 wait 200 key 28 wait 500
check 'a pinned copy older than the latest 200 is listed' 'onezebraoneold pin'
# The popup is at 648,288 and the button "Clear all" is at the right of the tabs.
press $open wait 400 key 108 key 108 key 108 wait 100 key 29+25 wait 200 move 936,311 wait 100 click wait 700 key 28 wait 500
check 'Clear all keeps the pinned copy' 'onezebraoneold pinthree'
count=$(busctl --user call io.github.MoatazTabl.Vstack /io/github/MoatazTabl/Vstack io.github.MoatazTabl.Vstack1 \
    Search su e 50 | cut -d' ' -f2)
[ "$count" = 1 ] && echo 'PASS the saved history was cleared too' || { echo "FAIL $count copies are left"; failed=1; }

press key 29+30 key 28 wait 200
printf 'def a(b):\n    c = b\n    return c' | wl-copy --type text/plain; sleep 0.5
latest=$(vstack Recent uu 0 1 | cut -d' ' -f3 | tr -d '"')
expect 'the app of a copy is known' 'a(ssx) 1 "*" "KWrite" *' "$(vstack Origins as 1 "$latest")"
# There is no room at the right of the list, so the preview is at 272,288.
press move 640,360 wait 100 $open wait 500 key 106 wait 900 move 340,383 wait 100 click wait 200 key 28 wait 500 move 640,360 wait 100
check 'a line picked in the preview is pasted alone' '    c = b'
printf 'https://example.com/a' | wl-copy; sleep 0.4
printf '#2F6FB0' | wl-copy; sleep 0.4
press $open wait 400 key 15 wait 400 key 28 wait 500
check 'an action pastes a colour as RGB' '    c = brgb(47, 111, 176)'
# With five copies the popup is at 648,368.
press $open wait 400 move 790,427 wait 100 click wait 400 move 640,360 wait 100 key 28 wait 500
check 'a tab only shows links' '    c = brgb(47, 111, 176)https://example.com/a'

drops() { grep -c 'drop at' ~/vstack.log; }
before=$(drops)
printf 'https://example.com/b' | wl-copy
press wait 150 key 45 wait 800
expect 'a copy shows a drop beside the pointer' "$((before + 1)) *drop at 646,362 *" "$(drops) $(grep 'drop at' ~/vstack.log | tail -n 1)"
check 'typing goes on while it falls' '    c = brgb(47, 111, 176)https://example.com/ax'
press $open wait 400 key 28 wait 600
expect 'pasting from the history shows none' $((before + 1)) "$(drops)"

history=~/.local/share/vstack/history.db
login() { # start again, like after a logout
    VSTACK_DEBUG=1 vstack-kde 2>> ~/vstack.log &
    kde=$!
    sleep 1.5
    printf 'put back' | wl-copy; sleep 0.3 # the first copy may be Plasma's
}
press $open wait 400 key 29+42+25 wait 200 key 1 wait 200 # Ctrl+Shift+P
before=$(drops)
printf 'hidden one' | wl-copy; sleep 0.5
expect 'a copy made while paused shows none' "$before" "$(drops)"
kill $kde; wait $kde 2> /dev/null; login
printf 'hidden two' | wl-copy; sleep 0.5
press $open wait 400 key 29+42+25 wait 200 key 1 wait 200
printf visible | wl-copy; sleep 0.5
expect 'copies made while paused are not saved, not after a restart either' 'a(ssa(uu)bas) 0' "$(vstack Search su hidden 9)"
expect 'copies are saved again after resuming' 'a(ssa(uu)bas) 1 *' "$(vstack Search su visible 9)"
kill $kde; wait $kde 2> /dev/null
echo $(($(date +%s) + 5)) > ~/.local/state/vstack/paused
login
printf 'hidden three' | wl-copy; sleep 5
printf 'pause over' | wl-copy; sleep 0.5
expect 'a pause ends by itself' 'a(ssa(uu)bas) 0 a(ssa(uu)bas) 1 *' "$(vstack Search su hidden 9) $(vstack Search su 'pause over' 9)"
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
expect 'it is done after the next login' 'a(ssa(uu)bas) 0' "$(vstack Search su unwanted 9)"
expect 'and nothing is left waiting' 'shortcut-taken welcomed' "$(ls ~/.local/state/vstack | xargs)"

# Give Meta+V back to KDE, like in System Settings. Vstack must not take it again at the next login.
accel setForeignShortcutKeys 'asa(ai)' 4 vstack open Vstack 'Open clipboard history' 1 4 $((0x10000059)) 0 0 0 > /dev/null
accel setForeignShortcutKeys 'asa(ai)' "${klipper[@]}" 1 4 $((0x10000056)) 0 0 0 > /dev/null
kill $kde; wait $kde 2> /dev/null; login
expect "KDE's own keeps Meta+V if the user wants that" "$meta_v" "$(accel shortcutKeys as "${klipper[@]}")"
expect 'and Vstack keeps the shortcut that was picked' "$meta_y" "$(accel shortcutKeys as 4 vstack open Vstack 'Open clipboard history')"

# Damage the file behind the daemon's back. The latest copies must end up in the new one.
printf before | wl-copy; sleep 0.6
printf 'this is no database, not at all' | dd of="$history" conv=notrunc status=none
rm -f "$history-wal" "$history-shm"
kill -9 "$(busctl --user status io.github.MoatazTabl.Vstack | sed -n 's/^PID=//p')"; sleep 0.3
printf after | wl-copy; sleep 1.5
expect 'a damaged file is kept' "$history" "$(ls ~/.local/share/vstack/history-damaged-1.db | sed 's/-damaged-1//')"
expect 'the new file has the older copies too' 'a(ssba(say)a(st)) *after*before*three*true*' "$(vstack Recent uu 0 20)"

if [ $failed = 1 ]; then tail -n 30 ~/vstack.log ~/kwin.log ~/kwrite.log | grep -v XKB-; fi
exit $failed
