#!/bin/bash
# Checks updating for real: an old copy finds a new one, downloads, checks and installs it, and it opens.
# Then that a changed download, a changed list and another key are refused.
# Usage: macos/scripts/check-updater.sh   (about a minute; opens no windows)
# Everything is made for the check: a copy with its own bundle ID, keys and folder, and a "new version"
# that's only a stand-in. The real Drawer, its settings and the release keys aren't touched.
set -euo pipefail
cd "$(dirname "$0")/.."
ID=local.drawer.updatecheck
PORT="${PORT:-8765}"
W="$(cd "$(mktemp -d)" && pwd -P)"
export DRAWER_KEYS="$W/keys"
LSREGISTER=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
finish() {
    [[ -n "${SERVER:-}" ]] && { kill "$SERVER"; wait "$SERVER"; } 2>/dev/null || true
    "$LSREGISTER" -u "$W/installed/Drawer.app" 2>/dev/null || true
    defaults delete $ID 2>/dev/null || true
    rm -rf "$HOME/Library/Caches/local.drawer.updatecheck" "$HOME/Library/HTTPStorages/local.drawer.updatecheck"
    [[ "$W" == /private/var/folders/* ]] && rm -rf "$W"
    true
}
trap finish EXIT

PUBLIC="$(scripts/make-keys.sh | awk '/SUPublicEDKey/ { print $2 }')"
CONFIG=debug OUT_DIR="$W/old" SIGN_IDENTITY=- UPDATES=1 scripts/build.sh > "$W/build.txt" 2>&1 || { cat "$W/build.txt"; exit 1; }

plist() { /usr/libexec/PlistBuddy -c "$2" "$1/Contents/Info.plist"; }
OLD="$W/old/Drawer.app"
plist "$OLD" "Set :CFBundleIdentifier $ID"
plist "$OLD" "Set :CFBundleVersion 1"
plist "$OLD" "Set :SUFeedURL http://localhost:$PORT/appcast.xml"
plist "$OLD" "Set :SUPublicEDKey $PUBLIC"
plist "$OLD" "Delete :CFBundleURLTypes"
plist "$OLD" "Add :NSAppTransportSecurity:NSAllowsLocalNetworking bool true"

mkdir -p "$W/new" "$W/served" "$W/installed"
ditto "$OLD" "$W/new/Drawer.app"
NEW="$W/new/Drawer.app"
plist "$NEW" "Set :CFBundleVersion 2"
plist "$NEW" "Set :CFBundleShortVersionString 99.0"
cat > "$W/new.c" <<C
#include <stdio.h>
int main(void) { FILE *f = fopen("$W/opened", "w"); if (f) { fputs("99.0", f); fclose(f); } return 0; }
C
clang "$W/new.c" -o "$NEW/Contents/MacOS/Drawer"
cat > "$W/sign.sh" <<'S'
for app in "$@"; do codesign --force --sign "$SIGN_IDENTITY" --keychain "$SIGN_KEYCHAIN" "$app" 2>/dev/null; done
S
scripts/with-signing.sh bash "$W/sign.sh" "$OLD" "$NEW"

make_update() {
    hdiutil create -quiet -ov -fs HFS+ -volname Drawer -srcfolder "$W/new" "$W/served/Drawer.dmg"
    scripts/make-appcast.sh "$NEW" "$W/served/Drawer.dmg" "http://localhost:$PORT/Drawer.dmg" > /dev/null
}
make_update
ditto "$W/served" "$W/good"
python3 -m http.server "$PORT" --bind localhost --directory "$W/served" > "$W/server.txt" 2>&1 &
SERVER=$!
for _ in $(seq 50); do curl -sf "http://localhost:$PORT/appcast.xml" -o /dev/null && break; sleep 0.1; done

FAILED=0
result() { if [[ "$2" == yes ]]; then echo "PASS $1"; else echo "FAIL $1"; FAILED=1; fi; }
update() {   # a fresh old copy, updated
    rm -rf "$W/installed/Drawer.app" "$W/opened"
    rm -rf "$HOME/Library/Caches/local.drawer.updatecheck"
    ditto "$OLD" "$W/installed/Drawer.app"
    "$W/installed/Drawer.app/Contents/MacOS/Drawer" --debug-update > "$W/log.txt" 2>&1 || true
}
installed() { plist "$W/installed/Drawer.app" "Print :CFBundleVersion"; }

update
for _ in $(seq 100); do [[ -e "$W/opened" ]] && break; sleep 0.1; done
[[ "$(installed)" == 2 ]] && result "the new version is installed" yes || { result "the new version is installed" no; cat "$W/log.txt"; }
[[ -e "$W/opened" ]] && result "and opened by itself" yes || result "and opened by itself" no
xattr -r "$W/installed/Drawer.app" | grep -q com.apple.quarantine && result "without macOS's block for downloads" no || result "without macOS's block for downloads" yes
RULE="$(codesign -d -r- "$OLD" 2>/dev/null | sed 's/^designated => //')"
codesign --verify --deep --strict -R "=$RULE" "$W/installed/Drawer.app" 2>/dev/null && result "it's the same app to macOS (permissions, Keychain)" yes || result "it's the same app to macOS (permissions, Keychain)" no

refused() {
    update
    [[ "$(installed)" == 1 ]] && grep -q REFUSED "$W/log.txt" && result "$1: refused" yes || { result "$1: refused" no; cat "$W/log.txt"; }
}
printf 'x' | dd of="$W/served/Drawer.dmg" bs=1 seek=5000 conv=notrunc 2>/dev/null
refused "a changed download"

ditto "$W/good" "$W/served"
sed -i '' 's/99\.0/98.0/' "$W/served/appcast.xml"
refused "a changed list of versions"

DRAWER_KEYS="$W/other" scripts/make-keys.sh > "$W/other.txt"
THEIRS="$(awk '/SUPublicEDKey/ { print $2 }' "$W/other.txt")"
plist "$NEW" "Set :SUPublicEDKey $THEIRS"
DRAWER_KEYS="$W/other" scripts/with-signing.sh bash "$W/sign.sh" "$NEW"
DRAWER_KEYS="$W/other" make_update
refused "an update signed with other keys"
exit $FAILED
