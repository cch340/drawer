#!/bin/bash
# Checks that what Return opens in Drawer's panel gets in front of the app you're in, with the keyboard.
# It runs a throwaway copy of the app (its own bundle ID; your Drawer and its settings aren't touched),
# because macOS lets a program started from a terminal come forward when it wouldn't let an app.
# Then the same for another app, a small one made here that quits by itself.
# Takes the keyboard for about 9 s. Don't click meanwhile: a click on it lets an app come forward.
# Usage: macos/scripts/check-front.sh   (works from any folder)
set -euo pipefail
cd "$(dirname "$0")/.."
swift build
BIN="$(swift build --show-bin-path)"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
APP="$WORK/Drawer.app"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Frameworks"
cp "$BIN/Drawer" "$APP/Contents/MacOS/Drawer"
ditto "$BIN/Sparkle.framework" "$APP/Contents/Frameworks/Sparkle.framework"
cp Resources/Info.plist "$APP/Contents/Info.plist"
for change in "Set :CFBundleIdentifier local.drawer.check-front" "Delete :SUFeedURL" "Delete :CFBundleURLTypes"; do
    /usr/libexec/PlistBuddy -c "$change" "$APP/Contents/Info.plist"
done
codesign --force --deep --sign - "$APP" 2>/dev/null
OTHER="$WORK/Front Test.app"
mkdir -p "$OTHER/Contents/MacOS"
cat > "$WORK/other.swift" <<'SWIFT'
import AppKit
let app = NSApplication.shared
app.setActivationPolicy(.regular)
let window = NSWindow(contentRect: NSRect(x: 200, y: 200, width: 240, height: 80), styleMask: [.titled], backing: .buffered, defer: false)
window.title = "Front Test"
window.makeKeyAndOrderFront(nil)
DispatchQueue.main.asyncAfter(deadline: .now() + 6) { exit(0) }
app.run()
SWIFT
swiftc "$WORK/other.swift" -o "$OTHER/Contents/MacOS/other"
printf '%s' '<?xml version="1.0"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>local.drawer.front-test</string><key>CFBundleExecutable</key><string>other</string><key>CFBundlePackageType</key><string>APPL</string></dict></plist>' > "$OTHER/Contents/Info.plist"
codesign --force --sign - "$OTHER" 2>/dev/null
open -g -W --stdout "$WORK/out.txt" "$APP" --args --debug-front-check --app "$OTHER"
cat "$WORK/out.txt"
grep -q "^RESULT: in front every time" "$WORK/out.txt"
