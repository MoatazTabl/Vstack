#!/bin/bash
# Ubuntu 26.04. Build the chosen desktop and the shared programs first.
set -euo pipefail
cd "$(dirname "$0")/.."
desktop=$1
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)
arch=$(dpkg --print-architecture)
case "$desktop" in
    gnome)
        package=vstack
        conflict=vstack-kde
        depends='gnome-shell (>= 50), gnome-shell (<< 52), xwayland, libglib2.0-bin'
        ;;
    kde)
        package=vstack-kde
        conflict=vstack
        depends='kwin-wayland (>= 4:6.4), kglobalacceld, libkf6guiaddons6, libkf6windowsystem6, liblayershellqtinterface6, libqt6dbus6'
        ;;
    *) exit 2 ;;
esac
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
bash packaging/linux.sh "$desktop" target/release "$root"
install -Dm644 ui/fonts/*-LICENSE.txt -t "$root/usr/share/doc/$package"
mkdir -p "$root/DEBIAN" target/packages
cat > "$root/DEBIAN/control" <<EOF
Package: $package
Version: $version
Architecture: $arch
Maintainer: Vstack <72668544+MoatazTabl@users.noreply.github.com>
Homepage: https://github.com/MoatazTabl/Vstack
Section: utils
Priority: optional
Conflicts: $conflict
Depends: $depends, systemd, curl, zip, libc6 (>= 2.43), libstdc++6, libqt6core6t64 (>= 6.10), libqt6gui6, libqt6qml6, libqt6quick6, qt6-wayland, qt6-svg-plugins, qml6-module-qtquick, qml6-module-qtquick-shapes, qml6-module-qtqml-workerscript
Description: Clipboard history for $desktop on Wayland
 Search, preview and paste from the keyboard, with optional network and system pages.
EOF
cat > "$root/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
if [ -d /run/systemd/system ]; then
    systemctl daemon-reload
    if systemctl is-active --quiet vstack-traffic.socket; then
        systemctl restart vstack-traffic.socket
    fi
fi
EOF
cat > "$root/DEBIAN/prerm" <<'EOF'
#!/bin/sh
set -e
if [ "$1" = remove ] && [ -d /run/systemd/system ]; then
    systemctl disable --now vstack-traffic.socket
    systemctl stop 'vstack-traffic@*.service'
fi
EOF
cat > "$root/DEBIAN/postrm" <<'EOF'
#!/bin/sh
set -e
if [ "$1" = remove ] && [ -d /run/systemd/system ]; then
    systemctl daemon-reload
fi
EOF
chmod 755 "$root"/DEBIAN/{postinst,prerm,postrm}
chmod 755 "$root"
dpkg-deb --root-owner-group --build "$root" "target/packages/$package-${version}-ubuntu-26.04-$arch.deb"
