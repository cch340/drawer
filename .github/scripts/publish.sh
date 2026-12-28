#!/bin/bash
# Puts one app's files in the GitHub release of a tag. release.yml runs it, Windows first.
# Usage: publish.sh windows|mac <tag> <folder with the files>      (needs gh, signed in, and GH_REPO)
#
# Copies of Drawer look for updates in the newest release, whichever app it's for. So the Windows half,
# which makes the release, takes the last release's appcast.xml along: Macs keep finding that version
# until the Mac half puts the new list in its place. Each half can be run again.
# When the Mac is released alone, its half makes the release, and takes Windows' list along in the same way.
set -euo pipefail
[[ $# -eq 3 ]] || { echo "usage: publish.sh windows|mac <tag> <folder>"; exit 1; }
APP="$1"; TAG="$2"; VERSION="${2#v}"
cd "$3"
# The line that says the Mac app is still to come. Changing the rest of the notes meanwhile is fine.
COMING="> **Mac:** this version isn't ready yet, and will be added here. Until then, the version before is on the [releases page](https://github.com/cch340/drawer/releases)."

ALONE="> **Windows:** nothing new in this version. The newest one for Windows is on the [releases page](https://github.com/cch340/drawer/releases)."

case "$APP" in
windows)
  FILES=("Drawer-Setup-$VERSION.exe" "Drawer-Windows-$VERSION.zip")
  for f in "${FILES[@]}" windows-update.json; do [[ -s "$f" ]] || { echo "No $f"; exit 1; }; done
  case "$(gh release view "$TAG" --json isDraft --jq .isDraft 2> /dev/null || true)" in
  false) echo "$TAG is out already. Its files are never replaced: copies of Drawer may be fetching them."; exit 0 ;;
  true) echo "There's a draft of $TAG on GitHub, maybe from a try that failed. Delete it, then run this again."; exit 1 ;;
  esac
  sha256sum "${FILES[@]}" > SHA256SUMS.txt
  last="$(gh release view --json tagName --jq .tagName)"
  gh release download "$last" --pattern appcast.xml --output appcast.xml --clobber
  [[ -s appcast.xml ]] || { echo "$last has no appcast.xml, and without one Macs couldn't look for updates."; exit 1; }
  # Stays a draft until every file is in it.
  gh release create "$TAG" "${FILES[@]}" windows-update.json appcast.xml SHA256SUMS.txt \
    --verify-tag --latest --title "Drawer $VERSION" --notes "$COMING" --generate-notes
  ;;
mac)
  DMG="Drawer-macOS-$VERSION.dmg"
  for f in "$DMG" appcast.xml; do [[ -s "$f" ]] || { echo "No $f"; exit 1; }; done
  case "$(gh release view "$TAG" --json isDraft --jq .isDraft 2> /dev/null || true)" in
  true) echo "There's a draft of $TAG on GitHub, maybe from a try that failed. Delete it, then run this again."; exit 1 ;;
  false) ;;
  *) # The Mac alone.
    sha256sum "$DMG" > SHA256SUMS.txt
    last="$(gh release view --json tagName --jq .tagName)"
    gh release download "$last" --pattern windows-update.json --output windows-update.json --clobber
    [[ -s windows-update.json ]] || { echo "$last has no windows-update.json, and without one Windows couldn't look for updates."; exit 1; }
    # Stays a draft until every file is in it.
    gh release create "$TAG" "$DMG" appcast.xml windows-update.json SHA256SUMS.txt \
      --verify-tag --latest --title "Drawer $VERSION" --notes "$ALONE" --generate-notes
    exit 0 ;;
  esac
  gh release download "$TAG" --pattern SHA256SUMS.txt --output sums-before.txt --clobber
  { sha256sum "$DMG"; awk -v f="$DMG" '$2 != f && $2 != "*" f' sums-before.txt; } > SHA256SUMS.txt
  gh release upload "$TAG" "$DMG" SHA256SUMS.txt --clobber
  # Last: from here on Macs are offered this version, so its .dmg has to be there.
  gh release upload "$TAG" appcast.xml --clobber
  gh release view "$TAG" --json body --jq .body | tr -d '\r' > notes-before.md
  awk -v line="$COMING" '$0 != line' notes-before.md > notes.md
  cmp -s notes-before.md notes.md || gh release edit "$TAG" --notes-file notes.md
  ;;
*) echo "windows or mac, not $APP"; exit 1 ;;
esac
