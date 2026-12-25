#!/bin/bash
# Makes something to install from a release build, on Windows (with Git's bash) or macOS. Needs Qt's tools in PATH:
#     packaging/desktop/package.sh target/release/vstack[.exe] out
# Neither is signed by a known developer, so both systems warn when it is opened for the first time.
set -euo pipefail
cd "$(dirname "$0")/../.."
program=$1 out=$2
folder=${program%/*}
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)
rm -rf "$out"
mkdir -p "$out"
case "$(uname)" in
Darwin)
    app=$out/Toolbelt.app
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
    cp "$program" "$app/Contents/MacOS/Vstack"
    cp "$folder"/vstack-{update,net} "$app/Contents/MacOS/"
    cp assets/icons/vstack.icns "$app/Contents/Resources/"
    sed "s/@VERSION@/$version/" packaging/desktop/Info.plist > "$app/Contents/Info.plist"
    macdeployqt "$app" -qmldir=ui
    # Apple's processors only run what is signed, by anyone.
    codesign --force --sign - "$app/Contents/MacOS/vstack-update"
    codesign --force --sign - "$app/Contents/MacOS/vstack-net"
    codesign --force --deep --sign - "$app"
    codesign --verify --deep "$app"
    ditto -c -k --keepParent "$app" "$out/Vstack-$version-macos.zip"
    # The zip is for updates. This is easier for people.
    mkdir "$out/disk"
    ditto "$app" "$out/disk/Toolbelt.app"
    ln -s /Applications "$out/disk/Applications"
    hdiutil create -quiet -volname Toolbelt -srcfolder "$out/disk" -format UDZO "$out/Vstack-$version.dmg"
    rm -r "$out/disk"
    ;;
*)
    mkdir "$out/Vstack"
    cp "$program" "$out/Vstack/Vstack.exe"
    cp "$folder"/vstack-{update,net,traffic}.exe "$out/Vstack/"
    windeployqt --qmldir ui --no-translations --no-system-d3d-compiler --no-compiler-runtime "$out/Vstack/Vstack.exe"
    # What Microsoft's compiler needs. Not every computer has it.
    cp /c/Windows/System32/{vcruntime140,vcruntime140_1,msvcp140,msvcp140_1,msvcp140_2}.dll "$out/Vstack/"
    (cd "$out" && 7z a -bso0 "Vstack-$version-windows.zip" Vstack)
    ;;
esac
ls -l "$out"
