#!/bin/bash
# Writes the list of versions Drawer reads to find an update, signed with the update key: appcast.xml, beside the .dmg.
# Usage: macos/scripts/make-appcast.sh <Drawer.app> <the .dmg made from it> <address the .dmg will be downloaded from>
set -euo pipefail
[[ $# -eq 3 ]] || { echo "usage: make-appcast.sh <Drawer.app> <file.dmg> <url>"; exit 1; }
APP="$1"; DMG="$2"; URL="$3"
HERE="$(cd "$(dirname "$0")" && pwd)"
KEY="${DRAWER_KEYS:-$HOME/.drawer-release}/update-key.txt"
[[ -s "$KEY" ]] || { echo "No update key at $KEY (see scripts/make-keys.sh)."; exit 1; }
SIGN="$HERE/../.build/artifacts/sparkle/Sparkle/bin/sign_update"
OUT="$(dirname "$DMG")/appcast.xml"

info() { /usr/libexec/PlistBuddy -c "Print :$1" "$APP/Contents/Info.plist"; }
VERSION="$(info CFBundleShortVersionString)"
SIGNATURE="$("$SIGN" --ed-key-file "$KEY" -p "$DMG")"
cat > "$OUT" <<XML
<?xml version="1.0" encoding="utf-8"?>
<rss version="2.0" xmlns:sparkle="http://www.andymatuschak.org/xml-namespaces/sparkle">
  <channel>
    <title>Drawer</title>
    <item>
      <title>Drawer $VERSION</title>
      <pubDate>$(LC_ALL=C date -u "+%a, %d %b %Y %H:%M:%S +0000")</pubDate>
      <link>https://github.com/cch340/drawer/releases/tag/v$VERSION</link>
      <description><![CDATA[<p><a href="https://github.com/cch340/drawer/releases/tag/v$VERSION">What’s new in Drawer $VERSION</a></p><p>Drawer closes and opens again. A recording that’s running is saved first.</p>]]></description>
      <sparkle:version>$(info CFBundleVersion)</sparkle:version>
      <sparkle:shortVersionString>$VERSION</sparkle:shortVersionString>
      <sparkle:minimumSystemVersion>$(info LSMinimumSystemVersion)</sparkle:minimumSystemVersion>
      <enclosure url="$URL" length="$(stat -f %z "$DMG")" type="application/octet-stream" sparkle:edSignature="$SIGNATURE"/>
    </item>
  </channel>
</rss>
XML
"$SIGN" --ed-key-file "$KEY" "$OUT" > /dev/null

# The key has to be the one the app was built to trust, or nobody could install this.
swift "$HERE/check-signature.swift" "$(info SUPublicEDKey)" "$SIGNATURE" "$DMG"
echo "Built $OUT"
