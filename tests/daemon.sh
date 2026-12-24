#!/bin/bash
# Test the extension's side of the daemon against a real one, in a throwaway session.
set -eu
cd "$(dirname "$0")/.."
PATH="$PATH:$HOME/.cargo/bin" cargo build -q --locked -p vstack-daemon
D=$(mktemp -d)
trap 'rm -rf --one-file-system "$D"' EXIT
export XDG_DATA_HOME="$D/data" XDG_STATE_HOME="$D/state"
mkdir -p "$XDG_DATA_HOME" "$XDG_STATE_HOME"
# A name of its own, so the test can stop this daemon and no other.
ln -s "$PWD/target/debug/vstack-daemon" "$D/daemon"
export VSTACK_DAEMON="$D/daemon"
dev/dbus-service.sh "$VSTACK_DAEMON"
timeout 90 dbus-run-session gjs -m tests/daemon.test.js
