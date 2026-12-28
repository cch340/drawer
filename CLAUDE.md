# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is

This repo is **Drawer** (`github.com/cch340/drawer`, formerly `cropmark`): a suite of small utility apps for macOS and Windows. It holds Cropmark, a screenshot and markup tool, Clipmark, a clipboard history (see `windows/tools/clipmark/README.md` and `docs/modules/clipmark.md`), Typemark, text replacement (see `windows/tools/typemark/README.md` and `docs/modules/typemark.md`), Tilemark, window layouts, on the Mac only (see `docs/modules/tilemark.md`), and Screenmark, screen recording (see `windows/tools/screenmark/README.md` and `docs/modules/screenmark.md`). On both platforms they run inside one app called Drawer: `Drawer.exe` in the tray on Windows, `Drawer.app` in the menu bar on the Mac. Layout:

- `macos/`: the Mac app, Drawer. Swift package (`macos/Package.swift`, `macos/Sources/Drawer/`, `macos/Resources/`, `macos/scripts/`). The shell (app delegate, settings, shortcuts, harness, shared UI) is at the top of `Sources/Drawer/`; the tools are in `Sources/Drawer/Cropmark/`, `Sources/Drawer/Clipmark/`, `Sources/Drawer/Typemark/`, `Sources/Drawer/Tilemark/` and `Sources/Drawer/Screenmark/`.
- `windows/`: the Windows app, Drawer (Cropmark, Clipmark, Typemark and Screenmark). Rust (see "Windows port" below).
- `integrations/CropmarkPlugin/`: Logi Options+ plugin in C#, shared by both.
- `docs/`: module write-ups, design notes, and `platforms.md` (what the Mac and Windows apps each have). Release files from both platforms go to the repo-root `dist/`.

The Mac app is a native macOS (14+) menu bar app. Swift 6 package, AppKit with some SwiftUI, no Xcode project. User-facing docs are in README.md.

## New work: its own worktree and branch

**Every new piece of work (a feature, a fix, docs) starts in a new worktree on a new branch from `origin/main`, before the first edit.** Never edit in the main folder or on whatever branch it's on: other work, often another session's, is going on there uncommitted. This needs no asking.

```sh
git fetch origin
git worktree add --no-track -b win/<name> .claude/worktrees/<name> origin/main   # mac/<name> for the Mac app, docs/<name> for docs only
```

Then switch the session into it (`EnterWorktree` with `path`) and do everything there: edits, builds, checks, commits.

- One piece of work per worktree. If the person asks for something unrelated halfway, it gets another one.
- Going on with work that already has a branch: use that branch's worktree (`git worktree list`), not a new one.
- Work that needs another branch that isn't merged yet starts from that branch; say so.
- Each worktree has its own build folder, so the first build there takes a while. Don't share `target/` with the main folder.
- Once its branch is merged, remove it with `git worktree remove .claude/worktrees/<name>`. If git refuses because of uncommitted files, show them to the person rather than forcing it.

## Mac and Windows: keep `docs/platforms.md` true

The two apps share behaviour, not code. `docs/platforms.md` says what each has, what's still to do on one of them, and logs every feature and fix. **After adding, changing or fixing something in either app, update it in the same change**, before saying the work is done:
- its row under Features, and a line at the top of the Log
- when the other app needs it too, a line under Still to do. For a fix, look in the other app's code for the same bug first; don't assume.

A Stop hook (`.claude/hooks/platform-doc.sh`, from `.claude/settings.json`) asks for this once per state of the code when Swift, Rust or plugin code changed and the page didn't. A refactor with nothing new for the user needs no entry.

## Commands

Run the Mac commands from `macos/` (the scripts themselves work from any folder):

```sh
scripts/build.sh run            # release build → build/Drawer.app, signed, then relaunch it
CONFIG=debug scripts/build.sh   # faster compile
swift build                     # compile check only (debug), output in .build/debug/Drawer
scripts/checks.sh               # builds, then runs every check GitHub runs on a pull request
scripts/release.sh              # empties ../dist, then makes Drawer-macOS-<version>.dmg (Apple silicon + Intel) + appcast.xml + Logi plugin .lplug4 + SHA256SUMS.txt. Needs the release keys in ~/.drawer-release
scripts/check-updater.sh        # updates a throwaway copy for real, checks that it can still read its clipboard history, and that tampered updates are refused (20 s, no windows)
scripts/check-front.sh          # what Return opens in Drawer's panel gets in front of the app you're in, Drawer's windows and other apps (takes the keyboard for 9 s)
scripts/make-dmg.sh Drawer.app out.dmg   # just the installer, from an app already built
swift scripts/make-dmg-background.swift  # redraw dmg/background.tiff, the picture in the installer's window
swift scripts/make-icon.swift   # redraw Resources/AppIcon.icns (+ AppIcon-preview.png)
../integrations/CropmarkPlugin/install.sh   # build + install the Logi plugin (.NET 10+ SDK, LogiPluginTool)
```

The version lives in `macos/Resources/Info.plist` (`CFBundleShortVersionString`). Release file names come from it.

There's no test suite and no linter. Check changes with `DebugHarness` (`macos/Sources/Drawer/DebugHarness.swift`): run `swift build` in `macos/`, then `.build/debug/Drawer <flag>`:

- `--debug-render img.png --out out.png`: draws every annotation type and checks the ruler's edge finding. Read `out.png` to verify.
- `--debug-stitch tall.png --frame-height N --steps 40,120,…`: simulates scrolling and stitching. It prints whether the result is "identical to the original".
- `--debug-fullpage tall.png [--per-point 2] [--start Y] [--inverted] [--instant] [--lazy N]`: full page capture on a simulated page. It prints whether the result is "identical to the original".
- `--debug-ocr img.png`, `--debug-zeros` (OCR's rule for digits read as letters), `--debug-keys` (shortcut names and macOS clash detection).
- Clipmark: `--debug-clipmark-checks` (store, search, model and clipboard rules; prints PASS/FAIL per check), `--debug-read` (what Clipmark would keep from the clipboard as it is; reads only, prints no content), `--debug-popup [--query text] [--filter images] [--edit] [--show-in-captures]` (the history over sample clips in an in-memory store; `--filter invoices` opens the sample collection, `--edit` starts with the selected clip being edited). The popup takes the keyboard, so what the person is typing lands in it: open it only when needed, one at a time.
- The welcome window: `--debug-welcome-checks` (pure), `--debug-welcome welcome|import|tools|permissions|ready [--missing-permissions] [--sync waiting|found|on|syncing]` (a step of it over samples; saves no step). How it works, and what must not start before it's done, is in `docs/modules/app-shell.md`.
- Drawer's panel: `--debug-launcher-checks` (also sums, conversions and ranking, from `shared/panel-cases.json`), `--debug-launcher [--query rec] [--tool cropmark] [--recording running|paused] [--used] [--snippets] [--clips] [--allow] [--preview] [--real]` (sample apps and files unless `--real`; `--snippets`, `--clips`: samples of those too), `--debug-file-search rea` (counts and times, no names), `--debug-space-guide spotlight|free|tried|on [--other Raycast]` (the ⌘Space guide; changes nothing). Text actions: `--debug-action-checks`, `--debug-actions [--text "…"] [--from-clipboard|--read-only]`. Choosing in either panel only prints it; both take the keyboard while open.
- Typemark: `--debug-typemark-checks`, `--debug-expand "Today ;date, ok"`, `--debug-snippets [--select ";reply"|kept]`, `--debug-form ";reply"`, `--debug-search`. None watches the keyboard or types; the real app does both, so don't run it unattended with Typemark on.
- Export and Import: `--debug-transfer-checks`, `--debug-settings 0 --transfer export|import|windows|password` (that sheet over the samples).
- Sync: `--debug-sync-checks` (the shared cases, and two Macs against a pretend Google), `--debug-settings 8 --sync on` (the page in one of the states in `docs/modules/sync.md`; nothing signs in).
- `--debug-menu [cropmark,tilemark] [--update 1.3.0]`: the menu bar menu as text; opens nothing. `--debug-settings 9 --updates [--update 1.3.0]`: About, with its Updates as in a release.
- Tilemark: `--debug-tilemark-checks` (pure), `--debug-tilemark-live` (moves two windows of its own through Accessibility, no others).
- Screenmark: `--debug-screenmark-checks` (pure), `--debug-own-windows` (which of Drawer's own windows are in a capture and a recording), `--debug-record-check --out f.mp4 [--pause-at S --pause-for S]` and `--debug-screenmark flow|polish --out folder` (record a small window the harness draws, for real; the computer's sound is in it, and with `--full` the whole screen: delete the files after), `--debug-screenmark ready|counting|recording|paused|saving|done`, `--debug-screenmark editor --file f.mp4`, `--debug-export f.mp4 --out out.mp4|out.gif`, `--debug-compress f.mp4 --out out.mp4 [--goal best|balanced|small|25]`, `--debug-screenmark compress --file f.mp4`. One recording check at a time. More in `docs/modules/screenmark.md`.
- Split Rows: `--debug-split-checks` (finding rows, row text, the real OCR on a drawn table), `--debug-split-rows [img.png] [--out dir]` (the cuts, columns and each row's text; no UI), `--debug-split [img.png] [--into]` (the editor in Split Rows over a sample Clipmark; the sample table when no image), `--debug-queue` (the paste-in-order panel).
- Window flags print ` ID n` at the end of each `WINDOW` line: `screencapture -x -o -l<n> file.png` grabs that window even when it's behind others (the harness can't come to the front over VS Code). With the screen locked that fails: add `--grab-to out.png`, and the harness draws its window (or its sheet) to the file itself.
- `--debug-editor img.png [--scale 1] [--zoom 200] [--for-clip] [--width 500]` (`--for-clip`: clip mode, with Update Clip; `--width`: made too narrow, to check that it widens), `--debug-pin`, `--debug-overlay`, `--debug-settings 0-9 [--missing-permissions]`, `--debug-toast`, `--debug-capture area|fullscreen|text|scrolling|fullpage`. Add `--theme light|dark` and `--accent teal` to see a window in another appearance. These open real UI and print `WINDOW x,y,w,h` (top-left global points) and `MOUSE x,y`. Add `--scroll-down` for the end of a page that scrolls. Add `--quit-after N`, then `screencapture -x -o -l<ID> file.png` (the ID ends the `WINDOW` line) to look at just that window, even behind VS Code.

Things to know about the harness:
- It runs unbundled. It uses the terminal's Screen Recording permission and the UserDefaults domain `Drawer`, not the app's `local.cropmark`, so test data there doesn't touch the real settings.
- You can't send key presses or clicks to test interactions. An Esc sent to VS Code would interrupt the session. For the same reason, don't run `--debug-capture fullpage` unattended: it moves the pointer and scrolls whatever is under it.
- `ScrollStitcher` matching takes about 1 s per frame in debug builds and about 20 ms in release. Time it with `swift build -c release`.

## Architecture

Each area has a deeper write-up in `docs/modules/` (index: `docs/modules/README.md`): app shell, capture, selection overlay, editor, annotations, scrolling capture, Clipmark, settings and shortcuts, shared UI, the Logi plugin, and tooling. Read the relevant one before changing that area, and update it when you change how the area works.

**Entry and lifetime.**
- `App.swift` runs `DebugHarness` when a `--debug-*` flag is given; otherwise it starts `AppDelegate`.
- The app is `LSUIElement` (menu bar only). `DockPresence` switches the activation policy to `.regular` while an editor or Settings window is open, which puts the app in the Dock and ⌘Tab and shows the `MainMenu` bar. It switches back when they close.

**Every capture trigger ends in `CaptureController.start(_:)`.**
- Global hot keys: Carbon `RegisterEventHotKey` in `HotKeyCenter`, registered from `Preferences.shortcuts`.
- The status-bar menu.
- `cropmark://<action>` links, handled by `AppDelegate.application(_:open:)`.
- The Logi plugin. Its commands just `open cropmark://…`.

`CommandID` (in `Preferences.swift`) names those actions. Link hosts are `CommandID` raw values, lowercased.

**Capture flow** (`CaptureController`):
1. Permission check.
2. `ScreenCapturer.captureDisplays` grabs every display with `SCScreenshotManager`, leaving out Drawer's own windows but for those marked in `CaptureVisibility` (Settings, Snippets, the panels). Pins, toasts and editors therefore never appear in captures; recordings follow the same list.
3. Per mode:
   - full screen and last area crop directly
   - area, text, scrolling and full page show `SelectionOverlayController`: one window per screen with the frozen image, plus window rects from `CGWindowList` for click-to-capture
4. The result goes to `deliver()`, which follows `Preferences.afterCapture` (editor, copy, save, pin). Text mode goes to `TextRecognizer`, which uses Vision for OCR and barcodes. Scrolling goes to `ScrollingCaptureSession`, which repeatedly captures that region through `RegionCapturer` and feeds the frames to the `ScrollStitcher` actor. Full page is the same session with `auto: true`: `FullPageCapture` scrolls the page itself with posted scroll-wheel events (Accessibility permission), to the top and then down to the end.

**Coordinates (the usual source of bugs).**
- Overlay and canvas views are flipped (top-left origin), so view rects map straight onto `CGImage` rows and `cropping(to:)` needs no flip.
- Selections are in points relative to their display's top-left. Pixels = points × that screen's backing scale.
- `CGDisplayBounds` and `CGWindowList` use global top-left coordinates. `NSScreen.frame` and `NSWindow` frames use bottom-left. `ScrollingCaptureSession.showChrome` shows the conversion.

**Editor.**
- `EditorWindowController` owns:
  - the toolbar (`EditorToolbar`, a SwiftUI bar at the top of the content, not an `NSToolbar`, so no button is ever hidden) and the minimum width that goes with it (`neededWidth`)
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

**Drawer shell and Clipmark.**
- `AppDelegate` is the shell: the menu bar menu, hot keys (registered only for tools that are on, `DrawerTool` / `Preferences.isEnabled`), links, and at launch it quits a running old `Cropmark` executable (same bundle ID).
- `ClipmarkController` polls `NSPasteboard.changeCount` every 0.4 s, decides what to keep (`ClipboardIO.decide`: files, then text, then image), and stores it in `ClipStore` (SQLite, same schema as Windows; text, app, images and formatting sealed with AES-GCM, key in the Keychain, dedup by HMAC). The popup is a non-activating `NSPanel` with SwiftUI inside (`ClipmarkPopup.swift`); paste writes the clip with Clipmark's own marker type and posts ⌘V (Accessibility).
- The panel (⌃⇧D, or opening Drawer again) is in `Panel/`: it opens apps and files, works out sums, searches the web and starts every feature. `PanelRanking.rows` is the whole list for what's typed; its rules are in `shared/panel-cases.json`. A new feature gets its line in `Launcher.entries` (and a `Feature` case when it isn't a `CommandID`). The app behind has the keys again before the feature starts, and Return acts when it's let go; keep both.
- Text actions (`Clipmark/TextActions*.swift`): `TextAction` is pure; `TextActionsController` presses ⌘C to read the selection once the shortcut's keys are let go, keeps that copy out of the history and puts the clipboard back. Each action is also a `CommandID`.
- Split Rows crosses both tools: the editor's `SplitModel`/`SplitBar` (`Cropmark/SplitRows.swift`, cuts by `RowSplitter`, row text by `TextRecognizer.words`) hand a `RowBatch` to `SplitRowsBridge.deliver`, which `AppDelegate` points at Clipmark's `addCollection`/`appendToCollection`; `SplitRowsBridge.collections` offers Clipmark's collections (nil when Clipmark is off). Paste in order (⌘↩ on a collection row) watches ⌘V/Esc with a global `NSEvent` monitor and ignores Clipmark's own ⌘V by its `eventSourceUserData` mark.
- `TypemarkController` expands snippets. `KeyWatcher`'s active event tap runs on its own thread (never make it wait for the main one) and holds back the key that finishes an abbreviation; every event Drawer posts carries `ClipmarkController.ownEventMark` so it isn't taken for typing. `snippets.json` and the variables are the same as on Windows: change both. Off by default.
- `TilemarkController` moves the window in front: `TileLayout.plan` (pure) decides where, `TargetWindow` does it through Accessibility. Each `TileAction` is a `CommandID` with the same raw value. Mac only, off by default.
- `ScreenmarkController` records the screen: Cropmark's selection overlay, a bar, `ScreenRecorder` (ScreenCaptureKit into a fragmented MP4, finished at the end or at the next launch), then a panel or the editor. Drawer's own windows are never in a recording but for those in `Options.ownWindows` (the rings, the camera, and `CaptureVisibility`'s). `RecordingScene` draws the preview, the exported video and the GIF alike. Read "Things to know before changing it" in `docs/modules/screenmark.md` first. On by default.
- Export and Import (`Transfer/`, Settings › General): a `.drawer` file of settings, snippets and clips, sealed with a password when it holds clips. A new setting goes in `TransferFile.Settings` and both halves of `Transfer`. See `docs/modules/transfer.md`.
- Editing a clip: text is edited in the popup (`ClipmarkPopupModel.editing`, `ClipStore.updateText`). An image goes the other way across the tools: `ClipmarkController.onEditImage`, which `AppDelegate.editClip` points at Cropmark's editor in clip mode (`EditorWindowController.ClipEdit`), and Update Clip comes back through `replaceImage`.
- Details in `docs/modules/clipmark.md`, `docs/modules/typemark.md`, `docs/modules/tilemark.md`, `docs/modules/screenmark.md` and `docs/modules/editor.md`.

**Updates** (`Updater.swift`, Sparkle): only in a release (`UPDATES=1`); `build.sh` leaves `SUFeedURL` out of any other build. Releases are signed with our own certificate and update key from `~/.drawer-release`: never commit, print or replace them. Read `docs/modules/updates.md` before changing signing, `Info.plist`'s `SU…` keys or the release files.

**Look and feel.** `Brand.swift` has:
- the accent, `Brand.accentColor` / `Brand.accent`: the color chosen in Settings → Appearance (`Preferences.accent`, magenta `#E0218A` by default). Use it for chrome; annotations are content and keep `Brand.magenta` as just one palette color. `NSApp.appearance` follows `Preferences.appearance`.
- `CropMarks`: the corner-mark motif used for selections, crop and the scrolling border
- `HUDLabel`: drawn capsules for overlays that redraw on every mouse move
- `View.glass(in:)`: Liquid Glass on macOS 26+, a translucent material before that
- `Keycap`

Keep the accent for the one primary or selected thing in each place.

## Gotchas

- **Swift 6 strict concurrency.**
  - AppKit types are `@MainActor`.
  - Combine sinks, C callbacks, undo handlers and sheet completions use `MainActor.assumeIsolated`.
  - `CGImage` crosses actors wrapped in `SendableImage`.
  - `static let` dictionaries holding `Any` (like attribute dictionaries) don't compile; use computed properties.
- **Coming to the front:** use `NSApp.comeForward()` (`DockPresence.swift`), never `NSApp.activate()`. macOS refuses the plain one unless the person clicked on Drawer, so a window opened with Return or a shortcut ended up behind the app in front. `scripts/check-front.sh` checks it; the harness run from a terminal can't.
- **`@Published` emits before the value changes.** Sinks must use the emitted value, not read the property (see `AppDelegate`).
- **Signing and permission.**
  - `build.sh` signs with the first "Apple Development" certificate so macOS keeps the Screen Recording permission across rebuilds.
  - Changing the bundle ID (`local.cropmark`) or ad-hoc signing `macos/build/Drawer.app` resets that permission. The bundle ID stayed `local.cropmark` when the app became Drawer, on purpose, so permissions and settings carried over.
  - `release.sh` signs with our own certificate (`scripts/with-signing.sh`), the same for every release, so an update keeps its permissions. It does **not** keep Keychain access: without a Developer ID, macOS ties an item to the exact build. `HistoryKey` passes Clipmark's key from one version to the next; test anything about it in the login keychain (`scripts/check-updater.sh`), because a keychain made with `security create-keychain` doesn't check this. Downloads don't embed the Apple certificate's email, and the everyday `macos/build/` app keeps its signature.
- **Shortcuts store only the key code and Carbon modifiers.** Key names come from the keyboard layout (`KeyboardLayout`, via `UCKeyTranslate`). Don't use `charactersIgnoringModifiers`: it applies Shift, which turns ⌘⇧4 into "⌘⇧$".
- **Logi plugin.**
  - The installed Logi Plugin Service is 6.4.x, and its `PluginApi.dll` targets .NET 10, so the plugin must target `net10.0`. Building it needs the .NET 10+ SDK.
  - `LogiPluginTool` 6.4 needs `DOTNET_ROLL_FORWARD=Major` to run on .NET 11.
  - A build also writes a development `.link` file into the plugin service's Plugins folder and reloads the plugin. `install.sh` and `release.sh` remove that link so the installed `.lplug4` is used.

## Windows port

`windows/` is a separate all-Rust port (egui + the `windows` crate); it shares behaviour with the Mac app, not code. The Mac sources in `macos/` stay as they are. Details are in `windows/README.md`; the original design is in `docs/superpowers/specs/2026-11-30-windows-port-design.md`.

`windows/` is a Cargo workspace, and the Windows app is **Drawer**: one `Drawer.exe` (`windows/drawer/`) that runs every tool in one process, with one tray icon, one Settings window and one sign-in entry.
- Tools are libraries: Cropmark `windows/tools/cropmark/`, Clipmark `windows/tools/clipmark/`, Typemark `windows/tools/typemark/`, Screenmark `windows/tools/screenmark/`. Each tool's `app::App` owns its windows and logic. Drawer owns the event loop and calls each tool: `start`, `window_event` (for windows the tool `owns`), `push` (the tool's events arrive wrapped in `DrawerEvent`), `update` (returns when it wants to run again), `append_menu`, `take_requests` (`ToolRequest::OpenSettings`/`MenuChanged`), `settings_mut`, `set_enabled`, `pause_shortcuts`, `shortcuts_changed`.
- A tool posts events through `drawer_shell::Proxy<ItsEvent>` (not winit's `EventLoopProxy`), so they can travel inside `DrawerEvent`.
- All hosts share one wgpu device through a `GpuPool`. After a GPU loss, a new device is made only once every host has let go of the old one.
- Settings is Drawer's (`drawer/src/settings_window.rs`) and changes each tool's settings directly. Each tool keeps its own settings file (`%APPDATA%\Cropmark`, `%APPDATA%\Clipmark`, `%APPDATA%\Typemark` with its `snippets.json`, `%APPDATA%\Screenmark`); Drawer's own is `%APPDATA%\Drawer\settings.json` (which tools are on).
- Shared code is in `windows/crates/`: `drawer-win` for Win32 helpers, `drawer-shell` for the egui window host, theme, Settings widgets and shortcut recorder.
- Shared crates take a tool's names (mutex, window class, link scheme) as parameters. The look is global: `drawer_shell::theme::set_appearance` (theme and one accent for every tool, from Drawer's settings); use `theme::accent()`, not a fixed color, for UI chrome, and `Host::restyle` after it changes. Colors come from `drawer_shell::style` (a light and a dark `Palette`, Windows 11's Settings as the model; a test checks text contrast) and controls from `drawer_shell::widgets` (cards, setting rows, switches, chips, keycaps, sidebar items): use them rather than egui's stock look or hand-picked grays. Cropmark's own colors (`ui::brand::MAGENTA`) and the editor's annotation palette are content, not chrome.
- Split into rows crosses both tools: Cropmark's editor (`editor/split_ui.rs`, cuts found by `split.rs`, row text by `capture::ocr::recognize_words`) emits `AppEvent::RowsReady`; Drawer takes `take_row_batches` and calls Clipmark's `add_collection` (or `append_to_collection` when the batch names one in `into`), and keeps Cropmark's list of collections current with `cropmark::split::set_collections`. Read the text again (a collection chip's menu) goes the other way: Drawer takes Clipmark's `take_rereads`, `cropmark::reread` corrects the saved text word by word, and `correct_rows` keeps it. Collection rows are padded to at most 19 : 1 when pasted (`paste::photo_shaped`), because chat apps send thinner pictures as files. Clipmark keeps collections apart from the history (`collection`/`position` columns, never pruned or cleared) and pastes them in order with a keyboard hook (`drawer_win::keyhook`) installed only while that runs.
- The panel that starts everything (Ctrl+Shift+D, or opening Drawer again) is Drawer's: `drawer/src/launcher.rs`, with what it finds in `drawer/src/panel/` (apps, files, snippets and clips, sums, conversions, the web, ranking: the Mac's rules, partly in `shared/panel-cases.json`). A new feature gets a `Feature` there, with its entry in `entries` and what it does in `Drawer::start_feature`. The app behind gets the focus back before the feature starts, and Enter acts when it's let go; keep both (see "The panel" in `windows/README.md`).
- Text actions are Clipmark's: `actions.rs` (pure), `actions_panel.rs`, and `app/selection.rs`, which types Ctrl+C to read the selection. It waits for the shortcut's keys to be let go (a held letter would be typed over the selection), never presses Ctrl+C in a terminal, and puts the clipboard back; keep all three. An action's own shortcut (`Settings::action_shortcuts`, `ClipKey::Run`) skips the panel: `doing` in `selection.rs` decides, and what doesn't show in the text is said through `take_messages`. A new `Action` gets its shortcut row, export and import by being in `Action::ALL`; its serde name is in people's files, so don't rename it.
- Screenmark records on a thread of its own (`recorder.rs`) into a fragmented MP4, which `mp4.rs` turns into an ordinary one. Read "Things to know before changing it" in its README first: each came from a real bug, some of which lost recordings. The preview and the export both draw through `compose::Scene`. `drawer-shell` holds what it shares with Cropmark: choosing an area (`area`, `screen`, `windows_list`, `marks`) and see-through windows (`layered`).
- The welcome window (`drawer/src/welcome.rs`) is for a new install only (`install::is_new_here`: none of the data folders exist). Its step is `DrawerSettings::welcome`; while that's set, `Tools::set_clipmark_enabled` and `set_typemark_enabled` note the choice but don't start the tool. Start those two only through them.
- `drawer/src/migrate.rs` takes over from the old standalone exes: it holds their mutexes so an old `Cropmark.exe` hands over, and moves their `Run` values to `Drawer`.
- The one version for everything is `[workspace.package]` in `windows/Cargo.toml`.

Run these from `windows/` (cargo is at `~/.cargo/bin/cargo`):

```sh
cargo test --workspace --lib                            # unit tests
cargo clippy --workspace --all-targets -- -D warnings   # lint
cargo build --release -p drawer                         # target/release/Drawer.exe
scripts/build.ps1 [-Run]                    # release build, install to C:\Program Files\Drawer as an accessibility app (uiAccess; Windows asks once)
scripts/release.ps1                         # ..\dist\Drawer-Setup-<version>.exe + Drawer-Windows-<version>.zip + SHA256SUMS-Windows.txt
scripts/check-installer.ps1                 # installs, updates, moves and uninstalls a debug build in a sandbox (2 min; no prompts, doesn't touch the real Drawer)
cargo run -p drawer --example make_icon     # redraw drawer/assets/drawer.ico and app-icon-256.png (drawn in drawer/src/icon.rs)
```

`Drawer.exe --debug-…` is the harness for everything:
- `--debug-settings 0-8 [--grab-to out.png] [--theme dark] [--accent teal] [--lose-gpu-after S] [--transfer export|import --file f.drawer] [--update 1.3.0 --update-state downloading]`: the Settings window over sample tools (`--transfer`: General's Export or Import panel; `8 --update`: About with its Updates; `7 --sync on`: Sync, in one of the states in `docs/modules/sync.md`).
- `--debug-launcher [--query rec] [--tool cropmark] [--recording running|paused] [--used] [--real] [--preview] [--texts]`: the panel, over sample tools, apps and files (`--real`: this PC's apps and files; `--preview`: a file beside the list; `--texts`: sample snippets and clips too); choosing something only prints it.
- `--debug-welcome welcome|import|tools|permissions|ready [--file f.drawer] [--sync waiting|found|on|syncing]`: a step of the window a new install starts with (`import` needs the file).
- `--debug-popup`, `--debug-actions`, `--debug-read`: Clipmark's.
- `--debug-snippets`, `--debug-expand "typed text"`, `--debug-form ;reply`, `--debug-search`: Typemark's (none watches the keyboard or types).
- `--debug-screenmark …`, `--debug-record-check`, `--debug-export`, `--debug-compress`, `--debug-video`: Screenmark's (they record only a window Drawer draws, but the computer's sound too: delete the files after). `--debug-record` records the real screen: not unattended.
- Every other flag is Cropmark's (see `windows/README.md`).

Harness rules:
- Flags use debug settings files or sample data, so don't touch the real `%APPDATA%` settings or the clipboard while testing.
- Windows are hidden from captures, so add `--show-in-captures` when grabbing one.
- Never run `Drawer-Setup-*.exe`, or `Drawer.exe` with `--quit`, `--uninstall`, `--forget`, `--remove-installed`, `--install-update` or `--set-up-access`, without `DRAWER_SANDBOX` set (debug builds only): they act on the user's own Drawer.
- Never run the real app, or the ignored `clipboard_round_trip` test, in an unattended session: they change or record the user's clipboard, and Typemark's keyboard hook types into whatever app has the focus. Turning on Win+V or Win+S, or "Restart File Explorer", changes the user's Explorer settings and closes their Explorer windows.

Every pull request is checked by GitHub Actions (`.github/workflows/checks.yml`): the Windows tests and lint when `windows/` changed, the Mac's build and its `--debug-…-checks` when `macos/` changed. So Mac code written on a Windows PC gets built and checked there. Add a new pure Mac check to the list in `macos/scripts/checks.sh`, which it runs. The OCR tests run only locally.

**Don't wait for GitHub's Macs when this machine is a Mac.** They're scarce (15 to 50 minutes, or none at all). If a Mac job is queued, do its work here instead:
- **A pull request's Mac check:** run `macos/scripts/checks.sh` on the branch, merged with `origin/main`. When it passes, that stands in for GitHub's Mac check; say so in the pull request. Windows checks still have to pass on GitHub. A Mac check that ran on GitHub and failed is a real failure: GitHub's compiler is older and refuses things this one lets through.
- **The Mac's part of a release:** follow "Building the Mac's part on your own Mac" in README.md's Releasing. This changes where it's built, not whether to publish: that still needs the person's go-ahead.

On a Windows PC, wait for GitHub's Mac.

Releases are built by GitHub Actions (`.github/workflows/release.yml`) when a `v*` tag is pushed: Mac on macos-latest, Windows on windows-latest, one release with both. A job of its own signs `windows-update.json`, the list Windows copies read to update. Read `docs/modules/updates.md` before changing `updates.rs`, `install.rs`, `installer/drawer.iss` or the release files. `.github/scripts/release-parts.sh` checks the versions in `macos/Resources/Info.plist` and `windows/Cargo.toml` against the tag: an older one in `Cargo.toml` releases the Mac alone, an older one in `Info.plist` releases Windows alone, and a `vX.Y.Z-mac` tag adds the Mac to that release later.