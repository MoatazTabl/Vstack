#!/bin/bash
# Shared file layout for Arch and Ubuntu. Run from the checkout.
set -euo pipefail
desktop=$1 bin=$2 root=$3
name=io.github.MoatazTabl.Vstack
share=$root/usr/share
units=$root/usr/lib/systemd
install -Dm755 "$bin"/vstack-{daemon,net,traffic} "$bin/vstack-$desktop" -t "$root/usr/bin"
install -Dm644 packaging/"$name".service -t "$share/dbus-1/services"
install -Dm644 packaging/vstack-{daemon,net,share@}.service "packaging/vstack-$desktop.service" -t "$units/user"
install -d "$units/user/graphical-session.target.wants"
ln -s "../vstack-$desktop.service" -t "$units/user/graphical-session.target.wants"
install -Dm644 packaging/vstack-traffic{.socket,@.service} -t "$units/system"
install -Dm644 assets/icons/vstack.svg "$share/icons/hicolor/scalable/apps/$name.svg"
install -Dm644 assets/icons/vstack-tray-paused.svg "$share/icons/hicolor/symbolic/apps/$name-paused-symbolic.svg"
if [[ $desktop == gnome ]]; then
    install -Dm644 packaging/gnome/"$name".Toolbelt.service -t "$share/dbus-1/services"
    install -Dm644 packaging/gnome/"$name".desktop -t "$share/applications"
    install -Dm644 assets/icons/vstack-symbolic.svg "$share/icons/hicolor/symbolic/apps/$name-symbolic.svg"
    install -Dm644 extension/{*.js,metadata.json} -t "$share/gnome-shell/extensions/vstack@moataztabl.github.io"
    install -Dm644 extension/schemas/*.gschema.xml -t "$share/glib-2.0/schemas"
else
    install -Dm644 packaging/"$name".desktop -t "$share/applications"
    install -Dm644 assets/icons/vstack-tray.svg "$share/icons/hicolor/symbolic/apps/$name-symbolic.svg"
fi
