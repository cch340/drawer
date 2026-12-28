# Tooling

**Files:** `macos/scripts/build.sh`, `macos/scripts/release.sh`, `macos/scripts/make-dmg.sh`, `macos/scripts/make-dmg-background.swift`, `macos/dmg/`, `macos/scripts/make-icon.swift`, `macos/Sources/Drawer/DebugHarness.swift`, `macos/Sources/Drawer/Clipmark/ClipmarkChecks.swift`. Paths below are relative to `macos/` unless they say otherwise.

How the Mac app, Drawer, is built, signed, released and checked.

## Building (`scripts/build.sh`)

`swift build`, then the binary is wrapped into `<OUT_DIR>/Drawer.app`:
- `Info.plist` and `AppIcon.icns` are copied from `Resources/`.
- The app is code-signed.

| Variable / argument | Default | Effect |
|---|---|---|
| `run` | – | Quits any running Drawer (and the old `Cropmark` executable) and opens the new one. It then watches the clipboard: don't use `run` in an unattended session |
| `CONFIG` | `release` | `debug` compiles faster but makes scrolling-capture matching about 50 × slower |
| `UNIVERSAL` | – | `1` builds for Apple silicon and Intel Macs. Otherwise only for this Mac's kind |
| `OUT_DIR` | `build` | Where the `.app` goes |
| `UPDATES` | – | `1` keeps `SUFeedURL`, so the app updates itself from GitHub's releases. Only `release.sh` sets it (see [Updates](updates.md)) |
| `SIGN_KEYCHAIN` | – | The keychain `SIGN_IDENTITY` is in, set by `scripts/with-signing.sh` |
| `SIGN_IDENTITY` | First valid "Apple Development" certificate, else `-` | Code-signing identity; `-` means ad hoc |

**Why signing matters.** macOS ties the Screen Recording and Accessibility permissions to the app's code signature.
- With an Apple Development certificate, the signature's requirement is "this bundle ID, signed by this certificate". It stays the same across rebuilds, so the permission sticks.
- An ad-hoc signature changes with every build, so the permission is lost each time.
- Changing the bundle ID (`local.cropmark`) also resets the permission. That's why Drawer kept Cropmark's bundle ID.

## Releasing (`scripts/release.sh`)

Empties `dist/` at the repo root (ignored by git), then writes these into it:
- `Drawer-macOS-<version>.dmg`: the installer, for Apple silicon and Intel Macs (see below). (Up to 1.2.0 it was a zip.)
- `appcast.xml`: what copies of Drawer read to find this version (see [Updates](updates.md)).
- `Cropmark-Logi-Plugin-<version>.lplug4`: only if the .NET SDK and LogiPluginTool are installed.
- `SHA256SUMS.txt`.

The version is `CFBundleShortVersionString` in `Resources/Info.plist`.

The release app is built into `dist/stage` and **signed with a certificate of our own**, not an Apple one (see [Updates](updates.md) for the keys):
- It's the same for every release, so permissions survive an update. (Keychain access doesn't: see [Updates](updates.md#the-clipboard-historys-key).)
- A personal Apple Development certificate isn't trusted on other Macs either.
- The Apple one would embed the certificate's name, an email address, in the app.
- Building into `dist/stage` leaves the everyday `build/Drawer.app` and its permission alone.

The app isn't notarized, so first-time users need System Settings → Privacy & Security → Open Anyway (the README explains this).

### The installer (`scripts/make-dmg.sh`)

A disk image whose window shows Drawer, an arrow and the Applications folder, with what to do when macOS blocks the first launch.
- `dmgbuild` writes the window's layout straight into the image, without opening Finder, so it works on GitHub's machines. Its version and hashes are pinned in `dmg/requirements.txt`; it's installed into `.build/dmg-tools` the first time.
- `dmg/settings.py` has the window's size and the icons' places. `scripts/make-dmg-background.swift` draws the picture behind them (`dmg/background.tiff`, kept in git): change both together.
- Finder's tab and path bars, when someone has them on, take about 100 points of the window. Keep everything in the top 420.
- To have no block at the first launch, the app needs a Developer ID signature and notarization, which need a paid Apple Developer membership. Neither script does this yet.

**Steps for a release:**
1. Set the version in `Info.plist` (`CFBundleShortVersionString`, and bump `CFBundleVersion`). Also set it in `integrations/CropmarkPlugin/src/package/metadata/LoupedeckPackage.yaml`.
2. Run `macos/scripts/release.sh`.
3. Commit, then `git tag -a vX.Y.Z -m "Drawer X.Y.Z"` and push the commit and the tag.
4. Create the GitHub release from the tag and attach the files from `dist/`, `appcast.xml` too. (Pushing the tag does this by itself on GitHub: see below.)

**On GitHub** (`.github/workflows/release.yml`), Windows comes out first, because a free Mac can take long to find. `.github/scripts/publish.sh` creates the release with the Windows files and the *last* release's `appcast.xml`, then adds the `.dmg` and the new `appcast.xml` when the Mac build is done. The Mac can also come days later, with a `vX.Y.Z-mac` tag (README, Releasing). The Mac can also be released alone (Windows' version left as it is): then its half creates the release, with the last one's `windows-update.json`. Never publish a release without an `appcast.xml` and a `windows-update.json`: every copy of Drawer looks for its own in the newest one.

## App icon (`scripts/make-icon.swift`)

`swift scripts/make-icon.swift` (run from `macos/`):
- Draws Drawer's icon at every size (`drawDrawerIcon`): a dark chest with two drawers, a magenta handle for Cropmark and a blue one for Clipmark.
- Builds `Resources/AppIcon.icns` with `iconutil`, and writes `Resources/DrawerIcon-preview.png` (1024 px), which the README uses.
- Also writes `Resources/AppIcon-preview.png` (1024 px), Cropmark's own design (a paper sheet, a magenta print, crop marks). The Windows Cropmark icon is made from it (`windows/tools/cropmark/examples/make_icon.rs`).

## Checks on pull requests (`.github/workflows/checks.yml`)

GitHub checks every pull request, and `main` after each merge. **Actions → Checks → Run workflow** does it for any branch.

| Part | Runs when a pull request changes | What it does |
|---|---|---|
| Mac | `macos/` | `macos/scripts/checks.sh`: `swift build`, then the harness's checks that open no window and need no permission (`--debug-clipmark-checks` and the like), side by side. Add a new one to the list in the script |
| Windows | `windows/` | The unit tests and Clippy, but for the OCR tests, which need Windows' language packs |

GitHub's Macs are scarce. On a Mac, run the script (35 s once built) rather than wait for one; CLAUDE.md has the rule.

On `main` both always run. Neither has the release keys or makes files to download.

## Checking changes without key presses (`DebugHarness`)

There's no test suite. `DebugHarness` opens one part of the app on demand, so a change can be checked by reading output files or screenshots.

```sh
swift build
.build/debug/Drawer <flag> [options]
```

| Flag | Shows or checks |
|---|---|
| `--debug-render img.png --out out.png` | Every annotation type drawn onto `img.png`; prints the ruler's edge span |
| `--debug-stitch tall.png --frame-height N --steps a,b,c [--out r.png]` | Simulated scrolling plus stitching; prints "identical to the original" when it works |
| `--debug-fullpage tall.png [--frame-height N] [--per-point P] [--start Y] [--inverted] [--instant] [--lazy N]` | Full page capture on a simulated page; prints "identical to the original" when it works |
| `--debug-ocr img.png` | Recognised text and codes |
| `--debug-zeros` | Checks OCR's rule that puts back digits read as letters (`TextRecognizer.digitsInNumbers`) |
| `--debug-keys` | Shortcut names, menu keys and macOS clash detection |
| `--debug-editor img.png [--scale 1] [--zoom 200] [--for-clip] [--width 500]` | The editor. `--for-clip` opens it in clip mode, with Update Clip (which only prints `UPDATED CLIP`). `--width` makes the window too narrow and prints the width it needs and has after widening |
| `--debug-pin img.png`, `--debug-overlay img.png` | A pin; the selection overlay over an image |
| `--debug-settings 0-9`, `--debug-toast` | A Settings tab (Sync, 8: `--sync on` and its other states, in `sync.md`; General: `--transfer export\|import\|windows\|password` opens that sheet); a sample toast |
| `--debug-transfer-checks` | Export and Import: the file, its password, merging; no UI |
| `--debug-sync-checks [cases.json]` | Sync: `shared/sync-cases.json`, random changes, two Macs against a pretend Google; no UI. Run it in the repo or in `macos/` |
| `--debug-clipmark-checks` | Clipmark's checks (store, search, model, clipboard rules), ported from the Windows tests; prints PASS/FAIL per check and a total |
| `--debug-launcher-checks [--cases panel-cases.json]` | Drawer's panel: what it offers and finds, sums and conversions (`shared/panel-cases.json`), the arrows and the keys; no UI |
| `--debug-welcome-checks` | The welcome window: who gets it, its steps, the permissions it asks for; no UI |
| `--debug-welcome welcome\|import\|tools\|permissions\|ready [--missing-permissions]` | A step of the window a new install starts with, every tool on. `import` opens its sheet over a sample file. Saves no step |
| `--debug-launcher [--query rec] [--tool cropmark] [--recording running\|paused] [--used] [--snippets] [--clips] [--allow] [--preview] [--real]` | Drawer's panel with every tool on, over sample apps and files (`--used`: some used before; `--snippets`, `--clips`: lists samples of those too, and with clips it's hidden from captures unless `--show-in-captures`; `--allow`: folders not asked about; `--preview`: the first file's; `--real`: this Mac's). Choosing only prints `CHOSE …`. Takes the keyboard while it's open |
| `--debug-action-checks` | Text actions: each action, what a single one comes to, late copies; no UI |
| `--debug-space-guide spotlight\|free\|tried\|on [--other Raycast]` | The guide that puts Drawer's panel on ⌘Space, in one of its states; changes nothing |
| `--debug-file-search rea` | How many files the panel finds, where and how fast; prints no names, opens nothing |
| `--debug-actions [--text "…"] [--from-clipboard\|--read-only] [--query json]` | The Text actions panel over a sample text. Choosing only prints `PICKED …`. Takes the keyboard while it's open |
| `--debug-read` | What Clipmark would keep from the clipboard as it is now. Reads only, and prints types and decisions, never content |
| `--debug-popup [--query text] [--filter images] [--edit] [--show-in-captures]` | Clipmark's history over sample clips in an in-memory store (never the real history). `--filter` also takes the start of a collection's name; `--edit` starts with the selected clip being edited. It takes the keyboard while it's open, and closes when another window (or another harness popup) does. It's hidden from captures unless `--show-in-captures` is given |
| `--debug-typemark-checks` | Typemark's checks (matching, variables, formatting, import, the file), mostly ported from the Windows tests |
| `--debug-expand "text" [--immediately]` | The text as it would read over the example snippets. Types nothing |
| `--debug-snippets [--select ";reply"\|kept]`, `--debug-form ";reply"`, `--debug-search` | Typemark's windows over the example snippets. None watches the keyboard, types or saves |
| `--debug-menu [cropmark,tilemark]` | The menu bar menu as text, with those tools on (all when none are named). Opens nothing |
| `--debug-tilemark-checks` | Tilemark's checks (layouts, sizes, displays, restore) on made-up displays. Moves nothing |
| `--debug-tilemark-live` | Moves two windows of its own, opened by a second harness process, through Accessibility. Touches no other window |
| `--debug-screenmark-checks` | Screenmark's checks (time, sound, motion, drawing, files, GIFs). Records nothing |
| `--debug-record-check`, `--debug-screenmark …`, `--debug-export`, `--debug-record-read`, `--debug-rescue` | Recording a test window for real, Screenmark's windows, and its files: see [Screenmark](screenmark.md) |
| `--debug-queue` | The paste-in-order panel over the sample collection (never pastes or watches keys) |
| `--debug-split-checks` | Split Rows' checks, ported from the Windows tests, plus the real OCR on a drawn table |
| `--debug-split-rows [img.png] [--out folder]` | The cuts, columns and each row's text Split Rows finds (the sample table when no image); `--out` writes the row pictures |
| `--debug-split [img.png] [--into]` | The editor open in Split Rows over a sample Clipmark |
| `--debug-capture area\|fullscreen\|text\|scrolling\|fullpage` | The real capture flow on the real screens. `scrolling` skips the overlay and uses a 600 × 400 pt area around the pointer. `fullpage` scrolls other apps for real, so don't use it in an unattended session. `area --with-settings [--out f.png]` opens Settings first, to see that it's in the picture. |
| `--theme light\|dark`, `--accent teal` | With any window flag: the appearance and accent to show it in |

Window-opening flags print `WINDOW x,y,w,h <class> "<title>" ID <n>` (global top-left points, and the window number; `hidden from captures` before the ID when it is), `POLICY` (Dock or menu-bar only) and `MOUSE x,y`. Add `--quit-after N` so it closes by itself, and capture just that window. `screencapture -l<ID>` grabs it even when it's behind other windows, which it usually is, because macOS doesn't let the harness come to the front:

```sh
.build/debug/Drawer --debug-editor sample.png --scale 1 --quit-after 5 > log.txt &
sleep 2.5; screencapture -x -o -l"$(grep -m1 NSWindow log.txt | awk '{print $NF}')" editor.png; wait
```

`screencapture -R` can't take regions above the main display's top edge, which happens with a second display arranged higher. Use `screencapture -D <n>` and crop instead.

The harness runs unbundled:
- It uses the terminal's Screen Recording permission.
- It uses the UserDefaults domain `Drawer`, separate from the real app's `local.cropmark`.
- It has no bundle ID, so it skips the single-copy check.
- Its windows can switch the harness process into the Dock while open.
