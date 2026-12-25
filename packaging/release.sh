#!/bin/bash
# Makes the files of a release, on Arch Linux. It uploads nothing:
#
#     packaging/release.sh <secret key> <GPG key> <folder with the zips for Windows and macOS> <out>
#
# The first key signs what Vstack updates itself with, see crates/update/examples/release.rs. The GPG key signs what
# pacman updates. Both stay on this computer. The zips are what CI made from the same commit. Without them the release
# is only for Linux, and Vstack on other systems finds no update.
set -euo pipefail
cd "$(dirname "$0")/.."
secret=$(realpath "$1") gpg=$2 zips=$(realpath "$3") out=$(realpath -m "$4")
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)

if [ -n "$(git status --porcelain --untracked-files=no)" ]; then
    echo 'There are changes that are not committed.' >&2
    exit 1
fi
if [ -e "$out" ] && [ -n "$(ls -A "$out")" ]; then
    echo "$out has something in it already." >&2
    exit 1
fi
mkdir -p "$out"

for folder in ${PACKAGES:-arch-kde arch}; do
    # Without --syncdeps and with --nodeps, because KDE and GNOME are rarely both here.
    (cd packaging/$folder && PKGDEST=$out makepkg --force --nodeps --sign --key "$gpg")
done
(cd "$out" && repo-add --sign --key "$gpg" vstack.db.tar.gz ./*.pkg.tar.zst)
# A release can't have links, so they become files.
for name in vstack.db vstack.files; do
    rm -f "$out/$name" "$out/$name.sig"
    mv "$out/$name.tar.gz" "$out/$name"
    mv "$out/$name.tar.gz.sig" "$out/$name.sig"
done
rm -f "$out"/*.old "$out"/*.old.sig
gpg --armor --export "$gpg" > "$out/vstack.asc"

for system in windows macos; do
    zip=$zips/Vstack-$version-$system.zip
    if [ -e "$zip" ]; then cp "$zip" "$out/"; else echo "Without $system: there is no $zip" >&2; fi
done
cargo run --quiet --locked -p vstack-update --example release -- sign "$secret" "$version" "$out"

ls -l "$out"
echo "Upload all of these to a new release v$version of the repository Vstack, and mark it as the latest."
