# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is

This repo is **Drawer** (`github.com/cch340/drawer`, formerly `cropmark`): a suite of small utility apps for macOS and Windows. It holds Cropmark (both platforms) and Clipmark, a clipboard history (Windows only so far, first version: see `windows/tools/clipmark/README.md`). Layout:

- `macos/`: the Mac app. Swift package (`macos/Package.swift`, `macos/Sources/`, `macos/Resources/`, `macos/scripts/`).
- `windows/`: the Windows app. Rust (see "Windows port" below).
- `integrations/CropmarkPlugin/`: Logi Options+ plugin in C#, shared by both.
- `docs/`: module write-ups and design notes. Release files from both platforms go to the repo-root `dist/`.

Cropmark: a native macOS (14+) menu bar screenshot and markup app. Swift 6 package, AppKit with some SwiftUI, no Xcode project. User-facing docs are in README.md.

## Commands

Run the Mac commands from `macos/` (the scripts themselves work from any folder):

```sh
scripts/build.sh run            # release build → build/Cropmark.app, signed, then relaunch it
CONFIG=debug scripts/build.sh   # faster compile
swift build                     # compile check only (debug), output in .build/debug/Cropmark
scripts/release.sh              # ../dist/Cropmark-<version>.zip + Logi plugin .lplug4 + SHA256SUMS.txt
swift scripts/make-icon.swift   # redraw Resources/AppIcon.icns (+ AppIcon-preview.png)
../integrations/CropmarkPlugin/install.sh   # build + install the Logi plugin (.NET 10+ SDK, LogiPluginTool)
```

The version lives in `macos/Resources/Info.plist` (`CFBundleShortVersionString`). Release file names come from it.

There's no test suite and no linter. Check changes with `DebugHarness` (`macos/Sources/Cropmark/DebugHarness.swift`): run `swift build` in `macos/`, then `.build/debug/Cropmark <flag>`:

- `--debug-render img.png --out out.png`: draws every annotation type and checks the ruler's edge finding. Read `out.png` to verify.
- `--debug-stitch tall.png --frame-height N --steps 40,120,…`: simulates scrolling and stitching. It prints whether the result is "identical to the original".
- `--debug-ocr img.png`, `--debug-keys` (shortcut names and macOS clash detection).
- `--debug-editor img.png [--scale 1] [--zoom 200]`, `--debug-pin`, `--debug-overlay`, `--debug-settings 0-3`, `--debug-toast`, `--debug-capture area|fullscreen|text|scrolling`. These open real UI and print `WINDOW x,y,w,h` (top-left global points) and `MOUSE x,y`. Add `--quit-after N`, then `screencapture -x -R"x,y,w,h" file.png` to look at just that window.

Things to know about the harness:
- It runs unbundled. It uses the terminal's Screen Recording permission and the UserDefaults domain `Cropmark`, not the app's `local.cropmark`, so test data there doesn't touch the real settings.
- You can't send key presses or clicks to test interactions. An Esc sent to VS Code would interrupt the session.
- `ScrollStitcher` matching takes about 1 s per frame in debug builds and about 20 ms in release. Time it with `swift build -c release`.

## Architecture

Each area has a deeper write-up in `docs/modules/` (index: `docs/modules/README.md`): app shell, capture, selection overlay, editor, annotations, scrolling capture, settings and shortcuts, shared UI, the Logi plugin, and tooling. Read the relevant one before changing that area, and update it when you change how the area works.

**Entry and lifetime.**
- `App.swift` runs `DebugHarness` when a `--debug-*` flag is given; otherwise it starts `AppDelegate`.
- The app is `LSUIElement` (menu bar only). `DockPresence` switches the activation policy to `.regular` while an editor or Settings window is open, which puts the app in the Dock and ⌘Tab and shows the `MainMenu` bar. It switches back when they close.

**Every trigger ends in `CaptureController.start(_:)`.**
- Global hot keys: Carbon `RegisterEventHotKey` in `HotKeyCenter`, registered from `Preferences.shortcuts`.
- The status-bar menu.
- `cropmark://<action>` links, handled by `AppDelegate.application(_:open:)`.
- The Logi plugin. Its commands just `open cropmark://…`.

`CommandID` (in `Preferences.swift`) names those actions. Link hosts are `CommandID` raw values, lowercased.

**Capture flow** (`CaptureController`):
1. Permission check.
2. `ScreenCapturer.captureDisplays` grabs every display with `SCScreenshotManager`, excluding Cropmark's own windows. Pins and toasts therefore never appear in captures.
3. Per mode:
   - full screen and last area crop directly
   - area, text and scrolling show `SelectionOverlayController`: one window per screen with the frozen image, plus window rects from `CGWindowList` for click-to-capture
4. The result goes to `deliver()`, which follows `Preferences.afterCapture` (editor, copy, save, pin). Text mode goes to `TextRecognizer`, which uses Vision for OCR and barcodes. Scrolling goes to `ScrollingCaptureSession`, which repeatedly captures that region through `RegionCapturer` and feeds the frames to the `ScrollStitcher` actor.

**Coordinates (the usual source of bugs).**
- Overlay and canvas views are flipped (top-left origin), so view rects map straight onto `CGImage` rows and `cropping(to:)` needs no flip.
- Selections are in points relative to their display's top-left. Pixels = points × that screen's backing scale.
- `CGDisplayBounds` and `CGWindowList` use global top-left coordinates. `NSScreen.frame` and `NSWindow` frames use bottom-left. `ScrollingCaptureSession.showChrome` shows the conversion.

**Editor.**
- `EditorWindowController` owns:
  - the `NSToolbar` actions
  - the zoom control
  - the floating SwiftUI `ToolPalette` (in a hit-test-passthrough hosting view)
  - an `EditorModel` (tool, color, size) bridged to the canvas with Combine
- `EditorCanvasView` (AppKit) holds all document state in `State { annotations, crop }`.
  - Every change goes through `commit(_:actionName:)`, which is what makes undo and redo work. Add new mutations there.
  - Annotations are stored in **image pixels, top-left**.
  - Zoom is `.fit` or `.percent`. `reservedBottom` keeps the image clear of the palette.
- `AnnotationRenderer` draws into a flipped context where 1 unit = 1 image pixel. The same code draws on screen (with a transform) and in `export`, so what you see is what's copied.
  - Blur shows a clipped piece of a pixelated copy of the whole image.
  - Step numbers are computed at draw time.

**Look and feel.** `Brand.swift` has:
- the magenta accent `#E0218A`
- `CropMarks`: the corner-mark motif used for selections, crop and the scrolling border
- `HUDLabel`: drawn capsules for overlays that redraw on every mouse move
- `View.glass(in:)`: Liquid Glass on macOS 26+, a translucent material before that
- `Keycap`

Keep magenta for the one primary or selected thing in each place.

## Gotchas

- **Swift 6 strict concurrency.**
  - AppKit types are `@MainActor`.
  - Combine sinks, C callbacks, undo handlers and sheet completions use `MainActor.assumeIsolated`.
  - `CGImage` crosses actors wrapped in `SendableImage`.
  - `static let` dictionaries holding `Any` (like attribute dictionaries) don't compile; use computed properties.
- **`@Published` emits before the value changes.** Sinks must use the emitted value, not read the property (see `AppDelegate`).
- **Signing and permission.**
  - `build.sh` signs with the first "Apple Development" certificate so macOS keeps the Screen Recording permission across rebuilds.
  - Changing the bundle ID (`local.cropmark`) or ad-hoc signing `macos/build/Cropmark.app` resets that permission.
  - `release.sh` signs ad hoc into `dist/stage` on purpose. Downloads then don't embed the certificate's email, and the everyday `macos/build/` app keeps its signature.
- **Shortcuts store only the key code and Carbon modifiers.** Key names come from the keyboard layout (`KeyboardLayout`, via `UCKeyTranslate`). Don't use `charactersIgnoringModifiers`: it applies Shift, which turns ⌘⇧4 into "⌘⇧$".
- **Logi plugin.**
  - The installed Logi Plugin Service is 6.4.x, and its `PluginApi.dll` targets .NET 10, so the plugin must target `net10.0`. Building it needs the .NET 10+ SDK.
  - `LogiPluginTool` 6.4 needs `DOTNET_ROLL_FORWARD=Major` to run on .NET 11.
  - A build also writes a development `.link` file into the plugin service's Plugins folder and reloads the plugin. `install.sh` and `release.sh` remove that link so the installed `.lplug4` is used.

## Windows port

`windows/` is a separate all-Rust port (egui + the `windows` crate); it shares behaviour with the Mac app, not code. The Mac sources in `macos/` stay as they are. Details are in `windows/README.md`; the design is in `docs/superpowers/specs/2026-11-30-windows-port-design.md`. `windows/` is a Cargo workspace: Cropmark is `windows/tools/cropmark/`, shared code goes in `windows/crates/` (`drawer-win` for Win32 helpers, `drawer-shell` for the egui window host and theme), and the one version for all tools is `[workspace.package]` in `windows/Cargo.toml`. Shared crates take a tool's names (mutex, window class, link scheme, `Run` value, accent) as parameters; Cropmark keeps its old module paths as thin wrappers or re-exports (`app/host.rs`, `app/instance.rs`, `app/registry.rs`, `app/hotkeys.rs`, `ui/theme.rs`, `ui/mod.rs`). Run these from `windows/` (cargo is at `~/.cargo/bin/cargo`):

```sh
cargo test --workspace --lib                            # unit tests
cargo clippy --workspace --all-targets -- -D warnings   # lint
cargo build --release                                   # target/release/Cropmark.exe
scripts/build.ps1 [-Run]                    # release build, install to %LOCALAPPDATA%\Programs\Cropmark
scripts/release.ps1                         # ..\dist\Cropmark-Windows-<version>.zip + SHA256SUMS-Windows.txt
cargo run -p cropmark --example make_icon   # redraw tools/cropmark/assets/cropmark.ico and app-icon-256.png
```

Clipmark (`windows/tools/clipmark/`): `cargo test -p clipmark`; `scripts/build.ps1 -Tool Clipmark [-Run]`; harness `Clipmark.exe --debug-popup --show-in-captures --grab-to out.png` (sample history, saves an image of its own popup) and `--debug-read` (reads the clipboard without changing it). Never run the real app or the ignored `clipboard_round_trip` test in an unattended session: they change or record the user's clipboard.

`Cropmark.exe --debug-…` is the Windows harness (see `windows/README.md`). It uses `settings-debug.json`, so don't touch `%APPDATA%\Cropmark\settings.json` or the clipboard while testing.

Releases are built by GitHub Actions (`.github/workflows/release.yml`) when a `v*` tag is pushed: Mac on macos-latest, Windows on windows-latest, one release with both. Keep the version in `macos/Resources/Info.plist` and `windows/Cargo.toml` in step; the workflow checks both against the tag.
