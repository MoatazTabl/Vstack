#!/bin/bash
# Tries Toolbelt.app like a user would, with a history of its own: tests/desktop/mac.sh out/Toolbelt.app pictures
# It fills the clipboard and presses keys, so don't use the Mac meanwhile. Pressing keys needs the permission for
# Accessibility. Without it, those checks are skipped. Pictures of the screen go to the second folder.
set -u
app=$1 pictures=$2 failed=0
export HOME=$(mktemp -d)
folder="$HOME/Library/Application Support/Vstack"
mkdir -p "$folder" "$pictures"
echo 1 > "$folder/welcomed" # the first start only gets in the way
log=$HOME/log.txt
start() {
    VSTACK_DEBUG=1 QT_FORCE_STDERR_LOGGING=1 "$app/Contents/MacOS/Vstack" 2>> "$log" & vstack=$!
    sleep 4
}
trap 'kill $vstack 2> /dev/null' EXIT
check() { # name, what it should be, what it is
    if [ "$2" = "$3" ]; then echo "PASS $1"; else echo "FAIL $1: '$3', not '$2'"; failed=1; fi
}
saved() { sqlite3 "$folder/history.db" "SELECT $1 FROM items ${2:-}"; }
key() { osascript -e "tell application \"System Events\" to key code $1 ${2:-}" 2>&1; }

can_press=
start
check "it runs" yes "$(kill -0 $vstack 2> /dev/null && echo yes)"
for text in "first copy" zebra "مرحبا" "last copy"; do
    printf %s "$text" | LC_ALL=en_US.UTF-8 pbcopy
    sleep 0.8
done
check "copies are saved" "4" "$(saved 'count(*)')"
check "Arabic too" "1" "$(saved 'count(*)' "WHERE text = 'مرحبا'")"
osascript -l JavaScript -e 'ObjC.import("AppKit"); const p = $.NSPasteboard.generalPasteboard; p.clearContents;
    p.setStringForType("a password", "public.utf8-plain-text"); p.setStringForType("", "org.nspasteboard.ConcealedType")' > /dev/null
sleep 1
check "copies marked as secret are not saved" "4" "$(saved 'count(*)')"
osascript -e "set the clipboard to (read (POSIX file \"$PWD/assets/icons/vstack-1024.png\") as «class PNGf»)"
sleep 2
check "a picture is saved" "Image 1024 × 1024" "$(saved text "WHERE text LIKE 'Image%'")"
image=$(sqlite3 "$folder/history.db" "SELECT file FROM large WHERE mime = 'image/png'")
check "PNG bytes survive the copy" yes "$(cmp -s assets/icons/vstack-1024.png "$folder/history.files/$image" && echo yes)"

if answer=$(key 63) && [ -z "$answer" ]; then
    can_press=yes
    open -a TextEdit
    sleep 3
    key 45 "using command down" # a new document
    sleep 2
    for _ in 1 2 3 4 5; do
        key 9 "using {control down, command down}"
        sleep 1
        [ -f "$pictures/popup.png" ] || screencapture -x "$pictures/popup.png"
        key 53 # Esc
        sleep 0.7
    done
    check "Control+Command+V opens the popup" yes "$(grep -q 'popup drawn' "$log" && echo yes)"
    osascript -e 'tell application "System Events" to keystroke "v" using {control down, command down}'
    sleep 1
    osascript -e 'tell application "System Events" to keystroke "zebar"'
    sleep 1
    key 36 # Enter
    sleep 2
    screencapture -x "$pictures/pasted.png"
    check "what was picked is on the clipboard" zebra "$(pbpaste)"
    pasted=$(osascript -e 'tell application "System Events" to value of text area 1 of scroll area 1 of window 1 of process "TextEdit"' 2>&1)
    check "and in the window from before" zebra "$pasted"
    osascript -e 'tell application "TextEdit" to quit saving no' > /dev/null 2>&1
else
    echo "SKIP keys: ${answer:-not allowed}"
fi

kill $vstack
wait $vstack 2> /dev/null
start
check "the history is still there after a restart" "1" "$(saved 'count(*)' "WHERE text = 'first copy'")"
# Every design has drawings of its own, that this Qt has to understand.
opened=$(grep -c 'popup drawn' "$log")
for design in ${can_press:+liquid minimal retro terminal edgerunner paper bold vstack}; do
    kill $vstack
    wait $vstack 2> /dev/null
    echo "{\"design\": \"$design\", \"theme\": \"light\"}" > "$folder/settings.json"
    start
    before=$(grep -c 'popup drawn' "$log")
    key 9 "using {control down, command down}"
    sleep 1.5
    screencapture -x "$pictures/$design.png"
    check "the design $design opens" $((before + 1)) "$(grep -c 'popup drawn' "$log")"
    key 53 > /dev/null
    sleep 0.5
done
check "no design has a mistake" "" "$(grep -E 'qrc:/|[Ss]hader' "$log")"
check "no errors in the log" "" "$(grep -E "Error|error|can't" "$log")"
sed -n 's/.*popup drawn after \([0-9.]*\) ms/\1/p' "$log" | head -n "$opened" | sort -n |
    awk '{ all[NR] = $1 } END { if (NR) print "The popup was drawn after " all[int((NR + 1) / 2)] " ms (median of " NR ", slowest " all[NR] " ms)" }'
[ $failed = 0 ] || cat "$log"
exit $failed
