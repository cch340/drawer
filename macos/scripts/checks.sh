#!/bin/bash
# Builds the Mac app and runs the harness's checks that open no window and need no permission, side by
# side. All of them run, even after one fails, and a failed one's output is shown. GitHub runs this for
# every pull request (.github/workflows/checks.yml); on a Mac, run it rather than wait for one of GitHub's.
# Usage: macos/scripts/checks.sh
set -uo pipefail
cd "$(dirname "$0")/.."   # macos/
swift build || exit 1
CHECKS=(launcher-checks welcome-checks clipmark-checks action-checks typemark-checks transfer-checks sync-checks tilemark-checks screenmark-checks split-checks zeros)
OUT="$(mktemp -d)"
trap 'rm -rf "$OUT"' EXIT
for check in "${CHECKS[@]}"; do
    { .build/debug/Drawer "--debug-$check" > "$OUT/$check" 2>&1; echo $? > "$OUT/$check.code"; } &
done
wait
failed=""
for check in "${CHECKS[@]}"; do
    if [[ "$(cat "$OUT/$check.code")" == 0 ]]; then echo "$check: pass"
    else failed="$failed $check"; echo "$check: FAIL"; cat "$OUT/$check"; fi
done
[[ -z "$failed" ]] || { echo "${GITHUB_ACTIONS:+::error::}Failed:$failed"; exit 1; }
echo "All checks pass."
