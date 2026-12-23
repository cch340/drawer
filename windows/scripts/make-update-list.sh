#!/bin/bash
# Writes the list Drawer on Windows reads to find an update, signed with the update key:
# windows-update.json, beside the zip. The release workflow runs it (on Linux); Git Bash does too.
# Usage: windows/scripts/make-update-list.sh <Drawer-Windows-<version>.zip> <version> <address the zip will be downloaded from> <public key>
# The key: $DRAWER_KEYS/update-key.txt (or ~/.drawer-release), the one macos/scripts/make-keys.sh made.
# <public key> is what the app trusts (KEY in windows/drawer/src/updates.rs): with another, nobody could update.
set -euo pipefail
[[ $# -eq 4 ]] || { echo "usage: make-update-list.sh <file.zip> <version> <url> <public key>"; exit 1; }
ZIP="$1"; VERSION="$2"; URL="$3"; PUBLIC="$4"
KEY="${DRAWER_KEYS:-$HOME/.drawer-release}/update-key.txt"
[[ -s "$KEY" ]] || { echo "No update key at $KEY (see macos/scripts/make-keys.sh)."; exit 1; }
OUT="$(dirname "$ZIP")/windows-update.json"

umask 077
WORK="$(mktemp -d)"
trap 'rm -f "$WORK/key.der" "$WORK/public.der" "$WORK/Drawer.exe" "$WORK/message" "$WORK/signature"; rmdir "$WORK"' EXIT
# The key is 32 bytes in base64; openssl wants it with the header that says it's Ed25519.
{ printf '\x30\x2e\x02\x01\x00\x30\x05\x06\x03\x2b\x65\x70\x04\x22\x04\x20'; base64 -d < "$KEY"; } > "$WORK/key.der"
openssl pkey -inform DER -in "$WORK/key.der" -pubout -outform DER -out "$WORK/public.der"
[[ "$(tail -c 32 "$WORK/public.der" | base64 -w0)" == "$PUBLIC" ]] || { echo "The update key isn't the one Drawer trusts: nobody could install this update."; exit 1; }

unzip -p "$ZIP" Drawer.exe > "$WORK/Drawer.exe"
size() { wc -c < "$1" | tr -d ' '; }
UPDATE="{\"version\":\"$VERSION\",\"url\":\"$URL\",\"bytes\":$(size "$ZIP"),\"exeBytes\":$(size "$WORK/Drawer.exe"),\"exeSha256\":\"$(openssl dgst -sha256 -r "$WORK/Drawer.exe" | cut -d' ' -f1)\"}"
# The first line keeps anything else signed with this key from passing for a list.
printf 'drawer-windows-update\n%s' "$UPDATE" > "$WORK/message"
openssl pkeyutl -sign -rawin -keyform DER -inkey "$WORK/key.der" -in "$WORK/message" -out "$WORK/signature"
printf '{"signature":"%s","update":"%s"}\n' "$(base64 -w0 < "$WORK/signature")" "${UPDATE//\"/\\\"}" > "$OUT"
chmod 644 "$OUT"
echo "Built $OUT"
