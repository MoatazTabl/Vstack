#!/bin/sh -e
# Let D-Bus start the given daemon in a throwaway session. Needs XDG_DATA_HOME.
mkdir -p "$XDG_DATA_HOME/dbus-1/services"
sed "s|/usr/bin/vstack-daemon|$1|; /^SystemdService/d" "$(dirname "$0")/../packaging/io.github.MoatazTabl.Vstack.service" \
    > "$XDG_DATA_HOME/dbus-1/services/io.github.MoatazTabl.Vstack.service"
