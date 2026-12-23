#!/bin/bash
# Builds the Swift package and wraps it into macos/build/Drawer.app.
# Usage: macos/scripts/build.sh [run]   (works from any folder)
#   CONFIG=debug      faster-compiling debug build
#   UNIVERSAL=1       for Apple silicon and Intel Macs (this Mac's kind only otherwise)
#   OUT_DIR=<folder>  put the app somewhere other than build/
#   SIGN_IDENTITY=-   ad-hoc signature instead of your Apple Development certificate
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
cp Resources/Info.plist "$APP/Contents/Info.plist"
mkdir -p "$APP/Contents/Resources"
[[ -f Resources/AppIcon.icns ]] && cp Resources/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
# Sign with a stable identity so macOS keeps the Screen Recording permission
# across rebuilds. Override with SIGN_IDENTITY=<hash or name>; falls back to ad-hoc.
if [[ -z "${SIGN_IDENTITY:-}" ]]; then
    SIGN_IDENTITY="$(security find-identity -v -p codesigning 2>/dev/null \
        | grep "Apple Development" | grep -v CSSMERR | head -1 | awk '{print $2}')"
fi
SIGN_IDENTITY="${SIGN_IDENTITY:--}"
codesign --force --sign "$SIGN_IDENTITY" "$APP"

echo "Built $APP (signed with: $SIGN_IDENTITY)"

if [[ "${1:-}" == "run" ]]; then
    pkill -x "$APP_NAME" || true
    pkill -x Cropmark || true   # the app's name before it became Drawer
    open "$APP"
fi
