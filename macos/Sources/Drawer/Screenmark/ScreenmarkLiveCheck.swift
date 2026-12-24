#if DEBUG // never in the app people run: see DebugHarness.runScreenmark
import AppKit
@preconcurrency import AVFoundation
import QuartzCore

/// What the harness records to check a recording against, in a process of its own (Drawer's own
/// windows and sound aren't recorded): a small window that flashes white at the moment a very
/// quiet tone is played, once a second, next to patches of known colors and a strip that changes
/// with every frame.
@MainActor
final class RecordingPattern: NSObject {
    static let size = CGSize(width: 320, height: 180)
    /// Hardly heard by a person, and not in much music either.
    nonisolated static let tone = 14_000.0
    /// How long a flash and its tone last.
    nonisolated static let flash = 0.1
    /// The patches, left to right along the top of the right half.
    nonisolated static let patches = [0xE61E1E, 0x1EC83C, 0x2846E6, 0x808080]

    private static var shared: RecordingPattern?
    private let panel: NSPanel
    private let flashing = CALayer()
    private var strip: [CALayer] = []
    private let engine = AVAudioEngine()
    private let zero = HostClock.now
    private var frame = 0
    private var link: CADisplayLink?

    /// Shows it at the bottom right of the main display, and prints where.
    static func show() {
        NSApplication.shared.setActivationPolicy(.accessory)
        // Once it has launched: macOS gives the keyboard to a window that's there before.
        Task {
            try? await Task.sleep(for: .milliseconds(200))
            let pattern = RecordingPattern()
            shared = pattern
            pattern.start()
        }
        // Never left behind.
        let parent = getppid()
        Timer.scheduledTimer(withTimeInterval: 0.5, repeats: true) { _ in if getppid() != parent { exit(0) } }
        NSApp.run()
    }

    override init() {
        let visible = NSScreen.screens[0].visibleFrame
        let frame = NSRect(x: visible.maxX - Self.size.width - 60, y: visible.minY + 60, width: Self.size.width, height: Self.size.height)
        panel = .overScreen(frame, level: .statusBar, clickThrough: true)
        super.init()
        let view = NSView(frame: NSRect(origin: .zero, size: Self.size))
        view.wantsLayer = true
        func add(_ x: Double, _ y: Double, _ w: Double, _ h: Double, _ rgb: Int) -> CALayer {
            let layer = CALayer()
            layer.frame = CGRect(x: x, y: Self.size.height - y - h, width: w, height: h)
            layer.backgroundColor = RecordingLook.color(rgb)
            view.layer?.addSublayer(layer)
            return layer
        }
        flashing.frame = CGRect(x: 0, y: 40, width: 160, height: 140)
        view.layer?.addSublayer(flashing)
        for (i, rgb) in Self.patches.enumerated() { _ = add(160 + 40 * Double(i), 0, 40, 140, rgb) }
        strip = (0..<10).map { add(Double($0) * 32, 140, 32, 40, 0) }
        // The window server moves this one by itself, so every frame differs however busy this
        // process is. (The strip can miss some.)
        let mover = add(4, 150, 6, 6, 0xFFFFFF)
        mover.removeFromSuperlayer()
        mover.frame = CGRect(x: 4, y: 170, width: 6, height: 6)
        view.layer?.addSublayer(mover)
        let move = CABasicAnimation(keyPath: "position.x")
        move.fromValue = 6
        move.toValue = 150
        move.duration = 0.8
        move.autoreverses = true
        move.repeatCount = .infinity
        mover.add(move, forKey: "move")
        panel.contentView = view
        panel.orderFrontRegardless()
    }

    private func start() {
        let link = panel.contentView!.displayLink(target: self, selector: #selector(step))
        link.add(to: .main, forMode: .common)
        self.link = link
        let zero = zero, format = AVAudioFormat(standardFormatWithSampleRate: 48_000, channels: 2)!
        let source = AVAudioSourceNode(format: format) { @Sendable _, time, count, list in
            let at = CMClockMakeHostTimeFromSystemUnits(time.pointee.mHostTime).seconds - zero
            for buffer in UnsafeMutableAudioBufferListPointer(list) {
                guard let out = buffer.mData?.assumingMemoryBound(to: Float.self) else { continue }
                for i in 0..<Int(count) {
                    let second = at + Double(i) / 48_000
                    let part = second - second.rounded(.down)
                    out[i] = second >= 1 && part < Self.flash ? Float(sin(part * Self.tone * 2 * .pi) * 0.02) : 0
                }
            }
            return noErr
        }
        engine.attach(source)
        engine.connect(source, to: engine.mainMixerNode, format: format)
        do { try engine.start() } catch { print("NO SOUND \(error.localizedDescription)") }
        let f = panel.frame
        print("PATTERN \(f.minX) \(f.minY)")
        fflush(stdout)
    }

    @objc private func step(_ link: CADisplayLink) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        let second = link.targetTimestamp - zero
        let on = second >= 1 && second - second.rounded(.down) < Self.flash
        flashing.backgroundColor = CGColor(gray: on ? 1 : 0, alpha: 1)
        for (bit, layer) in strip.enumerated() { layer.backgroundColor = CGColor(gray: frame >> bit & 1 == 1 ? 1 : 0, alpha: 1) }
        frame += 1
        CATransaction.commit()
    }
}

/// `Drawer --debug-record-check`: records the pattern with the real recorder, reads the file back
/// and checks it.
@MainActor
enum ScreenmarkLiveCheck {
    struct Findings: Sendable {
        var size = CGSize.zero
        var seconds = 0.0, soundSeconds = 0.0
        var frames = 0
        /// When each flash and tone starts, in seconds.
        var flashes: [Double] = [], tones: [Double] = []
        /// The furthest any patch's color is from what was drawn, out of 255.
        var colorError = 0.0
        /// Each patch as it was when it was furthest off.
        var colors = [[Double]](repeating: [], count: 4), errors = [Double](repeating: 0, count: 4)
        /// Different pictures of the pattern seen, and how many it drew from the first to the last.
        var seen = 0, drawn = 0
        /// The ring around the made-up click was there.
        var ring = false
        /// The longest time between two frames.
        var gap = 0.0
        /// The most pictures of the pattern missing between two frames.
        var jump = 0
    }

    /// Where the made-up click goes, in the pattern from its top left: in the gray patch.
    private nonisolated static let click = CGPoint(x: 300, y: 70)

    /// Drawer's own windows in a capture and a recording: only those marked in `CaptureVisibility`,
    /// one that opens while it records too. Records nothing but windows of its own.
    static func ownWindows(folder: URL) async -> Bool {
        var ok = true
        func say(_ good: Bool, _ what: String) { print("\(good ? "PASS" : "FAIL") \(what)"); if !good { ok = false } }
        guard let screen = NSScreen.screens.first, let displayID = screen.displayID else { return false }
        func window(_ frame: NSRect, _ color: NSColor, level: Int, titled: Bool = false) -> NSWindow {
            let window = NSWindow(contentRect: frame, styleMask: titled ? [.titled] : .borderless, backing: .buffered, defer: false)
            window.isReleasedWhenClosed = false
            window.backgroundColor = color
            window.level = .init(NSWindow.Level.floating.rawValue + level)
            window.orderFrontRegardless()
            return window
        }
        let left = screen.visibleFrame.minX + 120, bottom = screen.visibleFrame.minY + 120
        // Green is shown. Yellow (a toast, say) is on top of it and isn't. Red is hidden by a setting.
        let green = window(NSRect(x: left, y: bottom, width: 400, height: 240), NSColor(srgbRed: 0, green: 1, blue: 0, alpha: 1), level: 0, titled: true)
        let yellow = window(NSRect(x: left + 40, y: bottom + 40, width: 80, height: 80), .yellow, level: 2)
        let red = window(NSRect(x: left + 160, y: bottom + 40, width: 80, height: 80), .red, level: 2)
        red.sharingType = .none
        for shown in [green, red] { CaptureVisibility.show(shown) }
        var blue: NSWindow?
        defer { for window in [green, yellow, red, blue] { window?.orderOut(nil) } }
        try? await Task.sleep(for: .milliseconds(400))

        // The middles of yellow, red and (later) blue, from the green window's top left.
        let area = CGRect(x: left - screen.frame.minX, y: screen.frame.maxY - bottom - 240, width: 400, height: 240)
        let spots = [CGPoint(x: 80, y: 160), CGPoint(x: 200, y: 160), CGPoint(x: 320, y: 160)]
        /// "g", "b" or "?" at each spot.
        func colors(_ image: CGImage) -> String {
            let perPoint = CGFloat(image.width) / area.width, rep = NSBitmapImageRep(cgImage: image)
            return spots.map { at in
                guard let c = rep.colorAt(x: Int(at.x * perPoint), y: Int(at.y * perPoint))else { return "?" }
                // In the display's own colors, where green has some red in it.
                if c.greenComponent > 0.8, c.redComponent < 0.6, c.blueComponent < 0.5 { return "g" }
                return c.blueComponent > 0.8 && c.greenComponent < 0.5 && c.redComponent < 0.5 ? "b" : "?"
            }.joined()
        }
        let scale = screen.backingScaleFactor
        let shot = await CaptureController.captureAllDisplays()?.first { $0.displayID == displayID }?.image
            .cropping(to: CGRect(x: area.minX * scale, y: area.minY * scale, width: area.width * scale, height: area.height * scale))
        say(shot.map(colors) == "ggg", "a capture shows a marked window, and neither what's on it nor one that's hidden: \(shot.map(colors) ?? "no picture")")
        // Only windows at the ordinary level are for clicking.
        green.level = .normal
        yellow.level = .normal
        try? await Task.sleep(for: .milliseconds(200))
        let sizes = CaptureController.onScreenWindowRects().map(\.size)
        say(sizes.contains(green.frame.size) && !sizes.contains(yellow.frame.size), "a marked window can be clicked, another of Drawer's can't")
        green.level = .floating
        yellow.level = .init(NSWindow.Level.floating.rawValue + 2)

        guard let (rect, size) = ScreenRecorder.fit(area, display: screen.frame.size, scale: scale) else { return false }
        let url = folder.appendingPathComponent("own-windows.mp4")
        try? FileManager.default.removeItem(at: url)
        let recorder = ScreenRecorder(.init(displayID: displayID, rect: rect, size: size, fps: 30, pointer: false, computerSound: false, microphone: false,
                                            ownWindows: CaptureVisibility.windows, url: url)) { print("ENDED BY ITSELF") }
        do {
            let start = try await recorder.start()
            try? await Task.sleep(for: .seconds(1))
            let opened = window(NSRect(x: left + 280, y: bottom + 40, width: 80, height: 80), NSColor(srgbRed: 0, green: 0, blue: 1, alpha: 1), level: 2)
            blue = opened
            CaptureVisibility.show(opened)
            await recorder.include(CaptureVisibility.windows)
            let at = HostClock.now - start
            try? await Task.sleep(for: .seconds(1))
            _ = try await recorder.stop(at: HostClock.now)
            let frames = AVAssetImageGenerator(asset: AVURLAsset(url: url))
            frames.requestedTimeToleranceBefore = .zero
            frames.requestedTimeToleranceAfter = CMTime(value: 1, timescale: 10)
            for (time, expected) in [(0.5, "ggg"), (at + 0.6, "ggb")] {
                let seen = colors(try await frames.image(at: CMTime(seconds: time, preferredTimescale: 600)).image)
                say(seen == expected, "the recording at \(String(format: "%.1f", time)) s: \(seen), expected \(expected)")
            }
        } catch {
            say(false, "recording: \(error)")
        }
        try? FileManager.default.removeItem(at: url)
        print("RESULT: \(ok ? "PASS" : "FAIL")")
        return ok
    }

    /// The pattern in a process of its own, and where it is.
    private static func openPattern() async -> (Process, NSPoint)? {
        let child = Process(), pipe = Pipe()
        child.executableURL = Bundle.main.executableURL
        child.arguments = ["--debug-record-pattern"]
        child.standardOutput = pipe
        do {
            try child.run()
            for try await line in pipe.fileHandleForReading.bytes.lines {
                print(line)
                let parts = line.split(separator: " ")
                if parts.first == "PATTERN", let x = Double(parts[1]), let y = Double(parts[2]) {
                    try? await Task.sleep(for: .milliseconds(600))
                    return (child, NSPoint(x: x, y: y))
                }
            }
        } catch { print("couldn't open the pattern: \(error)") }
        child.terminate()
        return nil
    }

    /// The real controller from a chosen area to the panel (or the editor), over the pattern:
    /// recording, pausing, stopping, deleting, and quitting while it records.
    static func flow(folder: URL, polish: Bool) async -> Bool {
        var ok = true
        func say(_ good: Bool, _ what: String) { print("\(good ? "PASS" : "FAIL") \(what)"); if !good { ok = false } }
        func wait(_ seconds: Double, _ done: () -> Bool) async -> Bool {
            let until = Date().addingTimeInterval(seconds)
            while Date() < until { if done() { return true }; try? await Task.sleep(for: .milliseconds(20)) }
            return done()
        }
        func files() -> [String] { ((try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? []).sorted() }
        guard let (child, origin) = await openPattern() else { return false }
        defer {
            child.terminate()
            // The harness's own settings, back to how they start.
            for key in UserDefaults.standard.dictionaryRepresentation().keys where key.hasPrefix("screenmark.") { UserDefaults.standard.removeObject(forKey: key) }
        }
        let screen = NSScreen.screens[0], settings = ScreenmarkSettings.shared
        let rect = CGRect(x: origin.x - screen.frame.minX, y: screen.frame.maxY - origin.y - RecordingPattern.size.height,
                          width: RecordingPattern.size.width, height: RecordingPattern.size.height)
        settings.saveFolderPath = folder.path
        settings.microphone = false; settings.camera = false; settings.keys = false
        settings.computerSound = true; settings.clicks = true; settings.pointer = true
        settings.polish = polish
        settings.countdown = 3
        let c = ScreenmarkController(takesKeys: false)

        c.choose(rect, on: screen)
        say(c.model.stage == .ready, "the bar is ready")
        c.startOrStop(fullScreen: false)
        say(c.model.stage == .counting(3), "counting down")
        c.startOrStop(fullScreen: false) // hurries it along
        say(await wait(5) { c.isRecording }, "recording")
        try? await Task.sleep(for: .seconds(1.5))
        c.togglePause()
        say(c.isPaused, "paused")
        try? await Task.sleep(for: .seconds(1))
        c.togglePause()
        try? await Task.sleep(for: .seconds(1))
        c.startOrStop(fullScreen: true)
        say(c.model.stage == .saving && c.isBusy, "saving")
        say(await wait(5) { polish ? c.editorForTesting != nil : c.hasPanelForTesting }, polish ? "the editor opens" : "the panel opens")
        say(!c.isBusy && files().count == (polish ? 2 : 1), "files: \(files())")
        if let name = files().first(where: { $0.hasSuffix(".mp4") }) {
            let url = folder.appendingPathComponent(name)
            let made = try? await RecordingFiles.describe(url)
            say(made.map { abs($0.seconds - 2.5) < 0.35 } ?? false, "about 2.5 s without the pause: \(made?.seconds ?? 0)")
            if polish {
                let track = RecordingTrack.load(beside: url)
                say(track?.shapes.isEmpty == false && track?.moves.isEmpty == false, "the pointer's track: \(track?.shapes.count ?? 0) shapes, \(track?.moves.count ?? 0) moves")
                say(c.editorForTesting?.model.track != nil, "the editor has it")
                c.editorForTesting?.close()
                say(c.editorForTesting == nil, "the editor closes")
            }
        }

        // Deleted while it runs: nothing is left.
        let before = files()
        settings.countdown = 0
        c.choose(rect, on: screen)
        c.startOrStop(fullScreen: false)
        say(await wait(5) { c.isRecording }, "recording again, with no countdown")
        c.stop(deleting: true)
        say(await wait(5) { !c.isBusy } && files() == before, "deleted")

        // Cancelled while it starts.
        c.choose(rect, on: screen)
        c.startOrStop(fullScreen: false)
        c.cancel()
        try? await Task.sleep(for: .seconds(1.2))
        say(!c.isBusy && files() == before, "cancelled: \(files().count - before.count) files left")

        // Quitting saves it.
        c.choose(rect, on: screen)
        c.startOrStop(fullScreen: false)
        _ = await wait(5) { c.isRecording }
        try? await Task.sleep(for: .seconds(0.5))
        await c.finish()
        say(!c.isBusy && files().count == before.count * 2 && !files().contains { $0.contains(".recording.") }, "saved when quitting: \(files().count) files")
        print("RESULT: \(ok ? "PASS" : "FAIL")")
        return ok
    }

    static func run(out: URL, seconds: Double, fps: Int, pause: (at: Double, length: Double)?, whole: Bool, polish: Bool, stopPaused: Bool = false) async -> Bool {
        try? FileManager.default.removeItem(at: out)
        guard let displayID = NSScreen.screens[0].displayID, let (child, origin) = await openPattern() else { return false }
        defer { child.terminate() }

        let screen = NSScreen.screens[0], scale = screen.backingScaleFactor, area = NSRect(origin: origin, size: RecordingPattern.size)
        let local = CGRect(x: area.minX - screen.frame.minX, y: screen.frame.maxY - area.maxY, width: area.width, height: area.height)
        guard let (rect, size) = ScreenRecorder.fit(whole ? CGRect(origin: .zero, size: screen.frame.size) : local, display: screen.frame.size, scale: scale) else { return false }
        // The ring is in it; Drawer's other windows aren't, even right on top.
        let effects = RecordingEffects(area: area)
        let cover = NSPanel.overScreen(NSRect(x: area.minX + 162, y: area.minY + 44, width: 36, height: 130), level: .screenSaver, clickThrough: true)
        cover.backgroundColor = .yellow
        cover.orderFrontRegardless()
        defer { effects.close(); cover.orderOut(nil) }

        let recorder = ScreenRecorder(.init(displayID: displayID, rect: rect, size: size, fps: fps, pointer: false, computerSound: true, microphone: false,
                                            ownWindows: [CGWindowID(effects.window.windowNumber)], url: out)) { print("ENDED BY ITSELF") }
        do {
            let before = HostClock.now
            let start = try await recorder.start()
            print(String(format: "STARTED in %.0f ms", (start - before) * 1000))
            let clicking = Task {
                try? await Task.sleep(for: .seconds(1))
                effects.click(at: NSPoint(x: area.minX + click.x, y: area.maxY - click.y))
                try? await Task.sleep(for: .milliseconds(500))
                effects.release()
            }
            var end = start + seconds
            func wait(until time: Double) async { try? await Task.sleep(for: .seconds(max(time - HostClock.now, 0))) }
            if let pause {
                await wait(until: start + pause.at)
                recorder.pause(at: HostClock.now)
                if stopPaused {
                    // What's on the screen during the pause stays out, though it stops there.
                    try? await Task.sleep(for: .seconds(1))
                    _ = try await recorder.stop(at: HostClock.now)
                    let found = try await read(out, corner: whole ? local.origin : .zero, scale: size.width / rect.width)
                    let ok = found.jump < 15 && abs(found.seconds - pause.at) < 0.2
                    print("\(ok ? "PASS" : "FAIL") stopped while paused: \(found.seconds) s, at most \(found.jump) pictures on")
                    return ok
                }
                await wait(until: start + pause.at + pause.length)
                recorder.resume(at: HostClock.now)
                end += pause.length
            }
            await wait(until: end)
            _ = await clicking.value
            end = HostClock.now // sleeping takes a little longer than asked
            let report = try await recorder.stop(at: end)
            print(String(format: "REPORT %.2f s, %d frames written, %d late", report.seconds, report.frames, report.late))
            if polish { try ScreenmarkSamples.track(size, length: seconds * 1000).save(beside: out) }
            let corner = whole ? local.origin : .zero
            let found = try await read(out, corner: corner, scale: size.width / rect.width)
            return judge(found, seconds: end - start - (pause?.length ?? 0), size: size, fps: fps, late: report.late)
        } catch {
            print("FAIL \(error.localizedDescription) (\(error))")
            return false
        }
    }

    private static func judge(_ f: Findings, seconds: Double, size: CGSize, fps: Int, late: Int) -> Bool {
        var ok = true
        func say(_ good: Bool, _ what: String) { print("\(good ? "PASS" : "FAIL") \(what)"); if !good { ok = false } }
        say(f.size == size, "size \(Int(f.size.width)) × \(Int(f.size.height))")
        say(abs(f.seconds - seconds) < 0.15, String(format: "length %.3f s, wanted %.3f", f.seconds, seconds))
        say(abs(f.soundSeconds - seconds) < 0.15, String(format: "sound %.3f s", f.soundSeconds))
        let apart = f.flashes.compactMap { flash in f.tones.min { abs($0 - flash) < abs($1 - flash) }.map { ($0 - flash) * 1000 } }.filter { abs($0) < 400 }
        let sorted = apart.sorted(), middle = sorted.isEmpty ? .infinity : sorted[sorted.count / 2]
        say(apart.count >= Int(seconds) - 2 && abs(middle) < 45, "sound after picture: \(apart.map { String(format: "%.0f", $0) }.joined(separator: " ")) ms")
        say(f.colorError < 8, String(format: "colors at most %.1f of 255 off: ", f.colorError)
            + f.colors.map { $0.map { String(format: "%.0f", $0) }.joined(separator: ",") }.joined(separator: "  "))
        let rate = Double(NSScreen.screens[0].maximumFramesPerSecond), possible = min(1, Double(fps) / rate)
        let kept = f.drawn == 0 ? 0 : Double(f.seen) / Double(f.drawn)
        say(kept > possible * 0.9 && late == 0, String(format: "%d of %d pictures (%.0f%%, %.0f%% possible), longest gap %.0f ms", f.seen, f.drawn, kept * 100, possible * 100, f.gap * 1000))
        say(f.ring, "the ring is in it")
        print("RESULT: \(ok ? "PASS" : "FAIL")")
        return ok
    }

    /// Reads the file back. `corner`: where the pattern is in the video, in points.
    nonisolated static func read(_ url: URL, corner: CGPoint, scale: Double) async throws -> Findings {
        let asset = AVURLAsset(url: url)
        var f = Findings()
        guard let track = try await asset.loadTracks(withMediaType: .video).first else { throw RecordingError("no picture") }
        f.size = try await track.load(.naturalSize)
        f.seconds = try await asset.load(.duration).seconds
        let reader = try AVAssetReader(asset: asset)
        let output = AVAssetReaderTrackOutput(track: track, outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange])
        reader.add(output)
        reader.startReading()
        var wasOn = true, last: Int?, lastAt = 0.0
        while let sample = output.copyNextSampleBuffer() {
            guard let buffer = sample.imageBuffer else { continue }
            let at = sample.presentationTimeStamp.seconds
            f.frames += 1
            f.gap = max(f.gap, at - lastAt)
            lastAt = at
            CVPixelBufferLockBaseAddress(buffer, .readOnly)
            defer { CVPixelBufferUnlockBaseAddress(buffer, .readOnly) }
            let luma = CVPixelBufferGetBaseAddressOfPlane(buffer, 0)!.assumingMemoryBound(to: UInt8.self), lumaRow = CVPixelBufferGetBytesPerRowOfPlane(buffer, 0)
            let chroma = CVPixelBufferGetBaseAddressOfPlane(buffer, 1)!.assumingMemoryBound(to: UInt8.self), chromaRow = CVPixelBufferGetBytesPerRowOfPlane(buffer, 1)
            func light(_ x: Double, _ y: Double) -> Double { Double(luma[Int((corner.y + y) * scale) * lumaRow + Int((corner.x + x) * scale)]) }
            /// By BT.709.
            func color(_ x: Double, _ y: Double) -> [Double] {
                let px = Int((corner.x + x) * scale), py = Int((corner.y + y) * scale)
                let l = (light(x, y) - 16) * 255 / 219
                let cb = (Double(chroma[py / 2 * chromaRow + px / 2 * 2]) - 128) * 255 / 224, cr = (Double(chroma[py / 2 * chromaRow + px / 2 * 2 + 1]) - 128) * 255 / 224
                return [l + 1.5748 * cr, l - 0.1873 * cb - 0.4681 * cr, l + 1.8556 * cb]
            }
            let on = light(80, 60) > 128
            if on, !wasOn { f.flashes.append(at) }
            wasOn = on
            let number = (0..<10).reduce(0) { $0 | (light(Double($1) * 32 + 16, 160) > 128 ? 1 : 0) << $1 }
            if let last, last != number {
                let on = (number + 1024 - last) % 1024
                f.seen += 1
                f.jump = max(f.jump, on)
                f.drawn += on > 30 ? 1 : on // a pause isn't lost pictures
            }
            last = number
            for (i, rgb) in RecordingPattern.patches.enumerated() {
                let got = color(180 + 40 * Double(i), 20), wanted = [rgb >> 16, rgb >> 8 & 255, rgb & 255].map(Double.init)
                let off = zip(got, wanted).map { abs($0 - $1) }.max() ?? 0
                if off > f.errors[i] { (f.errors[i], f.colors[i]) = (off, got) }
                f.colorError = max(f.colorError, off)
            }
            // The gray patch has the accent color where the ring is.
            let ring = color(click.x - RecordingMarks.ringRadius.held, click.y)
            if abs(ring[0] - ring[1]) + abs(ring[1] - ring[2]) > 60 { f.ring = true }
        }
        if let track = try await asset.loadTracks(withMediaType: .audio).first {
            f.soundSeconds = try await track.load(.timeRange).duration.seconds
            let reader = try AVAssetReader(asset: asset)
            let output = AVAssetReaderTrackOutput(track: track, outputSettings: [
                AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: 48_000, AVNumberOfChannelsKey: 1,
                AVLinearPCMBitDepthKey: 32, AVLinearPCMIsFloatKey: true, AVLinearPCMIsBigEndianKey: false, AVLinearPCMIsNonInterleaved: false,
            ])
            reader.add(output)
            reader.startReading()
            var sound: [Float] = []
            while let sample = output.copyNextSampleBuffer() {
                let start = max(Int((sample.presentationTimeStamp.seconds * 48_000).rounded()), 0)
                if sound.count < start { sound += [Float](repeating: 0, count: start - sound.count) }
                try? sample.withAudioBufferList { list, _ in
                    guard let data = list.first?.mData?.assumingMemoryBound(to: Float.self) else { return }
                    sound += UnsafeBufferPointer(start: data, count: sample.numSamples)
                }
            }
            f.tones = onsets(sound)
        }
        return f
    }

    /// Where the tone comes in, to about a millisecond, whatever else is playing.
    nonisolated static func onsets(_ sound: [Float]) -> [Double] {
        let hop = 24, window = 96
        let turn = (0..<window).map { Double($0) * RecordingPattern.tone / 48_000 * 2 * .pi }
        let re = turn.map { Float(cos($0)) }, im = turn.map { Float(sin($0)) }
        var level: [Float] = []
        for h in 0..<max(sound.count - window, 0) / hop {
            var a: Float = 0, b: Float = 0
            for i in 0..<window { a += sound[h * hop + i] * re[i]; b += sound[h * hop + i] * im[i] }
            level.append((a * a + b * b).squareRoot())
        }
        guard !level.isEmpty else { return [] }
        let top = level.sorted()[level.count * 95 / 100]
        guard top > 0.02 else { return [] }
        var starts: [Double] = []
        for h in 1..<level.count where level[h - 1] < top / 2 && level[h] >= top / 2 {
            let at = Double(h * hop + window / 2) / 48_000
            if starts.last.map({ at - $0 > 0.5 }) ?? true { starts.append(at) }
        }
        return starts
    }
}
#endif
