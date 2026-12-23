#!/bin/bash
# Makes the files for a GitHub release in dist/ at the repo root:
#   Drawer-macOS-<version>.dmg              the installer: Drawer.app, to drag to Applications
#   appcast.xml                             what copies of Drawer read to find this version, and update to it
#   Cropmark-Logi-Plugin-<version>.lplug4   the Logi Options+ plugin (if the .NET SDK and LogiPluginTool are installed)
#   SHA256SUMS.txt                          checksums for the installer and the plugin
# The version comes from macos/Resources/Info.plist (CFBundleShortVersionString).
# Needs the release keys in ~/.drawer-release or $DRAWER_KEYS (make-keys.sh made them, once).
# Usage: macos/scripts/release.sh
set -euo pipefail
cd "$(dirname "$0")/.."   # macos/
ROOT=".."
DIST="$ROOT/dist"

VERSION="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' Resources/Info.plist)"
STAGE="$DIST/stage"
KEYS="${DRAWER_KEYS:-$HOME/.drawer-release}"
for key in signing.p12 signing-password.txt update-key.txt; do   # before anything is deleted
    [[ -s "$KEYS/$key" ]] || { echo "No $key in $KEYS. Releases are signed with the keys scripts/make-keys.sh made."; exit 1; }
done
rm -rf "$DIST"
mkdir -p "$STAGE"

# Signed with a certificate of our own, the same for every release, so macOS sees an update as the same
# app and keeps its permissions. A personal Apple Development certificate isn't trusted on other Macs
# either, and it would put the certificate's name (an email address) inside the app.
# Built into dist/ so the macos/build/Drawer.app you use day to day keeps its signature and permissions.
OUT_DIR="$STAGE" CONFIG=release UNIVERSAL=1 UPDATES=1 scripts/with-signing.sh scripts/build.sh
CERTIFICATE="$(grep -v '^#' scripts/release-certificate.txt)"
codesign --verify --deep --strict -R "=identifier \"local.cropmark\" and certificate leaf = H\"$CERTIFICATE\"" "$STAGE/Drawer.app" \
    || { echo "Not signed with the certificate in scripts/release-certificate.txt: everyone would lose their permissions."; exit 1; }
scripts/make-dmg.sh "$STAGE/Drawer.app" "$DIST/Drawer-macOS-$VERSION.dmg"
scripts/make-appcast.sh "$STAGE/Drawer.app" "$DIST/Drawer-macOS-$VERSION.dmg" \
    "https://github.com/cch340/drawer/releases/download/v$VERSION/Drawer-macOS-$VERSION.dmg"

TOOLS="$HOME/.dotnet/tools"
export DOTNET_ROLL_FORWARD=Major  # LogiPluginTool targets .NET 10; let it run on a newer .NET
if command -v dotnet >/dev/null && [[ -x "$TOOLS/logiplugintool" ]]; then
    (
        cd "$ROOT/integrations/CropmarkPlugin"
        dotnet build -c Release -v quiet -nologo
        # The build links the plugin for development; keep using the installed copy instead.
        rm -f "$HOME/Library/Application Support/Logi/LogiPluginService/Plugins/CropmarkPlugin.link"
        "$TOOLS/logiplugintool" pack ./bin/Release "../../dist/Cropmark-Logi-Plugin-$VERSION.lplug4"
    )
else
    echo "Skipping the Logi plugin: needs the .NET SDK and LogiPluginTool."
fi

rm -rf "$STAGE"
# The plugin is missing when it was skipped (always on GitHub's machines).
(cd "$DIST" && shopt -s nullglob && shasum -a 256 Drawer-* Cropmark-* > SHA256SUMS.txt)
echo
echo "Release files for v$VERSION:"
ls -lh "$DIST"
