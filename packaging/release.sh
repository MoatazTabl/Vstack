#!/bin/bash
# Makes the files of a release from what CI built. Used by .github/workflows/release.yml, on Arch Linux:
#
#     packaging/release.sh <folder with the zips and packages> <secret key>
#
# It adds the repository for pacman, what Vstack updates itself with, the checksums, and `notes.md` beside the
# folder. The password of the key is in VSTACK_KEY_PASSWORD.
set -euo pipefail
cd "$(dirname "$0")/.."
out=$(realpath "$1") secret=$(realpath "$2")
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)

for file in "Vstack-$version-windows.zip" "Vstack-$version-macos.zip" "Vstack-$version-Setup.exe" \
    "Vstack-$version.dmg" "vstack-$version-ubuntu-26.04-amd64.deb" "vstack-kde-$version-ubuntu-26.04-amd64.deb"; do
    [ -e "$out/$file" ] || { echo "There is no $file." >&2; exit 1; }
done
(cd "$out" && repo-add -q vstack.db.tar.gz ./*.pkg.tar.zst)
# A release can't have links, so they become files.
for name in vstack.db vstack.files; do
    rm -f "$out/$name"
    mv "$out/$name.tar.gz" "$out/$name"
done
rm -f "$out"/*.old
cargo run --quiet --locked -p vstack-update --example release -- sign "$secret" "$version" "$out"
(cd "$out" && sha256sum -- * > ../SHA256SUMS && mv ../SHA256SUMS .)
packaging/notes.sh "$version" > "$(dirname "$out")/notes.md"
ls -l "$out"
