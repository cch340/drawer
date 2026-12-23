#!/bin/bash
# Runs a command with the release certificate ready to sign with (SIGN_IDENTITY and SIGN_KEYCHAIN, for
# build.sh), in a keychain of its own that's deleted afterwards. Your own keychains aren't touched.
# Usage: macos/scripts/with-signing.sh <command…>   Keys: ~/.drawer-release or $DRAWER_KEYS (make-keys.sh)
set -euo pipefail
KEYS="${DRAWER_KEYS:-$HOME/.drawer-release}"
[[ -s "$KEYS/signing.p12" && -s "$KEYS/signing-password.txt" ]] || { echo "No release certificate in $KEYS (see scripts/make-keys.sh)."; exit 1; }

WORK="$(mktemp -d)"
export SIGN_KEYCHAIN="$WORK/signing.keychain-db"
trap 'security delete-keychain "$SIGN_KEYCHAIN" 2>/dev/null; rmdir "$WORK"' EXIT
PASS="$(/usr/bin/openssl rand -hex 24)"
security create-keychain -p "$PASS" "$SIGN_KEYCHAIN"
security set-keychain-settings "$SIGN_KEYCHAIN"   # doesn't lock by itself
security import "$KEYS/signing.p12" -k "$SIGN_KEYCHAIN" -P "$(cat "$KEYS/signing-password.txt")" -T /usr/bin/codesign > /dev/null
security set-key-partition-list -S apple-tool:,apple: -s -k "$PASS" "$SIGN_KEYCHAIN" > /dev/null
if [[ -n "${GITHUB_ACTIONS:-}" ]]; then
    # The older macOS there finds a certificate only in the keychains it searches. (Deleting ours takes it off
    # the list again.) Not on your own Mac, where it isn't needed.
    security list-keychains -d user -s "$SIGN_KEYCHAIN" $(security list-keychains -d user | tr -d '"')
    security find-identity -p codesigning "$SIGN_KEYCHAIN"
fi
SIGN_IDENTITY="$(security find-certificate -a -Z "$SIGN_KEYCHAIN" | awk '/SHA-1 hash:/ { print $3; exit }')"
export SIGN_IDENTITY
"$@"
