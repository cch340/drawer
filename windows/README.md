# Cropmark for Windows

A tray app for Windows 11 that captures your screen, then lets you mark up, measure and read what you captured. It's a Rust port of the Mac app, with the same shortcuts, tools and links. Ctrl takes the place of the Mac's ⌘.

It's built for use at this PC, not for distribution: there's no installer and no signing.

## Build and install

Needs Rust (`~/.cargo/bin/cargo`) and the Windows SDK (for `rc.exe`, which embeds the icon and version info; without it the app still builds but Explorer shows no icon).

```powershell
windows\scripts\build.ps1        # release build, then copy to %LOCALAPPDATA%\Programs\Cropmark
windows\scripts\build.ps1 -Run   # the same, then start the installed copy
```

The script stops a running Cropmark before replacing the exe. The app writes the `cropmark://` link registration on every start, so links point at the installed copy after the first run.

Other commands, from `windows\` (a Cargo workspace; builds land in `windows\target\`):

```powershell
cargo test --workspace                                  # unit tests
cargo clippy --workspace --all-targets -- -D warnings   # lint
cargo run -p cropmark --example make_icon               # redraws tools\cropmark\assets\cropmark.ico and app-icon-256.png from macos\Resources\AppIcon-preview.png
Cropmark.exe --version
```

### Where things are

`windows\` is a Cargo workspace for Drawer's Windows tools:

| Path | What's in it |
|---|---|
| `Cargo.toml` | The workspace. The shared version for every tool is `[workspace.package] version` |
| `tools\cropmark\` | Cropmark: `src\`, `assets\` (icon, manifest, version resource), `examples\make_icon.rs`, `tests\scripts\` |
| `tools\clipmark\` | Clipmark, the clipboard history (first version). See [tools/clipmark/README.md](tools/clipmark/README.md). Build it with `scripts\build.ps1 -Tool Clipmark` |
| `crates\win\` | `drawer-win`: Win32 helpers with no UI framework. Single instance and the message window, global shortcuts, registry (theme, link scheme, sign-in), the clipboard (writing, reading, change listener, private-content check), focus and typed shortcuts, file drag-out, keeping windows out of captures, grabbing a tool's own window for harnesses, a scheduler |
| `crates\shell\` | `drawer-shell`: the egui window host (one wgpu device for every window, rebuilt after a GPU reset), the Windows 11 look with a per-tool accent, `PixelRect` |
| `scripts\` | `build.ps1 [-Tool Cropmark\|Clipmark] [-Run]` (build and install), `release.ps1` (Cropmark's release zip) |

## Shortcuts

Change these in **Settings → Shortcuts**.

| Shortcut | Does |
|---|---|
| Ctrl+Shift+1 | Capture the full screen |
| Ctrl+Shift+2 | Capture an area |
| Ctrl+Shift+3 | Copy the text in an area (English and Simplified Chinese) |
| Ctrl+Shift+4 | Scrolling capture |
| Ctrl+Shift+5 | Capture the last area again |

The tray menu (left- or right-click) has the same five, plus delayed captures (area or full screen after 3 or 10 seconds), Close All Pins, Settings and About.

**While selecting:** drag to select, click a window to take just that window, press **C** to copy the color under the pointer, press **Esc** or right-click to cancel.

**In the editor:**

| Key | Tool or action |
|---|---|
| V | Select: drag to move, arrow keys nudge (Shift for 10 px), Delete removes |
| A, L, R, O | Arrow, line, box, oval (hold Shift for 45° lines and squares) |
| P, H | Pen, highlighter |
| T, N | Text (double-click text to edit it), numbered step |
| B, C, M | Blur, crop, ruler |
| [ and ] | Smaller or larger |
| Ctrl+, Ctrl−, Ctrl+0, Ctrl+9 | Zoom in, zoom out, actual size, fit to window (Ctrl+scroll works too) |
| Ctrl+C, Ctrl+S, Ctrl+Z | Copy, save as PNG, undo (redo is Ctrl+Y or Ctrl+Shift+Z) |
| Esc | Close the editor (it asks first if you haven't copied or saved) |

## Links

Anything that can open a link can start a capture, for example `start cropmark://area` in a terminal, or a mouse button set to open a URL.

| Link | Does |
|---|---|
| `cropmark://area` | Capture an area |
| `cropmark://fullscreen` | Capture the full screen |
| `cropmark://text` | Copy the text in an area |
| `cropmark://scrolling` | Scrolling capture |
| `cropmark://lastarea` | Capture the last area again |
| `cropmark://settings` | Open Settings |

Cropmark registers the links under `HKCU\Software\Classes\cropmark` each time it starts.

## Settings

Stored in `%APPDATA%\Cropmark\settings.json`.

- **General:** open at login (a `Cropmark` value under `HKCU\...\Run`), shutter sound.
- **Capture:** what happens after a capture (open the editor, copy, save, copy and save, or pin), whether Copy closes the editor, and the save folder (default `Pictures\Screenshots`).
- **Shortcuts:** record your own. A row shows a warning if another app or Windows already owns the combination, or if it's Print Screen while Windows' own Print Screen capture is on.
- **About:** icon, name, version.

## Debug flags

`Cropmark.exe --debug-…` opens single parts of the app for testing. It uses `settings-debug.json`, so your real settings stay untouched, and it never registers links or the login item. Always add `--quit-after N` so it closes itself.

- `--debug-render img.png --out out.png`, `--debug-stitch tall.png --frame-height N --steps …`, `--debug-make-tall`, `--debug-ocr img.png`
- `--debug-editor img.png [--zoom P] [--scroll f] [--script steps.txt]`, `--debug-overlay img.png`, `--debug-pin img.png`, `--debug-settings 0-3`, `--debug-toast`, `--debug-capture area|fullscreen|text|scrolling`
- `--debug-grab --hwnd N --out file.png` saves one Cropmark window. The windows are normally hidden from captures, so add `--show-in-captures` to the run that opens them.
- `--lose-gpu-after S` (with the editor, overlay, pin, Settings, toast and hello flags) destroys the graphics device after S seconds, as a driver update would, to check that the windows come back on a new one. It prints `GPU_DESTROYED`, then `GPU generation N`.

The window-opening flags print `WINDOW x,y,w,h "title"` lines.

## Known limits

- Cropmark's windows are hidden from every screen capture, other apps included. Over Parsec or in a Teams or Zoom screen share, its pins, toasts and selection overlay can't be seen (and the overlay blocks the mouse without showing).
- Tested on one monitor. Multi-monitor and mixed-DPI setups are built for but not checked.
- A selection can't span two monitors.
- Scrolling capture works scrolling down only. Fixed footers and lists of identical rows can confuse it.
- Only QR codes are read, not other barcodes.
- No installer, no auto-update, not signed.

## First-run checklist

Not yet checked on the installed copy, because it needs a person at the keyboard. Run `windows\scripts\build.ps1 -Run`, then:

- [ ] The tray icon appears and suits the taskbar theme (flip Windows light or dark mode to see it redraw).
- [ ] Each of the five shortcuts works. Any that can't be registered shows a warning in Settings → Shortcuts.
- [ ] Each tray item works, including the four delayed captures with their "Capturing in N…" toasts.
- [ ] `start cropmark://area` from a terminal starts an area capture.
- [ ] Each After capturing choice does what it says (editor, copy, save, copy and save, pin).
- [ ] An editor round trip with every tool: draw, move, recolor, resize, undo, crop, copy, save, and paste into another app.
- [ ] Copy Text on a Chinese passage gives readable Chinese, and on a QR code gives its contents.
- [ ] A pin: drag, scroll to resize, right-click menu, ✕, Close All Pins.
- [ ] A scrolling capture of a long page, scrolled by hand.
- [ ] Recording a new shortcut in Settings, and Restore Defaults.
- [ ] Toasts, pins and the editor never show up in a new capture.
- [ ] Open at login: turn it on, sign out, sign in, and check Cropmark is in the tray.
- [ ] Typing Chinese (Microsoft Pinyin) into a text annotation.
- [ ] Explorer shows the icon on `Cropmark.exe`, and Properties → Details shows the version from `tools\cropmark\assets\cropmark.rc` (for example 1.1.0.0).
