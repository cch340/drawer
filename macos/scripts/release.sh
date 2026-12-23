#!/bin/bash
# Makes the files for a GitHub release in dist/ at the repo root:
#   Drawer-macOS-<version>.dmg              the installer: Drawer.app, to drag to Applications
#   Cropmark-Logi-Plugin-<version>.lplug4   the Logi Options+ plugin (if the .NET SDK and LogiPluginTool are installed)
#   SHA256SUMS.txt                          checksums for both
# The version comes from macos/Resources/Info.plist (CFBundleShortVersionString).
# Usage: macos/scripts/release.sh
set -euo pipefail
cd "$(dirname "$0")/.."   # macos/
ROOT=".."
DIST="$ROOT/dist"

VERSION="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' Resources/Info.plist)"
STAGE="$DIST/stage"
rm -rf "$DIST"
mkdir -p "$STAGE"

# Ad-hoc signature for downloads. A personal Apple Development certificate isn't trusted
# on other Macs anyway, and it would put the certificate's name (an email address) inside the app.
# Built into dist/ so the macos/build/Drawer.app you use day to day keeps its signature and permissions.
OUT_DIR="$STAGE" SIGN_IDENTITY=- CONFIG=release UNIVERSAL=1 scripts/build.sh
scripts/make-dmg.sh "$STAGE/Drawer.app" "$DIST/Drawer-macOS-$VERSION.dmg"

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
