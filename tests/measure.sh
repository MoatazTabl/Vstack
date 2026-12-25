#!/bin/bash
# Measures what Vstack needs while nothing is visible, for the limits in ROADMAP.md: tests/measure.sh path/to/vstack [seconds]
# On macOS, or on KDE with the path of vstack-kde. It has a history of its own, and presses no keys.
# MODULES=none starts it with every module off. How fast the popup opens is measured by tests/desktop/mac.sh.
set -eu
program=$1 seconds=${2:-30}
home=$(mktemp -d)
vstack=
trap '[ -z "$vstack" ] || { kill $vstack; wait $vstack; } 2> /dev/null || true; rm -rf "$home"' EXIT
if [ "$(uname)" = Darwin ]; then
    folder="$home/Library/Application Support/Vstack" settings="$home/Library/Application Support/Vstack"
else
    folder="$home/state/vstack" settings="$home/config/vstack"
    export XDG_STATE_HOME="$home/state" XDG_CONFIG_HOME="$home/config" XDG_DATA_HOME="$home/data"
fi
mkdir -p "$folder" "$settings"
echo 1 > "$folder/welcomed" # the first start only gets in the way
[ "${MODULES:-}" != none ] || echo '{"modules": {"clipboard": false}}' > "$settings/settings.json"

# Of all its processor time so far, in hundredths of a second.
used() { ps -o time= -p $vstack | awk -F'[:.]' '{ if (NF == 3 && /\./) print ($1 * 60 + $2) * 100 + $3; else print ($1 * 3600 + $2 * 60 + $3) * 100 }'; }
memory() { # in MB, with shared parts split between those that use them
    if [ "$(uname)" = Darwin ]; then
        footprint -p $vstack | awk '/Footprint:/ { for (i = 1; i < NF; i++) if ($i == "Footprint:") { v = $(i + 1); u = $(i + 2) } } END { print (u == "KB" ? v / 1024 : u == "GB" ? v * 1024 : v) }'
    else
        awk '/^Pss:/ { print $2 / 1024 }' /proc/$vstack/smaps_rollup
    fi
}
threads() { if [ "$(uname)" = Darwin ]; then ps -M -p $vstack | tail -n +2 | wc -l; else ls /proc/$vstack/task | wc -l; fi; }

HOME="$home" "$program" 2> "$home/log" & vstack=$!
sleep 8 # the start is not what is measured
kill -0 $vstack 2> /dev/null || { cat "$home/log"; exit 1; }
before=$(used)
sleep "$seconds"
after=$(used)
awk -v used=$((after - before)) -v seconds="$seconds" -v memory="$(memory)" -v threads="$(threads)" 'BEGIN {
    printf "processor  %.2f%% of one core over %d s\nmemory     %.1f MB\nthreads    %d\n", used / seconds, seconds, memory, threads }'
