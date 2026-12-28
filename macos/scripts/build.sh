#!/bin/bash
# Builds the Swift package and wraps it into macos/build/Drawer.app.
# Usage: macos/scripts/build.sh [run]   (works from any folder)
#   CONFIG=debug      faster-compiling debug build
#   UNIVERSAL=1       for Apple silicon and Intel Macs (this Mac's kind only otherwise)
#   OUT_DIR=<folder>  put the app somewhere other than build/
#   SIGN_IDENTITY=-   ad-hoc signature instead of your Apple Development certificate
#   SIGN_KEYCHAIN=<file>  the keychain that identity is in (with-signing.sh)
#   DRAWER_GOOGLE_CLIENT  what sync signs in to Google with (docs/modules/sync.md); otherwise
#                     ~/.drawer-google/client.json. Without either, the app can't sync.
#   UPDATES=1         the app updates itself from GitHub's releases (release.sh; not for builds of your own)
set -euo pipefail
cd "$(dirname "$0")/.."

APP_NAME="Drawer"
CONFIG="${CONFIG:-release}"

BUILD=(swift build -c "$CONFIG")
[[ -n "${UNIVERSAL:-}" ]] && BUILD+=(--arch arm64 --arch x86_64)
"${BUILD[@]}"
BIN_DIR="$("${BUILD[@]}" --show-bin-path)"

OUT_DIR="${OUT_DIR:-build}"
APP="$OUT_DIR/$APP_NAME.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS"
cp "$BIN_DIR/$APP_NAME" "$APP/Contents/MacOS/$APP_NAME"
# Xcode 27.2 marks a package's program as made with the SDK of the oldest macOS it runs on, and macOS then
# gives it that one's look. Mark it like the releases from GitHub's Xcode, which does this right.
if otool -l "$APP/Contents/MacOS/$APP_NAME" | grep '^ *sdk 14\.' > /dev/null; then
    xcrun vtool -set-build-version macos 14.0 26.5 -replace -output "$APP/Contents/MacOS/$APP_NAME" "$APP/Contents/MacOS/$APP_NAME"
fi
cp Resources/Info.plist "$APP/Contents/Info.plist"
# A release would replace a build of your own with one signed differently, and its permissions would go.
[[ -n "${UPDATES:-}" ]] || /usr/libexec/PlistBuddy -c "Delete :SUFeedURL" "$APP/Contents/Info.plist"
mkdir -p "$APP/Contents/Frameworks"
ditto "$BIN_DIR/Sparkle.framework" "$APP/Contents/Frameworks/Sparkle.framework"
# Only sandboxed apps use these; the headers are for compiling.
for part in XPCServices Headers PrivateHeaders Modules; do
    rm -rf "$APP/Contents/Frameworks/Sparkle.framework/$part" "$APP/Contents/Frameworks/Sparkle.framework/Versions/B/$part"
done
mkdir -p "$APP/Contents/Resources"
[[ -f Resources/AppIcon.icns ]] && cp Resources/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
# Never in the source, and never printed: the repo is public.
CLIENT="$APP/Contents/Resources/google-client.json"
if [[ -n "${DRAWER_GOOGLE_CLIENT:-}" ]]; then
    printf %s "$DRAWER_GOOGLE_CLIENT" > "$CLIENT"
elif [[ -f "$HOME/.drawer-google/client.json" ]]; then
    cp "$HOME/.drawer-google/client.json" "$CLIENT"
else
    echo "No Google client: this copy can't sync (docs/modules/sync.md)."
fi
if [[ -f "$CLIENT" ]]; then
    chmod 644 "$CLIENT"
    [[ -n "$(plutil -extract installed.client_id raw -o - "$CLIENT" 2>/dev/null)" ]] || { echo "The Google client isn't a Desktop app's JSON file."; exit 1; }
fi
# Sign with a stable identity so macOS keeps the Screen Recording permission
# across rebuilds. Override with SIGN_IDENTITY=<hash or name>; falls back to ad-hoc.
if [[ -z "${SIGN_IDENTITY:-}" ]]; then
    SIGN_IDENTITY="$(security find-identity -v -p codesigning 2>/dev/null \
        | grep "Apple Development" | grep -v CSSMERR | head -1 | awk '{print $2}')"
fi
SIGN_IDENTITY="${SIGN_IDENTITY:--}"
SIGN=(codesign --force --sign "$SIGN_IDENTITY")
[[ -n "${SIGN_KEYCHAIN:-}" ]] && SIGN+=(--keychain "$SIGN_KEYCHAIN")
SPARKLE="$APP/Contents/Frameworks/Sparkle.framework"
"${SIGN[@]}" "$SPARKLE/Versions/B/Autoupdate"   # from the inside out
"${SIGN[@]}" "$SPARKLE/Versions/B/Updater.app"
"${SIGN[@]}" "$SPARKLE"
"${SIGN[@]}" "$APP"

echo "Built $APP (signed with: $SIGN_IDENTITY)"

if [[ "${1:-}" == "run" ]]; then
    pkill -x "$APP_NAME" || true
    pkill -x Cropmark || true   # the app's name before it became Drawer
    open "$APP"
fi
