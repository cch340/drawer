#!/bin/bash
# Makes the two keys that Mac releases are signed with, once. Usage: macos/scripts/make-keys.sh
# They go in ~/.drawer-release (or $DRAWER_KEYS), readable only by you. Never put them in git.
#   signing.p12, signing-password.txt   a certificate of our own. Every release signed with it is the same
#                                       app to macOS, so permissions and the Keychain survive an update.
#   update-key.txt                      signs updates. Drawer installs nothing signed with another key.
# Lose them, and the copies people have can't update themselves any more: keep a backup.
set -euo pipefail
cd "$(dirname "$0")/.."
KEYS="${DRAWER_KEYS:-$HOME/.drawer-release}"
[[ -e "$KEYS/signing.p12" || -e "$KEYS/update-key.txt" ]] && { echo "$KEYS has keys already: not replacing them."; exit 1; }
umask 077
mkdir -p "$KEYS"; chmod 700 "$KEYS"
WORK="$(mktemp -d)"
trap 'rm -f "$WORK/key.pem" "$WORK/cert.pem" "$WORK/cert.cnf" "$WORK/key.swift"; rmdir "$WORK"' EXIT

cat > "$WORK/cert.cnf" <<'CNF'
[req]
distinguished_name = dn
x509_extensions = v3
prompt = no
[dn]
CN = Drawer Releases
[v3]
basicConstraints = critical,CA:false
keyUsage = critical,digitalSignature
extendedKeyUsage = critical,codeSigning
CNF
# macOS's own openssl: the Keychain can't read the .p12 files newer ones write.
/usr/bin/openssl req -x509 -newkey rsa:3072 -sha256 -nodes -days 9125 -config "$WORK/cert.cnf" \
    -keyout "$WORK/key.pem" -out "$WORK/cert.pem" 2>/dev/null
/usr/bin/openssl rand -hex 24 > "$KEYS/signing-password.txt"
/usr/bin/openssl pkcs12 -export -name "Drawer Releases" -inkey "$WORK/key.pem" -in "$WORK/cert.pem" \
    -out "$KEYS/signing.p12" -passout "file:$KEYS/signing-password.txt"

cat > "$WORK/key.swift" <<'SWIFT'
import CryptoKit
import Foundation
let key = Curve25519.Signing.PrivateKey()
try Data(key.rawRepresentation.base64EncodedString().utf8).write(to: URL(fileURLWithPath: CommandLine.arguments[1]))
print(key.publicKey.rawRepresentation.base64EncodedString())
SWIFT
PUBLIC="$(swift "$WORK/key.swift" "$KEYS/update-key.txt")"
chmod 600 "$KEYS"/*

echo "Keys made in $KEYS"
echo "SUPublicEDKey: $PUBLIC"
echo "certificate:   $(/usr/bin/openssl x509 -in "$WORK/cert.pem" -noout -fingerprint -sha1 | sed 's/.*=//; s/://g')"
