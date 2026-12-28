# Screenmark

Screen recording: `macos/Sources/Drawer/Screenmark/`. It does what [Screenmark on Windows](../../windows/tools/screenmark/README.md) does, with Apple's frameworks: ScreenCaptureKit for the picture and the computer's sound, AVFoundation for the microphone, the camera and the file, Core Image for drawing the edited video. The two share behaviour and the `….track.json` file, not code.

## From a shortcut to a file

`ScreenmarkController` owns the whole path. `RecordingBarModel.stage` says where it is: `ready`, `counting`, `starting`, `recording`, `saving`.

1. `startOrStop(fullScreen:)`, from ⌃⇧7, ⌃⇧8 or the menu. With nothing going on it shows Cropmark's `SelectionOverlayController` (`wholeScreen: true`, so Return takes the display), or takes the screen under the pointer. Later presses hurry it along: `ready` records, `counting` skips the countdown, `recording` stops.
2. `choose(_:on:)` rounds the area (`ScreenRecorder.fit`), puts marks around it (`CaptureAreaView`, scrolling capture's) and shows `RecordingBar` under it. The bar is a non-activating panel that takes the keyboard (Return, Esc) until Record, then gives it back.
3. `ScreenRecorder` runs. `RecordingEffects` (rings, shortcuts) and `CameraBubble` are windows of Drawer's own over the area. They have to be on the screen before the recorder starts, because it's told their window numbers.
4. `stop()` finishes the file, saves the track if there's one, and opens `RecordingPanel` in the corner, or the editor for a recording that's to be polished.

Quitting while it records saves the file first (`AppDelegate.applicationShouldTerminate`), and so does switching the tool off. At launch `rescue()` finishes recordings that were cut off.

## Files

| File | What it does |
|---|---|
| `ScreenmarkController.swift` | The steps above, the menu's actions, recovering cut-off recordings |
| `ScreenmarkSettings.swift` | Settings (`screenmark.*` in UserDefaults), asking for the microphone, camera and Accessibility when one is switched on |
| `RecordingBar.swift` | The bar, the countdown and the finished recording's panel |
| `RecordingEffects.swift` | Clicks and shortcuts in every app (`InputWatcher`), what the pointer does (`PointerTracker`), the rings and shortcuts on the screen, the camera |
| `ScreenRecorder.swift` | One recording, on its own queue |
| `RecordingClock.swift`, `SoundMixer.swift` | Where a moment falls when there were pauses; keeping two sound sources in step with the clock |
| `RecordingTrack.swift`, `RecordingMotion.swift` | The pointer's track file; the smoothed path and where a zoom looks |
| `RecordingScene.swift` | Draws one frame of the edited video |
| `RecordingExport.swift`, `GifWriter.swift` | Writes the edited video or GIF, and guesses a GIF's size |
| `RecordingEditorModel.swift`, `RecordingEditor.swift` | The editor: its state and player, and its window |
| `VideoCompressor.swift`, `CompressWindow.swift` | Compress a Video: how small each choice makes a video, making it, and its window |
| `HDRPicture.swift` | Ordinary colors out of HDR videos, such as iPhones' |
| `RecordingFiles.swift` | Names, finishing cut-off files, what the panel shows of one |
| `ScreenmarkChecks.swift`, `ScreenmarkLiveCheck.swift` | The harness |

## Things to know before changing it

- **Drawer is left out of its own recordings**, windows and sound, by its process (`SCContentFilter`). Only the windows in `Options.ownWindows` are in the picture: the rings and shortcuts, the camera, and the windows any capture shows (`CaptureVisibility`, such as Settings). So the bar, the marks and the panel can't end up in a video, and anything new that should be in it has to be listed. When such a window opens while it records, `includeOwnWindows` adds it (`ScreenRecorder.include`). `InputWatcher` sees clicks and shortcuts in those windows too. A menu dropped down in one isn't in the video.
- **macOS sends a picture only when something changed.** Each goes in the file at its own time, on the frame rate's grid. A still screen's last picture is written again about four times a second, and once at the very end, so the file has its full length.
- **Never set `shouldOptimizeForNetworkUse` on the recorder's writer.** With it, AVAssetWriter puts everything in a hidden file beside `….recording.mp4`, which stays empty until the end, and a crash loses the recording. Without it the file is written in pieces of a second. The finished file is an ordinary MP4 either way.
- **What's on the screen during a pause must never get in.** `latest` is the screen now, `recorded` the last picture that belongs. While paused, `tick` (which repeats a still picture for a moment 0.1 s ago) and `close` use `recorded`.
- **The flags that record are only in debug builds** (`#if DEBUG`). The installed app may record the screen, so with them any program could have it do so unseen.
- **An import never switches on the microphone, camera or shortcuts** (`Transfer.leftOut` says so).
- **ScreenCaptureKit labels its pictures wrongly.** The numbers are sRGB, as asked, but it says they use video's own curve (BT.709). The encoder then converts them, and middle gray comes out as 140 instead of 128. `picture(_:)` puts the right label on. macOS 14 can't mark a file as sRGB, so there both the picture and the file say BT.709, which leaves the numbers alone too.
- **Ask for more than the frame rate.** With `minimumFrameInterval` at exactly the display's rate, macOS leaves out some pictures.
- **`RecordingScene` draws everything**: the preview (as the player's video composition), the exported video and the GIF. Change how something looks there and all three follow. It never changes after it's made, so each change in the editor makes a new one (at most every 40 ms).
- **A video's `naturalSize` isn't how it's seen.** Phones store what was filmed upright on its side. Use `RecordingExport.Picture`, which has the upright size, and when the picture starts and ends (the track's `timeRange` counts the wait before it).
- **`RecordingScene.composition` always says whose timing to go by.** Left unsaid, macOS asks for a frame only when the video has one, so the pointer and zooms stand still where the recording does. Only Compress keeps the video's own timing (`asFilmed`).
- **macOS makes HDR videos too dark**, so `HDRPicture` converts them, with the numbers `hlg.rs` has on Windows. It only gets the HDR frames while the composition's own colors aren't set.
- **Where a video has sound but no picture yet, Core Image gets an endless plain image**, and scaling it ends the app. `composition` puts black there, and `encode` shows the first frame from the start instead.
- **Copies are made with `RecordingFiles.make`**: in a folder of their own, then moved next to the original under a free name.
- **Compress has the Windows app's numbers** (`compress.rs`), and the checks have its cases. Change both. A limit is met by trying again: with fewer bits, or a smaller picture when the encoder is far over.
- **A plain video isn't encoded again.** With no look and no cut at the start, `RecordingExport.video` copies the frames.
- **Only shortcuts are ever kept**, never typing: keys with ⌘ or ⌃, and function keys (`InputWatcher.shortcut`). ⌥ alone types characters. The ⌘V Drawer presses for Clipmark is left out by its mark.
- **The track is the same file as on Windows** (`version` 1). Change both or neither.

## Permissions

Screen Recording (the same as Cropmark's), and only when switched on: Microphone, Camera (their texts are in `Info.plist`) and Accessibility for the shortcuts. If the microphone isn't allowed when a recording starts, it records without it and says so.

## Checking changes

From `macos/`, after `swift build`:

- `.build/debug/Drawer --debug-screenmark-checks`: time, sound, areas, the bar's place, the track, motion, drawing, files, GIFs, compressing, and a made-up phone video from end to end. Records nothing.
- `--debug-record-check --out f.mp4 [--seconds 8] [--fps 30] [--full] [--pause-at 3 --pause-for 2] [--pause-at 3 --stop-paused] [--sample-track]`: records a small window that flashes and beeps quietly, shown by a second process, and checks sync, colors, lost pictures, length, and that only the ring of Drawer's own windows is in it. The computer's sound is in the file too, and with `--full` the whole display, so delete it afterwards.
- `--debug-own-windows`: which of Drawer's own windows a capture and a recording show, one opened while it records too. Over windows it opens, without sound.
- `--debug-screenmark flow|polish --out folder`: the real controller over that window: countdown, pause, stop, the panel or editor, delete, cancel, and quitting while it records.
- `--debug-screenmark ready|counting|recording|paused|saving|done [--camera]`, `--debug-screenmark editor --file f.mp4 [--gif] [--play]`: each window, without taking the keyboard.
- `--debug-export f.mp4 --out out.mp4|out.gif [--background 0-7] [--shape wide|square|tall] [--from S] [--to S]`, `--debug-record-read f.mp4`: what Save makes, and what the check finds in a file.
- `--debug-compress f.mp4 --out out.mp4 [--goal best|balanced|small|25] [--cancel-after S]`, `--debug-screenmark compress --file f.mp4 [--goal …] [--play]`: what Compress a Video makes next to what it said it would (a number: at most that many MB), and its window (`--play` makes the copy, next to the file).
- `--debug-rescue folder`: finishes cut-off recordings. To test it, `kill -9` a `--debug-record-check` halfway. The file's name has to start with "Recording ".

The harness never uses the microphone or camera: it has no usage texts, and macOS would end it. By hand, in the real app:

- [ ] ⌃⇧7 on an area, a window and a second display with another scale; Return for the full screen.
- [ ] After Record, what you type goes to the app being recorded.
- [ ] The microphone and the computer's sound together, in step with the picture.
- [ ] The camera: it shows, can be dragged and resized, and is in the video where it was.
- [ ] Rings on real clicks, and shortcuts (with Accessibility allowed).
- [ ] Zoom and polish: click a few things, stop, play it in the editor with sound, save, and play the file.
- [ ] Copy pastes the file into a chat and into Finder; dragging the picture out works.
- [ ] Quit Drawer while it records: the file is there.
- [ ] A video from an iPhone, filmed upright in HDR: the editor and Compress a Video show it upright, with the colors it has in QuickTime.
- [ ] Quit Drawer, or close the window, while it compresses: nothing is left next to the original.
