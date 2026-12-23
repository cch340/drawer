#!/bin/bash
# Checks updating for real: an old copy finds a new one, downloads, checks and installs it, and it opens.
# The new one reads the old one's clipboard history without the Keychain asking. Then that a changed download, a changed list and another key are refused.
# Usage: macos/scripts/check-updater.sh   (about a minute; opens no windows)
# Everything is made for the check: two copies with their own bundle ID, signing keys and folder, and a made-up
# history whose key is in your login Keychain while it runs (macOS treats it differently from any other keychain).
# The real Drawer, its settings and history, and the release keys aren't touched.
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
    while security delete-generic-password -s $ID > /dev/null 2>&1; do :; done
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
plist "$OLD" "Add :DrawerCheckFolder string $W"

mkdir -p "$W/new" "$W/served" "$W/installed"
ditto "$OLD" "$W/new/Drawer.app"
NEW="$W/new/Drawer.app"
plist "$NEW" "Set :CFBundleVersion 2"
plist "$NEW" "Set :CFBundleShortVersionString 99.0"
ditto "$OLD" "$W/silent/Drawer.app"
SILENT="$W/silent/Drawer.app"
plist "$SILENT" "Add :DrawerCheckNoHandover bool true"
cat > "$W/sign.sh" <<'S'
for app in "$@"; do codesign --force --sign "$SIGN_IDENTITY" --keychain "$SIGN_KEYCHAIN" "$app" 2>/dev/null; done
S
scripts/with-signing.sh bash "$W/sign.sh" "$OLD" "$NEW" "$SILENT"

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
forget_keys() { while security delete-generic-password -s $ID > /dev/null 2>&1; do :; done; }
update() {   # a fresh old copy, with a history and a key of its own, updated
    forget_keys
    rm -rf "$W/history"
    rm -rf "$W/installed/Drawer.app" "$W/opened"
    rm -rf "$HOME/Library/Caches/local.drawer.updatecheck"
    ditto "${1:-$OLD}" "$W/installed/Drawer.app"
    "$W/installed/Drawer.app/Contents/MacOS/Drawer" --debug-update > "$W/log.txt" 2>&1 || true
}
installed() { plist "$W/installed/Drawer.app" "Print :CFBundleVersion"; }

opened() { for _ in $(seq 100); do [[ -e "$W/opened" ]] && break; sleep 0.1; done; cat "$W/opened" 2>/dev/null || true; }
update
SAID="$(opened)"
[[ "$(installed)" == 2 ]] && result "the new version is installed" yes || { result "the new version is installed" no; cat "$W/log.txt"; }
[[ -e "$W/opened" ]] && result "and opened by itself" yes || result "and opened by itself" no
xattr -r "$W/installed/Drawer.app" | grep -q com.apple.quarantine && result "without macOS's block for downloads" no || result "without macOS's block for downloads" yes
RULE="$(codesign -d -r- "$OLD" 2>/dev/null | sed 's/^designated => //')"
codesign --verify --deep --strict -R "=$RULE" "$W/installed/Drawer.app" 2>/dev/null && result "it's the same app to macOS (permissions)" yes || result "it's the same app to macOS (permissions)" no
says() { [[ "$SAID" == *"$2"* ]] && result "$1" yes || { result "$1" no; echo "$SAID"; cat "$W/log.txt"; }; }
says "it reads the clipboard history with no password box" "kept by the old version"
says "the key's file is gone" "file gone"
says "it opens again without the file" "opens again"
says "a key that isn't the history's is ignored" "wrong key ignored"
says "the old version's copy of the key is gone" "2 keys"
update "$SILENT"
SAID="$(opened)"
says "without the handover, macOS would ask (so this check means something)" "FAILED: Couldn't read the history's key"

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
