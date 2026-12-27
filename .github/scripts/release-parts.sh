#!/bin/bash
# Which apps a tag releases, for release.yml: prints tag=, mac= and windows=. Run from the repo's root.
# Usage: release-parts.sh <git ref>
# - v1.2.0: both. Windows alone while the Mac's version is still an older one.
# - v1.2.0-mac: the Mac's files, added to the release v1.2.0 that's out already.
# - Anything else (a dry run): both, with no versions checked.
set -euo pipefail
stop() { echo "::error::$1" >&2; exit 1; }
[[ "$1" == refs/tags/v* ]] || { printf 'tag=\nmac=true\nwindows=true\n'; exit 0; }
NAME="${1#refs/tags/}"
TAG="${NAME%-mac}"
[[ "$TAG" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || stop "$NAME isn't like v1.2.0 or v1.2.0-mac"
plist() { sed -n "/<key>$1<\/key>/{n;s/.*<string>\(.*\)<\/string>.*/\1/p;}" macos/Resources/Info.plist | tr -d '\r'; }
MAC="v$(plist CFBundleShortVersionString)"
WINDOWS="v$(sed -n 's/^version = "\(.*\)"/\1/p' windows/Cargo.toml | head -1 | tr -d '\r')"
LATEST="${LATEST_RELEASE:-https://github.com/${GITHUB_REPOSITORY:-cch340/drawer}/releases/latest}"

mac=true
windows=true
if [[ "$NAME" == *-mac ]]; then
  windows=false
  [[ "$MAC" == "$TAG" ]] || stop "Info.plist says $MAC, tag is $NAME"
  # Macs look for updates in the newest release only.
  newest="$(curl -sfLo /dev/null -w '%{url_effective}' "$LATEST")"
  [[ "${newest##*/}" == "$TAG" ]] || stop "The newest release is ${newest##*/}, not $TAG: Macs wouldn't be offered this. Give the Mac that version."
else
  [[ "$WINDOWS" == "$TAG" ]] || stop "Cargo.toml says $WINDOWS, tag is $TAG"
  if [[ "$MAC" != "$TAG" ]]; then
    [[ "$(printf '%s\n' "$MAC" "$TAG" | sort -V | tail -1)" == "$TAG" ]] || stop "Info.plist says $MAC, newer than the tag, $TAG"
    mac=false
    echo "::warning::Windows alone: the Mac's Info.plist still says $MAC. To add the Mac later, tag $TAG-mac." >&2
  fi
fi
if [[ "$mac" == true ]]; then
  # Copies of Drawer compare build numbers: with the same one, nobody would be offered this version.
  build="$(plist CFBundleVersion)"
  last="$(curl -sfL "$LATEST/download/appcast.xml" | sed -n 's|.*<sparkle:version>\([0-9]*\)</sparkle:version>.*|\1|p' || true)"
  [[ -z "$last" || "$build" -gt "$last" ]] || stop "CFBundleVersion is $build, and the last release's was $last: raise it."
fi
printf 'tag=%s\nmac=%s\nwindows=%s\n' "$TAG" "$mac" "$windows"
