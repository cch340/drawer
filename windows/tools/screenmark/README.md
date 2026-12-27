# Screenmark

Screen recording for Windows, inside Drawer. Record an area, a window or the full screen with the computer's sound and your voice, then copy it, cut it, zoom into it or turn it into a GIF. Everything stays on this PC. The Mac app has it too ([how it works there](../../../docs/modules/screenmark.md)).

## Recording

- **Ctrl+Shift+7**: drag an area, click a window, or press Enter for the full screen.
- **Ctrl+Shift+8**: the screen the pointer is on.
- **Ctrl+Shift+9**: pause and go on.

The first two also stop a recording. The same is in the tray menu's Screenmark submenu, and the shortcuts can be changed in Settings › Shortcuts.

After you choose, a bar shows what will be recorded: computer sound, microphone, pointer, rings around clicks, shortcuts you press, camera, and "Zoom and polish afterwards". It also has frames per second, the countdown and a button to choose another area. The bar remembers its switches for next time. While recording it shows the time, Pause and Stop.

The bar, the frame around the area and the panel at the end are never in the video. These are, because they're for whoever watches:
- **Rings** around clicks.
- **Shortcuts you press**, like Ctrl C, at the bottom of the area. Off at first. What you type is never shown or kept.
- **The camera**, in a round picture you can drag, and resize with the mouse wheel. Off at first.

When it stops, a panel at the bottom right has **Copy** (the file, to paste into a chat or folder), **Edit**, **Folder** and Delete (to the Recycle Bin). Drag its picture to drop the file somewhere. Recordings are saved in `Videos\Screen Recordings` as `Recording 2026-12-22 at 14.05.33.mp4`.

If Drawer or the PC goes down while recording, the recording is recovered the next time Drawer starts, up to about its last second.

## Editing

**Edit** in the panel, or **Edit a Recording…** in the tray menu for any MP4. The original never changes: Save writes `… edited.mp4` or `… edited.gif` next to it.

- Drag the ends of the timeline to cut them off.
- **Shape**: as recorded, 16:9, square or vertical.
- **Background**: a color around the video, with rounded corners and a shadow.
- **GIF**: 480 to 1080 pixels on its longer side, 10 to 20 frames a second, with a guess of its size.

A recording made with **Zoom and polish afterwards** opens in the editor when it stops, with more to choose from:
- **Zoom**: it zooms in on clicks by itself. Move, stretch or delete each zoom under the timeline, or add one with "Zoom here".
- **Pointer**: its size, steadier movement, rings around clicks, and the shortcuts you pressed.

That needs to be chosen before recording, because the pointer is then left out of the video and kept next to it, in `….track.json`. Without that file, the recording has no pointer.

Space plays and pauses, Delete removes the chosen zoom.

## Making a video smaller

**Compress a Video…** in the tray menu, or "Compress a video" in Drawer's panel, takes any MP4, MOV or M4V on this PC, not only recordings. The original never changes: the smaller one is saved next to it as `… compressed.mp4`.

- **Best quality**: the same size of picture, up to 4K.
- **Balanced**: at most 1080p.
- **Smaller file**: at most 720p, 30 frames a second.
- **Size limit**: at most 10, 16, 25, 50 or 100 MB. The picture gets smaller when that's needed to keep it clear.

It shows about how big the result will be, and says so when a video is about as small as it gets. One that comes out no smaller isn't kept. HDR videos become ordinary ones. iPhone videos in HEVC need Microsoft's "HEVC Video Extensions" if the PC doesn't have them.

## How it works

| File | What it does |
|---|---|
| `app.rs` | The tool: shortcuts, tray, the steps from choosing an area to the panel, recovering cut-off recordings |
| `picker.rs`, `bar.rs`, `frame.rs`, `panel.rs`, `editor.rs` | Its windows |
| `effects.rs`, `camera.rs` | Rings, shortcuts and the camera on the screen while recording |
| `recorder.rs` | One recording, on its own thread |
| `screen.rs`, `sound.rs`, `mixer.rs` | Pictures (Windows.Graphics.Capture), sound (WASAPI), and keeping sound in step with the clock |
| `encoder.rs`, `mp4.rs` | H.264 and AAC through Media Foundation, and turning the raw recording into an ordinary MP4 |
| `track.rs`, `tracker.rs`, `pointer.rs` | What the pointer did, for the editor |
| `motion.rs`, `compose.rs` | Where a zoom looks, and drawing a frame of the edited video. The preview and the file use the same code |
| `reader.rs`, `player.rs`, `export.rs` | Reading a video, playing it in the editor, writing the edited one |
| `compress.rs`, `compressor.rs`, `hlg.rs` | Making any video smaller, its window, and the colors of iPhones' HDR |
| `check.rs`, `pattern.rs`, `debug.rs` | The harness |

Things to know before changing it:

- **The clock sets the pace.** Every tick of the frame rate gets a frame, whether or not the screen changed. Windows only sends a picture when something changes.
- **The file is written in pieces** (a fragmented MP4, `….recording.mp4`), so a crash loses only the last one. `mp4.rs` then copies it into an ordinary file without encoding it again. The pieces are only deleted once every frame is in that file.
- **Don't use Media Foundation's reader for that copy.** It ends a file early, without an error, when a piece's header lies across byte 262,144. It did that to 2 of 11 short test recordings.
- **Never wait on the encoder from the recording thread.** `AllocateSample` waits a second when every picture is in use, and the encoder may be waiting for sound from that same thread. `Encoder::frame` asks first and says no instead.
- **What's on the screen during a pause, or after the end, must never get in.** Frames from before it may still be waiting for the encoder, and each is drawn from the newest picture taken. So such a picture waits until they're written (`left_out`).
- **A frame lasts until the next one that was written.** The file has no other way to say that frames are missing, and the sound would drift from the picture.
- Seeking to a place before the second key frame goes to that key frame, not back to the first. `Frames::seek` checks.
- **Windows leaves out an MP4's edit lists**, which say when picture and sound start. `mp4::starts` reads them, for Compress. Without it a cut phone video is out of step.
- **Windows' reader turns sideways videos upright by itself**, but only fits them if it's asked for the turned size.
- `gifski` isn't used: its license (AGPL) doesn't fit. GIFs keep only what changed since the frame before.

## Checking it

`Drawer.exe` flags (all listed at the top of `src\debug.rs`). They record only a test window drawn by Drawer, and use none of your settings:

- `--debug-record-check --out f.mp4 [--seconds 20] [--full] [--fps 30] [--software] [--pause-at S --pause-for S]`: records a window that flashes and beeps quietly, reads the file back, and prints PASS or FAIL for sync, colors, lost frames and length. Computer sound is recorded too, so play nothing meanwhile, and delete the file. `--hiccup-at S --hiccup-for S` holds the sound back, as on a busy PC. `--pause-at 2 --stop-paused` or `--stop-at 2`, with `--stall-at 1.9 --stall-for 0.6` to hold the encoder up, checks that nothing from after the pause or stop is in the file.
- `--debug-screenmark picker|ready|counting|recording|paused|saving|done [--grab-to f.png]`: each window over made-up content.
- `--debug-screenmark flow|effects|polish --out folder`: a real recording of a drawn window from start to end.
- `--debug-screenmark editor --file f.mp4 [--grab-to f.png]`, `--debug-export f.mp4 --out out.mp4|out.gif [--background 0-7] [--zoom] [--sample-track]`: the editor, and what its Save makes.

Add `--show-in-captures` when grabbing a window: Screenmark's own are hidden from captures.

By hand, on a real PC:

- [ ] Ctrl+Shift+7 on an area, a window and a second screen with another scale: the bar and frame are placed right, and aren't in the video.
- [ ] Windows' yellow border doesn't show while recording.
- [ ] The microphone and the computer's sound together, in step with the picture.
- [ ] The camera: it shows, can be dragged and resized, and is in the video where it was.
- [ ] A screen with HDR on: the colors look right.
- [ ] Pause, go on, and stop with the shortcuts, over a full screen game or video too.
- [ ] Copy pastes the file into a chat and into Explorer; dragging the picture out works; Delete puts it in the Recycle Bin.
- [ ] End Drawer in Task Manager while recording, start it again: "Recording recovered".
- [ ] Zoom and polish: click a few things, stop, play it in the editor with sound, save, and play the file.
- `--debug-compress f.mp4 --out out.mp4 [--goal best|balanced|small|25]`, `--debug-screenmark compress --file f.mp4`: what Compress makes (a number: at most that many MB), and its window.
