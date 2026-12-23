#!/bin/bash
# Makes the Mac installer: a disk image whose window says to drag Drawer to Applications.
# Usage: macos/scripts/make-dmg.sh <Drawer.app> <out.dmg>
# dmgbuild lays out the window without opening Finder, so this works on GitHub's machines too.
# It's downloaded into macos/.build the first time (needs python3 and the internet).
set -euo pipefail
[[ $# -eq 2 ]] || { echo "usage: make-dmg.sh <Drawer.app> <out.dmg>"; exit 1; }
APP="$(cd "$1" && pwd)"
OUT="$(cd "$(dirname "$2")" && pwd)/$(basename "$2")"
cd "$(dirname "$0")/.."   # macos/

TOOLS=".build/dmg-tools"
if ! cmp -s dmg/requirements.txt "$TOOLS/requirements.txt"; then
    python3 -m venv --clear "$TOOLS"
    "$TOOLS/bin/pip" install --quiet --disable-pip-version-check --require-hashes -r dmg/requirements.txt
    cp dmg/requirements.txt "$TOOLS/requirements.txt"
fi

rm -f "$OUT"
"$TOOLS/bin/dmgbuild" -s dmg/settings.py -D app="$APP" "Drawer" "$OUT" > "$TOOLS/log.txt" 2>&1 || { cat "$TOOLS/log.txt"; exit 1; }
hdiutil verify -quiet "$OUT"
echo "Built $OUT"
