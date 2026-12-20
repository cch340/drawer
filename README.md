<img src="macos/Resources/AppIcon-preview.png" width="112" alt="Cropmark icon">

# Cropmark

A menu bar app for macOS that captures your screen, then lets you mark up, measure and read what you captured.

![The Cropmark editor with arrows, a box, an oval, a highlight, numbered steps, text and a blurred area](docs/images/editor.png)

## What it does

- **Capture** an area (drag, or click a window), the full screen, the same area as last time, a long page while you scroll, or a whole page that Cropmark scrolls for you. Captures can wait 3 or 10 seconds first.
- **Mark up** with arrows, lines, boxes, ovals, a pen, a highlighter, text, numbered steps and blur. Pick any color and one of four sizes; select, move, recolor and resize what you've drawn; crop; undo.
- **Measure and read.** While selecting, a magnifier shows the pixel color under the pointer. In the editor, a ruler measures the distance to the nearest edges. Copy Text reads the text or QR code in any area, on your Mac, using Apple's Vision framework.
- **Share** by copying, saving a PNG, dragging the image into another app, or pinning it above all your windows.

## Install

Needs macOS 14 Sonoma or later. The glass look appears on macOS 26 and later.

1. Download `Cropmark-<version>.zip` from [Releases](../../releases), unzip it, and move **Cropmark.app** to Applications.
2. Open Cropmark. It isn't notarized by Apple, so macOS blocks it the first time. Go to **System Settings → Privacy & Security**, scroll to the message about Cropmark, and click **Open Anyway**.
3. Press **⌃⇧2**. macOS asks for Screen Recording permission: turn on Cropmark in **System Settings → Privacy & Security → Screen & System Audio Recording**, then quit Cropmark (menu bar icon → Quit Cropmark) and open it again.

Cropmark lives in the menu bar. While an editor or Settings window is open it also shows in the Dock and in ⌘Tab.

Full page capture (⌃⇧6) scrolls the page for you, which macOS allows only with **Accessibility** permission. The first time, macOS asks: turn on Cropmark in **System Settings → Privacy & Security → Accessibility**, then press ⌃⇧6 again.

**On Windows 11:** Cropmark comes inside **Drawer**, one tray app that also has Clipmark, a clipboard history. Download `Drawer-Windows-<version>.zip` from [Releases](../../releases), unzip it, and run `Drawer.exe`. (Up to version 1.1.0 the download was `Cropmark-Windows-<version>.zip` with `Cropmark.exe`; Drawer takes over its settings.) Keep it somewhere permanent, for example `%LOCALAPPDATA%\Programs\Drawer\`. It isn't signed, so SmartScreen may warn the first time: click **More info → Run anyway**. Drawer lives in the notification area (tray). See [windows/README.md](windows/README.md).

## Shortcuts

Change these in **Settings → Shortcuts**.

| Shortcut | Does |
|---|---|
| ⌃⇧1 | Capture the full screen |
| ⌃⇧2 | Capture an area |
| ⌃⇧3 | Copy the text in an area |
| ⌃⇧4 | Scrolling capture |
| ⌃⇧5 | Capture the last area again |
| ⌃⇧6 | Full page capture (Cropmark scrolls for you) |

**While selecting:** drag to select, click a window to take just that window, press **C** to copy the color under the pointer, and press **Esc** or right-click to cancel.

**In the editor:**

| Key | Tool or action |
|---|---|
| V | Select: drag to move, arrow keys nudge (Shift for 10 px), Delete removes |
| A, L, R, O | Arrow, line, box, oval (hold Shift for 45° lines and squares) |
| P, H | Pen, highlighter |
| T, N | Text (double-click text to edit it), numbered step |
| B, C, M | Blur, crop, ruler |
| [ and ] | Smaller or larger |
| ⌘+, ⌘−, ⌘0, ⌘9 | Zoom in, zoom out, actual size, fit to window (pinch and ⌘-scroll work too) |
| ⌘C, ⌘S, ⌘Z | Copy, save as PNG, undo |
| Esc | Close the editor (it asks first if you haven't copied or saved) |

## Settings

<img src="docs/images/settings.png" width="360" alt="Cropmark's Capture settings">

- **General:** open at login, shutter sound.
- **Appearance:** light, dark, or the macOS setting (the default), and one accent color for Cropmark's own controls and marks: magenta (the default), the macOS accent color, or nine others. Open windows change at once. Annotation colors don't change.
- **Capture:** what happens after a capture (open the editor, copy, save, copy and save, or pin), whether Copy closes the editor, and the save folder.
- **Shortcuts:** record your own. Cropmark warns you if macOS or another app already uses one.

## Start captures from other apps

Cropmark answers these links, so anything that can open a link can start a capture: Terminal (`open cropmark://area`), the Shortcuts app ("Open URLs"), Raycast, or a Logitech mouse button.

| Link | Does |
|---|---|
| `cropmark://area` | Capture an area |
| `cropmark://fullscreen` | Capture the full screen |
| `cropmark://text` | Copy the text in an area |
| `cropmark://scrolling` | Scrolling capture |
| `cropmark://fullpage` | Full page capture |
| `cropmark://lastarea` | Capture the last area again |
| `cropmark://settings` | Open Settings |

### Logi Options+

The Cropmark plugin adds the six capture actions to Logi Options+, so you can put them on a mouse button.

1. Download `Cropmark-Logi-Plugin-<version>.lplug4` from [Releases](../../releases).
2. Install it with Logitech's plugin tool (needs the [.NET SDK](https://dotnet.microsoft.com/download) 10 or later):
   ```sh
   dotnet tool install --global LogiPluginTool
   DOTNET_ROLL_FORWARD=Major ~/.dotnet/tools/logiplugintool install Cropmark-Logi-Plugin-<version>.lplug4
   ```
3. In Logi Options+, pick a mouse button and choose an action from the **Cropmark** plugin. If Cropmark isn't listed, use **Restart Logi Plugin Service** in the Options+ settings.

Without the plugin, a button set to **Keystroke assignment → ⌃⇧2** does the same thing.

## Build from source

Needs Xcode 16 or later (Swift 6).

```sh
git clone https://github.com/cch340/drawer.git
cd drawer
macos/scripts/build.sh run
```

`macos/scripts/build.sh` builds `macos/build/Cropmark.app` and signs it with your first Apple Development certificate, so macOS keeps the Screen Recording permission from one build to the next. Without a certificate it signs ad hoc, and you may need to grant the permission again after each build. Set `SIGN_IDENTITY` to choose a certificate.

Other scripts:

| Script | Does |
|---|---|
| `macos/scripts/release.sh` | Builds the Mac release downloads into `dist/` |
| `windows\scripts\release.ps1` | Builds the Windows release download into `dist\` |
| `swift scripts/make-icon.swift` (from `macos/`) | Redraws the app icon |
| `integrations/CropmarkPlugin/install.sh` | Builds and installs the Logi Options+ plugin |

### Where things are

How each part works is written up in [docs/modules](docs/modules/README.md). The main files:

| Path | What's in it |
|---|---|
| `macos/Sources/Cropmark/CaptureController.swift` | Capture flow: permission, grabbing screens, what happens after |
| `macos/Sources/Cropmark/SelectionOverlay.swift` | The frozen-screen selection with magnifier and window picking |
| `macos/Sources/Cropmark/EditorWindowController.swift`, `EditorCanvasView.swift` | The editor: toolbar, tool palette, drawing, zoom, undo |
| `macos/Sources/Cropmark/Annotations.swift` | Annotation types and how they're drawn and exported |
| `macos/Sources/Cropmark/ScrollStitcher.swift`, `ScrollingCapture.swift` | Scrolling capture |
| `macos/Sources/Cropmark/TextRecognizer.swift` | Text and QR code reading |
| `macos/Sources/Cropmark/Preferences.swift`, `SettingsWindow.swift` | Settings and shortcuts |
| `macos/Sources/Cropmark/DebugHarness.swift` | Opens single parts of the app for testing (see the comment at the top) |
| `integrations/CropmarkPlugin/` | The Logi Options+ plugin (C#, Logi Actions SDK) |

## Known limitations

- Scrolling capture works scrolling down only. Fixed footers and lists of identical rows can confuse it.
- **Full page capture** selects an area the same way, then scrolls it for you: to the top first, then down to the end (the pointer moves over the area while it runs, so leave the mouse alone; Done stops early and keeps what it has). It works in any app that scrolls, not only browsers, but it sees the page as it's shown, so a header that stays at the top of the page can repeat in the picture.
- A selection can't span two displays.
- Cropmark leaves its own windows out of captures, so pinned screenshots never appear in new ones.
- Release builds aren't notarized, so macOS asks you to allow the app the first time (see [Install](#install)).

## Windows

There's also a Windows 11 version, written in Rust, in [windows/](windows/README.md). It has the same shortcuts, tools and `cropmark://` links, and runs inside **Drawer**, a tray app that also has Clipmark, a clipboard history. Only Windows can split a table screenshot into rows (it sends them to Clipmark). To build and install it, run `windows\scripts\build.ps1 -Run` from PowerShell; see [windows/README.md](windows/README.md) for the rest.

## Releasing

One tag releases both apps. GitHub Actions (`.github/workflows/release.yml`) builds the Mac app on a Mac and the Windows app on Windows, then creates the GitHub Release.

1. Set the same version in `macos/Resources/Info.plist` (`CFBundleShortVersionString`, and bump `CFBundleVersion`), `windows/Cargo.toml` (`[workspace.package] version`), `windows/drawer/assets/drawer.rc` (`FILEVERSION`, `PRODUCTVERSION` and the two version strings) and `integrations/CropmarkPlugin/src/package/metadata/LoupedeckPackage.yaml`.
2. Commit, then `git tag -a vX.Y.Z -m "Cropmark X.Y.Z"` and `git push --follow-tags`.
3. The workflow refuses to build if a version doesn't match the tag. When it finishes, the release has the Mac zip (`Cropmark-<version>.zip`), the Windows zip (`Drawer-Windows-<version>.zip`) and `SHA256SUMS.txt`.
4. The Logi plugin can't be built on GitHub's machines. Build it on a Mac with `macos/scripts/release.sh` and attach the `.lplug4` to the release by hand.

To try the builds without releasing, run the workflow from the **Actions** tab (**Release → Run workflow**). The builds are kept as downloadable files, and no release is made.
