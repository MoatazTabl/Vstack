#!/bin/bash
# Drive Vstack in headless GNOME Shells with throwaway settings. Usage: run.sh [output folder]
set -eu
cd "$(dirname "$0")/../.."

if [ $# -lt 2 ]; then
    out="${1:-$(mktemp -d)}"
    glib-compile-schemas --strict extension/schemas
    PATH="$PATH:$HOME/.cargo/bin" cargo build -q --release --locked -p vstack-daemon -p vstack-gnome
    failed=0
    "$0" "$out" corners & a=$!
    "$0" "$out" behaviour & b=$!
    "$0" "$out" scaled & c=$!
    "$0" "$out" clipboard & d=$!
    "$0" "$out" daemon & e=$!
    "$0" "$out" order & f=$!
    "$0" "$out" look & g=$!
    "$0" "$out" window & h=$!
    wait $a || failed=1
    wait $b || failed=1
    wait $c || failed=1
    wait $d || failed=1
    wait $e || failed=1
    wait $f || failed=1
    wait $g || failed=1
    wait $h || failed=1
    "$0" "$out" latency || failed=1  # alone, so nothing else skews the timing
    echo "output: $out"
    exit $failed
fi

unset DISPLAY WAYLAND_DISPLAY XAUTHORITY
export E2E_PART="$2" E2E_OUT="$1/$2"
mkdir -p "$E2E_OUT"
rm -f "$E2E_OUT"/{done,started,app.json,term-*}
D=$(mktemp -d)
cleanup() {
    fusermount3 -qu "$D/run/doc" 2>/dev/null || true
    rm -rf --one-file-system "$D"
}
trap cleanup EXIT
export XDG_CONFIG_HOME="$D/config" XDG_DATA_HOME="$D/data" XDG_CACHE_HOME="$D/cache" XDG_STATE_HOME="$D/state" XDG_RUNTIME_DIR="$D/run"
mkdir -p "$XDG_CONFIG_HOME" "$XDG_DATA_HOME/gnome-shell/extensions" "$XDG_CACHE_HOME" "$XDG_STATE_HOME"
mkdir -m 700 "$XDG_RUNTIME_DIR"
ln -s "/run/user/$(id -u)/systemd" "$XDG_RUNTIME_DIR/systemd"  # Ptyxis starts its shell through systemd
ln -s "$PWD/extension" "$XDG_DATA_HOME/gnome-shell/extensions/vstack@moataztabl.github.io"
ln -s "$PWD/tests/e2e" "$XDG_DATA_HOME/gnome-shell/extensions/vstack-e2e@local"
dev/dbus-service.sh "$D/daemon"
ln -s "$PWD/target/release/vstack-daemon" "$D/daemon"  # a test takes this link away to keep the daemon down
export E2E_DAEMON="$D/daemon"
mkdir -p "$XDG_DATA_HOME/applications"
sed "s|/usr/bin|$PWD/target/release|" packaging/gnome/io.github.MoatazTabl.Vstack.desktop \
    > "$XDG_DATA_HOME/applications/io.github.MoatazTabl.Vstack.desktop"
dbus-run-session bash -c '
    gsettings set org.gnome.shell enabled-extensions "[\"vstack@moataztabl.github.io\", \"vstack-e2e@local\"]"
    gsettings set org.gnome.shell welcome-dialog-last-shown-version 999
    gsettings set org.gnome.Terminal.Legacy.Settings always-check-default-terminal false || true
    if [ "$E2E_PART" != corners ]; then  # corners keeps the defaults of a fresh account
        gsettings set org.gnome.desktop.interface color-scheme prefer-dark
        gsettings set org.gnome.desktop.interface font-name "Ubuntu Sans 11"
    fi
    [ "$E2E_PART" = clipboard ] || [ "$E2E_PART" = order ] || no_x11=--no-x11  # the clipboard helper needs Xwayland
    gsettings set org.gnome.desktop.input-sources sources "[(\"xkb\", \"us\"), (\"xkb\", \"ara\")]"
    gnome-shell --headless --wayland ${no_x11:-} --virtual-monitor 1920x1080 --virtual-monitor 1920x1080 &
    pid=$!
    if [ "$E2E_PART" = scaled ]; then
        for _ in $(seq 100); do
            [ -e "$E2E_OUT/started" ] && break
            sleep 0.2
        done
        for _ in $(seq 20); do
            gdctl set --layout-mode logical \
                --logical-monitor --primary --monitor Meta-0 --scale 1.5 \
                --logical-monitor --monitor Meta-1 --right-of Meta-0 && break
            sleep 0.2
        done
    fi
    for _ in $(seq 200); do
        [ -e "$E2E_OUT/done" ] && break
        kill -0 $pid 2>/dev/null || break
        sleep 0.2
    done
    kill $pid 2>/dev/null; wait $pid || true
' > "$E2E_OUT/log.txt" 2>&1 || true
grep -E "E2E|[Vv]stack.*(rror|arning)|JS ERROR" "$E2E_OUT/log.txt" | sed "s/^/[$E2E_PART] /" || true
grep -q ^PASS "$E2E_OUT/done"
