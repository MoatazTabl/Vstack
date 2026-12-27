#!/bin/bash
# Makes something to install from a release build, on Windows (with Git's bash) or macOS. Needs Qt's tools in PATH:
#     packaging/desktop/package.sh target/release/vstack[.exe] out
# Without release credentials the builds are for testing.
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
    if [[ -n ${MAC_CERTIFICATE:-} ]]; then
        : "${MAC_CERTIFICATE_PASSWORD:?}" "${APPLE_ID:?}" "${APPLE_TEAM_ID:?}" "${APPLE_APP_PASSWORD:?}"
        keychain="$RUNNER_TEMP/vstack.keychain"
        password=$(openssl rand -hex 24)
        trap 'rm -f "$RUNNER_TEMP/vstack.p12"; security delete-keychain "$keychain"' EXIT
        security create-keychain -p "$password" "$keychain"
        security unlock-keychain -p "$password" "$keychain"
        security list-keychains -d user -s "$keychain"
        printf '%s' "$MAC_CERTIFICATE" | base64 -D > "$RUNNER_TEMP/vstack.p12"
        security import "$RUNNER_TEMP/vstack.p12" -k "$keychain" -P "$MAC_CERTIFICATE_PASSWORD" -T /usr/bin/codesign
        rm "$RUNNER_TEMP/vstack.p12"
        security set-key-partition-list -S apple-tool:,apple: -s -k "$password" "$keychain"
        identity="Developer ID Application"
        signing=(--options runtime --timestamp)
        notarize() {
            xcrun notarytool submit "$1" --apple-id "$APPLE_ID" --team-id "$APPLE_TEAM_ID" \
                --password "$APPLE_APP_PASSWORD" --wait
        }
    else
        identity=-
        signing=()
    fi
    codesign --force --sign "$identity" "${signing[@]}" "$app/Contents/MacOS/vstack-update"
    codesign --force --sign "$identity" "${signing[@]}" "$app/Contents/MacOS/vstack-net"
    codesign --force --deep --sign "$identity" "${signing[@]}" "$app"
    codesign --verify --deep "$app"
    if [[ $identity != - ]]; then
        ditto -c -k --keepParent "$app" "$out/notarize.zip"
        notarize "$out/notarize.zip"
        xcrun stapler staple "$app"
        rm "$out/notarize.zip"
    fi
    ditto -c -k --keepParent "$app" "$out/Vstack-$version-macos.zip"
    # The zip is for updates. This is easier for people.
    mkdir "$out/disk"
    ditto "$app" "$out/disk/Toolbelt.app"
    ln -s /Applications "$out/disk/Applications"
    hdiutil create -quiet -volname Toolbelt -srcfolder "$out/disk" -format UDZO "$out/Vstack-$version.dmg"
    if [[ $identity != - ]]; then
        codesign --sign "$identity" --timestamp "$out/Vstack-$version.dmg"
        notarize "$out/Vstack-$version.dmg"
        xcrun stapler staple "$out/Vstack-$version.dmg"
    fi
    rm -r "$out/disk"
    ;;
*)
    sign_windows() {
        if [[ -n ${WINDOWS_SIGNER:-} ]]; then
            MSYS2_ARG_CONV_EXCL='*' signtool.exe sign /sha1 "$WINDOWS_SIGNER" /fd SHA256 \
                /tr http://timestamp.digicert.com /td SHA256 "$@"
        fi
    }
    mkdir "$out/Vstack"
    cp "$program" "$out/Vstack/Vstack.exe"
    cp "$folder"/vstack-{update,net,traffic}.exe "$out/Vstack/"
    windeployqt --qmldir ui --no-translations --no-system-d3d-compiler --no-compiler-runtime "$out/Vstack/Vstack.exe"
    # What Microsoft's compiler needs. Not every computer has it.
    cp /c/Windows/System32/{vcruntime140,vcruntime140_1,msvcp140,msvcp140_1,msvcp140_2}.dll "$out/Vstack/"
    sign_windows "$out"/Vstack/*.exe
    (cd "$out" && 7z a -bso0 "Vstack-$version-windows.zip" Vstack)
    installer=$PWD/packaging/desktop/windows.nsi
    (cd "$out" && makensis -WX -NOCD "-DVERSION=$version" "$(cygpath -w "$installer")")
    sign_windows "$out/Vstack-$version-Setup.exe"
    ;;
esac
ls -l "$out"
