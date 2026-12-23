#!/bin/sh -e
# Try Vstack in a separate GNOME Shell window, with settings kept apart from yours.
cd "$(dirname "$0")/.."
D="${XDG_CACHE_HOME:-$HOME/.cache}/vstack-devkit"
export XDG_CONFIG_HOME="$D/config" XDG_DATA_HOME="$D/data" XDG_CACHE_HOME="$D/cache" XDG_STATE_HOME="$D/state"
mkdir -p "$XDG_CONFIG_HOME" "$XDG_DATA_HOME/gnome-shell/extensions" "$XDG_CACHE_HOME" "$XDG_STATE_HOME"
glib-compile-schemas --strict extension/schemas
PATH="$PATH:$HOME/.cargo/bin" cargo build --release --locked -p vstack-daemon
dev/dbus-service.sh "$PWD/target/release/vstack-daemon"
ln -sfn "$PWD/extension" "$XDG_DATA_HOME/gnome-shell/extensions/vstack@moataztabl.github.io"
# GTK's default renderer scrambles the devkit window on some GPUs (seen with nouveau).
export GSK_RENDERER="${GSK_RENDERER:-gl}"
exec dbus-run-session sh -c '
    gsettings set org.gnome.shell enabled-extensions "[\"vstack@moataztabl.github.io\"]"
    gsettings set org.gnome.shell welcome-dialog-last-shown-version 999
    exec gnome-shell --devkit --wayland'
