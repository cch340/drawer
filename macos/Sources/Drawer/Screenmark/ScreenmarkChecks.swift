import AppKit
@preconcurrency import AVFoundation
import CoreImage
import ImageIO

/// `Drawer --debug-screenmark-checks`: Screenmark's logic. Records nothing, opens nothing.
@MainActor
enum ScreenmarkChecks {
    private static var failures = 0
    private static var count = 0

    private static func check(_ ok: Bool, _ what: String, line: Int = #line) {
        count += 1
        if !ok { failures += 1; print("FAIL \(what) (line \(line))") }
    }

    private static func eq<T: Equatable>(_ a: T, _ b: T, _ what: String = "", line: Int = #line) {
        check(a == b, "\(what.isEmpty ? "" : what + ": ")got \(a), expected \(b)", line: line)
    }

    private static func near(_ a: Double, _ b: Double, _ by: Double = 1e-6, _ what: String = "", line: Int = #line) {
        check(abs(a - b) <= by, "\(what.isEmpty ? "" : what + ": ")got \(a), expected \(b)", line: line)
    }

    static func run() async -> Bool {
        timeline()
        mixing()
        areas()
        bar()
        tracks()
        motion()
        scene()
        hdr()
        compressing()
        await files()
        do { try await phone() } catch { check(false, "a phone's video: \(error)") }
        do { try gif() } catch { check(false, "gif: \(error)") }
        print("RESULT: \(failures == 0 ? "all \(count) checks pass" : "\(failures) of \(count) checks fail")")
        return failures == 0
    }

    private static func timeline() {
        var t = RecordingTimeline(start: 10)
        eq(t.position(at: 9.9), nil)
        near(t.position(at: 12) ?? -1, 2)
        t.pause(at: 13)
        t.pause(at: 14) // already
        check(t.isPaused, "paused")
        eq(t.position(at: 14), nil)
        near(t.elapsed(at: 20), 3)
        t.resume(at: 16)
        near(t.position(at: 18) ?? -1, 5)
        eq(t.position(at: 15), nil, "sound from the pause that comes late")
        near(t.position(at: 12.5) ?? -1, 2.5, 1e-6, "from before the pause")
        near(t.elapsed(at: 9), 0)
    }

    private static func mixing() {
        typealias F = SoundMixer.Frame
        func packet(_ v: Float, _ n: Int = 480) -> [F] { [F](repeating: F(repeating: v), count: n) }
        var m = SoundMixer(tracks: 2)
        m.push(0, at: 0, packet(0.25))
        m.push(1, at: 240, packet(0.5))
        var out = m.take(until: 960)
        eq(out.count, 960)
        eq([out[0].x, out[239].x, out[240].x, out[479].x, out[480].x, out[719].x, out[720].x], [0.25, 0.25, 0.75, 0.75, 0.5, 0.5, 0], "two sources")
        // After a silence a source is placed by its time.
        m.push(0, at: 5000, packet(0.25))
        out = m.take(until: 6000)
        eq([out[4039].x, out[4040].x, out[4519].x, out[4520].x], [0, 0.25, 0.25, 0], "after a silence")
        // Sound that comes late loses what's been written already, and keeps its place.
        m.restart(0)
        m.push(0, at: 5800, packet(0.25))
        out = m.take(until: 6500)
        eq([out[279].x, out[280].x], [0.25, 0], "late")
        m.push(0, at: 6500, packet(0.9)); m.push(1, at: 6500, packet(0.9))
        eq(m.take(until: 6600)[0].x, 1, "too loud")

        // Half an hour from a device that's 0.01% fast: never more than 3 ms out.
        var long = SoundMixer(tracks: 1)
        var worst = 0.0
        for i in 0..<180_000 {
            let at = Double(i) * 480 * 0.9999
            long.push(0, at: at, packet(0))
            if i % 100 == 99 {
                let all = long.take(until: Int(at) - 4800)
                _ = all
                worst = max(worst, abs(Double(long.waitingForTesting + long.taken) - (at + 480 * 0.9999)))
            }
        }
        check(worst < 144, "drift \(worst) frames")
    }

    private static func areas() {
        let display = CGSize(width: 1512, height: 982)
        let a = ScreenRecorder.fit(CGRect(x: 10.3, y: 20, width: 100.4, height: 51), display: display, scale: 2)
        eq(a?.rect.minX, 10.5)
        eq(a?.size, CGSize(width: 200, height: 102))
        eq(ScreenRecorder.fit(CGRect(x: 1500, y: 0, width: 400, height: 300), display: display, scale: 2) == nil, true, "too little of it on the display")
        eq(ScreenRecorder.fit(CGRect(x: 2000, y: 0, width: 400, height: 300), display: display, scale: 2) == nil, true, "off the display")
        let big = ScreenRecorder.fit(CGRect(x: 0, y: 0, width: 3008, height: 1692), display: CGSize(width: 3008, height: 1692), scale: 2)
        check(big.map { $0.size.width <= 4096 && $0.size.width * $0.size.height <= 4096 * 2304 && $0.rect.width == 3008 } ?? false, "6K is made smaller: \(String(describing: big?.size))")
        check((1...300).allSatisfy { n in
            guard let f = ScreenRecorder.fit(CGRect(x: Double(n) / 3, y: 5, width: 40 + Double(n) * 0.7, height: 77.3), display: display, scale: 2) else { return false }
            return Int(f.size.width) % 2 == 0 && Int(f.size.height) % 2 == 0 && f.rect.maxX <= display.width
        }, "sizes are even")
    }

    private static func bar() {
        let visible = NSRect(x: 0, y: 60, width: 1500, height: 900), size = CGSize(width: 600, height: 48)
        func at(_ x: Double, _ y: Double, _ w: Double, _ h: Double) -> NSPoint { RecordingBar.place(size, for: NSRect(x: x, y: y, width: w, height: h), visible: visible, gap: 20) }
        eq(at(400, 400, 500, 300), NSPoint(x: 350, y: 332), "under it")
        eq(at(400, 80, 500, 300), NSPoint(x: 350, y: 400), "above it")
        eq(at(0, 0, 1500, 982), NSPoint(x: 450, y: 80), "inside a full screen")
        eq(at(1400, 400, 90, 100).x, 900, "not past the side")
        eq(at(5, 400, 90, 100).x, 0)
        // A second screen, to the left.
        let left = NSRect(x: -1920, y: 0, width: 1920, height: 1055)
        eq(RecordingBar.place(size, for: NSRect(x: -1000, y: 300, width: 400, height: 300), visible: left, gap: 20), NSPoint(x: -1100, y: 232))
    }

    private static func tracks() {
        var t = RecordingTrack(width: 640, height: 480, scale: 2)
        for i in 0..<100 { t.moved(.init(time: Double(i) * 16, x: 5, y: 6, shape: 0)) }
        t.moved(.init(time: 1600, x: 9, y: 6, shape: 0))
        eq(t.moves.map(\.time), [0, 1584, 1600], "a still pointer")
        // As Windows writes it.
        let json = #"{"version":1,"width":640,"height":480,"scale":1.5,"shapes":[{"png":"89ff","hotspot":[1,2],"width":32}],"moves":[[0,1.5,2,0],[16.7,3,4,-1]],"clicks":[[100,1,2,180]],"keys":[[50,"Ctrl+C"]]}"#
        let windows = try? JSONDecoder().decode(RecordingTrack.self, from: Data(json.utf8))
        eq(windows?.moves.last, .init(time: 16.7, x: 3, y: 4, shape: -1), "from Windows")
        eq(windows?.clicks.first?.up, 180)
        eq(windows.flatMap { try? JSONDecoder().decode(RecordingTrack.self, from: JSONEncoder().encode($0)) }, windows, "saved and read")
        eq(RecordingTrack.data(hex: "89fF"), Data([0x89, 0xFF]))
        eq(RecordingTrack.data(hex: "89f"), nil)
        eq(RecordingTrack.hex(Data([0, 0x1F])), "001f")
        eq(RecordingMarks.parts("⌃⇧S"), ["⌃", "⇧", "S"])
        eq(RecordingMarks.parts("Ctrl+Shift+S"), ["Ctrl", "Shift", "S"])
        eq(RecordingMarks.parts("Ctrl++"), ["Ctrl", "+"])
        eq(RecordingMarks.parts("⌘+"), ["⌘", "+"])
        eq(RecordingMarks.parts("F5"), ["F5"])

        // The tracker: pauses left out, points to pixels, clicks outside the area left out.
        let tracker = PointerTracker(area: CGRect(x: 100, y: 50, width: 200, height: 100), size: CGSize(width: 400, height: 200), start: 10)
        tracker.moved(CGPoint(x: 110, y: 60), 10.5, shape: 0)
        tracker.pressed(CGPoint(x: 110, y: 60), 11)
        tracker.released(11.1)
        tracker.pressed(CGPoint(x: 20, y: 60), 11.2)
        tracker.released(11.3)
        tracker.pause(at: 12)
        tracker.pressed(CGPoint(x: 110, y: 60), 12.5)
        tracker.released(12.6)
        tracker.typed("⌘C", 12.7)
        tracker.resume(at: 14)
        tracker.typed("⌘V", 15)
        let made = tracker.finish()
        eq(made.moves.map { [$0.time, $0.x, $0.y] }, [[500, 20, 20]])
        eq(made.clicks.count, 1)
        near(made.clicks.first?.up ?? 0, 1100, 0.001)
        eq(made.keys.map(\.keys), ["⌘V"])
        near(made.keys.first?.time ?? 0, 3000, 0.001)

        func key(_ flags: NSEvent.ModifierFlags, _ code: UInt16, _ text: String) -> String? {
            NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: flags, timestamp: 0, windowNumber: 0, context: nil,
                             characters: text, charactersIgnoringModifiers: text, isARepeat: false, keyCode: code).flatMap(InputWatcher.shortcut)?.display
        }
        eq(key(.command, 8, "c"), "⌘C")
        eq(key([], 8, "c"), nil, "typing")
        eq(key(.shift, 8, "C"), nil, "typing a capital")
        eq(key(.option, 8, "ç"), nil, "⌥ types characters")
        eq(key([], 96, "\u{F708}"), "F5")
    }

    private static func motion() {
        typealias Click = RecordingTrack.Click
        let clicks = [Click(time: 200, x: 0, y: 0, up: 300), Click(time: 3000, x: 0, y: 0, up: 3100), Click(time: 9000, x: 0, y: 0, up: 9100)]
        let zooms = RecordingZoom.automatic(clicks, length: 10_000)
        eq(zooms.map { [$0.from, $0.to] }, [[0, 4800], [8300, 10_000]], "clicks close together share a zoom")
        eq(RecordingZoom.automatic([], length: 5000), [])

        var track = RecordingTrack(width: 1000, height: 600, scale: 1)
        for i in 0..<600 { track.moves.append(.init(time: Double(i) * 1000 / 60, x: 500 + (i % 2 == 0 ? 8 : -8), y: 300, shape: 0)) }
        track.clicks = [Click(time: 5000, x: 508, y: 300, up: 5000)]
        let size = CGSize(width: 1000, height: 600)
        let m = RecordingMotion(track: track, size: size, length: 10_000, zooms: [], smooth: true)
        near(m.pointer(at: 2000)?.x ?? 0, 500, 2, "steadied")
        near(m.pointer(at: 5000)?.x ?? 0, 508, 0.01, "where it was clicked")
        near(RecordingMotion(track: track, size: size, length: 10_000, zooms: [], smooth: false).pointer(at: 2000)?.x ?? 0, 508, 0.01, "as it was")

        var corner = RecordingTrack(width: 1000, height: 600, scale: 1)
        corner.moves = [.init(time: 0, x: 990, y: 5, shape: 0), .init(time: 10_000, x: 990, y: 5, shape: 0)]
        let z = RecordingMotion(track: corner, size: size, length: 10_000, zooms: [.init(from: 2000, to: 6000, scale: 2)], smooth: true)
        eq(z.view(at: 0), .init(x: 500, y: 300, scale: 1))
        near(z.view(at: 4000).scale, 2)
        near(z.view(at: 4000).x, 750, 0.01, "stays inside")
        near(z.view(at: 4000).y, 150, 0.01)
        check((1.01...1.99).contains(z.view(at: 2300).scale), "eases in")
        near(z.view(at: 6100).scale, 1)
        let none = RecordingMotion(track: nil, size: size, length: 1000, zooms: [], smooth: true)
        eq(none.pointer(at: 500), nil)
        eq(none.view(at: 500), .init(x: 500, y: 300, scale: 1))
    }

    // MARK: - Drawing

    private static let ci = CIContext(options: [.workingColorSpace: CGColorSpace(name: CGColorSpace.sRGB)!])

    private static func drawn(_ image: CIImage, _ size: CGSize) -> PixelBuffer? {
        ci.createCGImage(image, from: CGRect(origin: .zero, size: size), format: .RGBA8, colorSpace: CGColorSpace(name: CGColorSpace.sRGB)!).flatMap { PixelBuffer($0) }
    }

    /// Left half `0x203040`, right half `0xC0D0E0`.
    private static func picture(_ w: Double, _ h: Double) -> CIImage {
        let left = CIImage(color: CIColor(cgColor: RecordingLook.color(0x203040))).cropped(to: CGRect(x: 0, y: 0, width: w / 2, height: h))
        let right = CIImage(color: CIColor(cgColor: RecordingLook.color(0xC0D0E0))).cropped(to: CGRect(x: w / 2, y: 0, width: w / 2, height: h))
        return left.composited(over: right)
    }

    private static func scene() {
        let size = CGSize(width: 800, height: 600), accent = RecordingLook.color(0xE0218A)
        func shown(_ look: RecordingLook, _ track: RecordingTrack? = nil, at t: Double = 0, side: Double = 4096) -> (PixelBuffer?, RecordingScene) {
            let scene = RecordingScene(look, track: track, recording: size, length: 5000, side: side, accent: accent)
            return (drawn(scene.draw(picture(800, 600), at: t), scene.size), scene)
        }
        func color(_ p: PixelBuffer?, _ x: Double, _ y: Double) -> [Int] {
            guard let c = p?.color(x: Int(x), y: Int(y)).hex.dropFirst(), let n = Int(c, radix: 16) else { return [] }
            return [n >> 16, n >> 8 & 255, n & 255]
        }
        func like(_ a: [Int], _ rgb: Int, _ by: Int = 3) -> Bool {
            a.count == 3 && zip(a, [rgb >> 16, rgb >> 8 & 255, rgb & 255]).allSatisfy { abs($0 - $1) <= by }
        }
        let (plain, _) = shown(.init())
        check(like(color(plain, 100, 100), 0x203040, 1) && like(color(plain, 700, 500), 0xC0D0E0, 1), "a plain look changes nothing: \(color(plain, 100, 100))")

        var look = RecordingLook()
        look.background = 7
        look.padding = 0.1
        let (card, scene) = shown(look)
        eq(scene.size, size)
        check(like(color(card, 2, 2), 0xFFFFFF, 6), "the background: \(color(card, 2, 2))")
        check(like(color(card, scene.place.minX + 40, 300), 0x203040), "the recording on it")
        check(!like(color(card, scene.place.minX + 1, scene.place.minY + 1), 0x203040), "round corners")
        look.shape = .tall
        eq(shown(look).1.size, CGSize(width: 1080, height: 1920))
        eq(shown(look, side: 960).1.size, CGSize(width: 540, height: 960), "a small preview")
        eq(RecordingLook.Shape.wide.size(for: size), CGSize(width: 1280, height: 720))

        var track = ScreenmarkSamples.track(size, length: 5000)
        track.moves = [.init(time: 0, x: 200, y: 150, shape: 0), .init(time: 5000, x: 200, y: 150, shape: 0)]
        track.clicks = [.init(time: 1000, x: 200, y: 150, up: 3000)]
        track.keys = [.init(time: 3500, keys: "⌘C")]
        var marks = RecordingLook()
        marks.keys = true
        marks.pointer = 1
        let ring = RecordingMarks.ringRadius.held * track.scale
        let (before, _) = shown(marks, track, at: 500)
        check(like(color(before, 200 + ring, 150), 0x203040), "no ring yet")
        let tip = color(before, 203, 160)
        check(!like(tip, 0x203040, 20), "the pointer, its tip where it points: \(tip)")
        check(like(color(before, 195, 145), 0x203040), "nothing before the tip")
        let (held, _) = shown(marks, track, at: 2000)
        check(like(color(held, 200 - ring, 150), 0xE0218A, 30), "the ring: \(color(held, 200 - ring, 150))")
        let keys = shown(marks, track, at: 4000).0
        check(like(color(keys, 400, 566), 0x43434A, 60) || like(color(keys, 400, 566), 0xFFFFFF, 60), "the shortcut's plate: \(color(keys, 400, 566))")
        check(like(color(held, 300, 566), 0x203040), "not before it's pressed")
        marks.clicks = false
        marks.zooms = [.init(from: 0, to: 5000, scale: 2)]
        let (zoomed, _) = shown(marks, track, at: 2500)
        // The view is at the top left, so what was the middle is now the right edge.
        check(like(color(zoomed, 790, 500), 0x203040) && like(color(shown(marks, nil, at: 2500).0, 410, 300), 0xC0D0E0), "zoomed where the pointer is")
        check(RecordingLook().isPlain(polished: false) && !RecordingLook().isPlain(polished: true) && !look.isPlain(polished: false), "plain")
    }

    // MARK: - Compressing

    private static func hdr() {
        func gray(_ v: Double) -> SIMD3<Double> { HDRPicture.color(.hlg, SIMD3(repeating: v)) * 255 }
        eq(gray(0), .zero)
        let white = gray(0.75)
        check(white.x > 220 && white.x < 245 && abs(white.x - white.z) < 3, "filmed white is white: \(white)")
        check(gray(1).y >= 253, "the brightest highlight: \(gray(1))")
        let steps = (0...20).map { gray(Double($0) / 20).y }
        check(zip(steps, steps.dropFirst()).allSatisfy { $0 < $1 }, "highlights stay apart: \(steps)")
        near(HDRPicture.color(.pq, SIMD3(repeating: 0.5806)).x, gray(0.75).x / 255, 0.01, "white in the other kind of HDR")
    }

    /// The Windows app's cases (`compress.rs`): the choices come out alike.
    private static func compressing() {
        typealias Goal = VideoCompressor.Goal
        let mb = VideoCompressor.megabyte
        func source(_ w: Double, _ h: Double, _ fps: Double, _ seconds: Double, _ bytes: Int) -> VideoCompressor.Source {
            .init(url: URL(fileURLWithPath: "/tmp/a.mp4"), size: CGSize(width: w, height: h), fps: fps, seconds: seconds, bytes: bytes, sound: true)
        }
        func plan(_ s: VideoCompressor.Source, _ goal: Goal) -> VideoCompressor.Plan? { try? VideoCompressor.plan(s, goal).get() }
        func why(_ s: VideoCompressor.Source, _ goal: Goal) -> String {
            if case .failure(let e) = VideoCompressor.plan(s, goal) { e.localizedDescription } else { "" }
        }
        // A phone's minute, a 4K one, a sideways one, and an ordinary 720p one.
        for s in [source(1920, 1080, 30, 60, 125 * mb), source(3840, 2160, 60, 60, 400 * mb), source(1080, 1920, 30, 60, 125 * mb), source(1280, 720, 30, 60, 30 * mb)] {
            let sizes = [Goal.best, .balanced, .small].map { plan(s, $0)?.bytes(60) ?? 0 }
            check(s.bytes > sizes[0] && sizes[0] > sizes[1] && sizes[1] > sizes[2] && sizes[2] > 0, "each choice is smaller than the one before: \(s.size) \(sizes)")
        }
        let tall = plan(source(1080, 1920, 60, 60, 125 * mb), .small)
        eq(tall?.size, CGSize(width: 720, height: 1280))
        eq(tall?.fps, 30)
        eq(tall?.asFilmed, false, "every other frame")
        eq(plan(source(1920, 1080, 30, 60, 125 * mb), .small)?.asFilmed, true, "all of them")
        let long = source(1920, 1080, 30, 600, 1200 * mb)
        var last = Double.infinity
        for limit in [100, 50, 25] {
            let p = plan(long, .limit(limit * mb))
            check(p.map { $0.bytes(600) < limit * mb && $0.size.height <= last } ?? false, "\(limit) MB: \(String(describing: p))")
            last = p.map { Double($0.size.height) } ?? 0
        }
        check(last < 720, "the picture gets smaller to stay clear")
        check(why(source(1920, 1080, 30, 7200, 9000 * mb), .limit(10 * mb)).contains("too long"), "too long")
        check(why(source(1920, 1080, 30, 10, 9 * mb), .limit(10 * mb)).contains("already under"), "already under")
        eq(plan(source(1920, 1080, 30, 10, 60 * mb), .limit(50 * mb))?.size, CGSize(width: 1920, height: 1080), "room for all of it")
        let small = source(1920, 1080, 30, 60, 5 * mb)
        check(plan(small, .best) == nil && plan(small, .balanced) == nil, "one that's small already is left alone")
        eq(plan(source(5120, 1440, 60, 60, 400 * mb), .best)?.size, CGSize(width: 4096, height: 1152), "wide ones fit the encoder")
        eq(RecordingFiles.shrunk(25_900_000, 5_600_000), "78% smaller")
    }

    /// A video like a phone's: stored on its side, its picture starting half a second late, and
    /// its frames far apart. Each of these once squashed, crashed or slowed what was made of it.
    private static func phone() async throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("screenmark-phone-\(ProcessInfo.processInfo.processIdentifier)")
        defer { try? FileManager.default.removeItem(at: folder) }
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let url = folder.appendingPathComponent("Phone.mov"), w = 320, h = 240
        let writer = try AVAssetWriter(outputURL: url, fileType: .mov)
        let input = AVAssetWriterInput(mediaType: .video, outputSettings: RecordingExport.videoSettings(CGSize(width: w, height: h), fps: 30))
        input.transform = CGAffineTransform(a: 0, b: 1, c: -1, d: 0, tx: Double(h), ty: 0)
        let frames = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: input, sourcePixelBufferAttributes: [
            kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA, kCVPixelBufferWidthKey as String: w, kCVPixelBufferHeightKey as String: h,
        ])
        writer.add(input)
        guard writer.startWriting() else { throw writer.error ?? RecordingError("It can't be written.") }
        writer.startSession(atSourceTime: .zero)
        let context = CIContext(), length = CMTime(value: 60, timescale: 30)
        // Dark, but its right third is light: the bottom one once it's upright.
        let light = CIImage(color: CIColor(red: 0.9, green: 0.9, blue: 0.9)).cropped(to: CGRect(x: 220, y: 0, width: 100, height: 240))
        let picture = light.composited(over: CIImage(color: CIColor(red: 0.1, green: 0.1, blue: 0.1)).cropped(to: CGRect(x: 0, y: 0, width: w, height: h)))
        // Two close together, so that it's a video of 30 frames a second, then four a second.
        for at in [15, 16] + Array(stride(from: 22, to: 60, by: 8)) {
            while !input.isReadyForMoreMediaData { try await Task.sleep(for: .milliseconds(2)) }
            var buffer: CVPixelBuffer?
            guard let pool = frames.pixelBufferPool, CVPixelBufferPoolCreatePixelBuffer(nil, pool, &buffer) == 0, let buffer else { throw RecordingError("No buffer.") }
            context.render(picture, to: buffer)
            frames.append(buffer, withPresentationTime: CMTime(value: CMTimeValue(at), timescale: 30))
        }
        input.markAsFinished()
        writer.endSession(atSourceTime: length)
        await writer.finishWriting()
        guard writer.status == .completed else { throw writer.error ?? RecordingError("It couldn't be written.") }

        eq(try await RecordingFiles.describe(url).size, CGSize(width: h, height: w), "upright")
        let model = try await RecordingEditorModel(url: url)
        eq(model.size, CGSize(width: h, height: w), "upright in the editor")
        model.close()

        /// The times of a video's frames, and how light the first is a sixth from its top and its bottom.
        func read(_ url: URL) async throws -> (times: [Double], top: Int, bottom: Int) {
            let asset = AVURLAsset(url: url), reader = try AVAssetReader(asset: asset)
            let output = AVAssetReaderTrackOutput(track: try await asset.loadTracks(withMediaType: .video)[0], outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA])
            reader.add(output)
            reader.startReading()
            var times: [Double] = [], top = 0, bottom = 0
            while let sample = output.copyNextSampleBuffer() {
                guard let image = CMSampleBufferGetImageBuffer(sample) else { continue }
                if times.isEmpty {
                    CVPixelBufferLockBaseAddress(image, .readOnly)
                    let row = CVPixelBufferGetBytesPerRow(image), middle = CVPixelBufferGetWidth(image) / 2 * 4, high = CVPixelBufferGetHeight(image)
                    if let p = CVPixelBufferGetBaseAddress(image)?.assumingMemoryBound(to: UInt8.self) { (top, bottom) = (Int(p[high / 6 * row + middle]), Int(p[high * 5 / 6 * row + middle])) }
                    CVPixelBufferUnlockBaseAddress(image, .readOnly)
                }
                times.append(CMSampleBufferGetPresentationTimeStamp(sample).seconds)
            }
            return (times, top, bottom)
        }
        let job = RecordingExport.Job(from: url, start: 0, end: 2000, look: RecordingLook(), track: nil, accent: CGColor(gray: 0, alpha: 1))
        for asFilmed in [false, true] {
            let out = folder.appendingPathComponent("\(asFilmed).mp4")
            try await RecordingExport.encode(job, .init(asFilmed: asFilmed), to: out, progress: .init())
            let made = try await read(out)
            check(made.top < 60 && made.bottom > 200, "turned the right way up, and its first frame shows from the start: \(made.top), \(made.bottom)")
            eq(made.times.first, 0)
            // Every 30th from half a second on, or only those there are.
            if asFilmed { check(made.times.count < 15, "each at its own time: \(made.times)") } else { check((44...46).contains(made.times.count), "all the time: \(made.times.count)") }
        }
    }

    // MARK: - Files

    private static func files() async {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("screenmark-checks-\(ProcessInfo.processInfo.processIdentifier)")
        defer { try? FileManager.default.removeItem(at: folder) }
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        @Sendable func touch(_ url: URL) { FileManager.default.createFile(atPath: url.path, contents: Data([1])) }
        let date = Calendar.current.date(from: DateComponents(year: 2026, month: 12, day: 22, hour: 14, minute: 5, second: 33))!
        let first = RecordingFiles.new(in: folder, at: date)
        eq(first.lastPathComponent, "Recording 2026-12-22 at 14.05.33.mp4")
        touch(RecordingFiles.unfinished(first))
        eq(RecordingFiles.new(in: folder, at: date).lastPathComponent, "Recording 2026-12-22 at 14.05.33 2.mp4", "one that was cut off keeps its name")
        eq(RecordingFiles.cutOff(in: folder).map(\.url.lastPathComponent), [first.lastPathComponent])
        eq(RecordingTrack.file(beside: first).lastPathComponent, "Recording 2026-12-22 at 14.05.33.track.json")
        let edited = RecordingFiles.beside(first, "edited", "gif")
        eq(edited.lastPathComponent, "Recording 2026-12-22 at 14.05.33 edited.gif")
        touch(edited)
        eq(RecordingFiles.beside(edited, "edited", "gif").lastPathComponent, "Recording 2026-12-22 at 14.05.33 edited 2.gif")
        do {
            let video = folder.appendingPathComponent("Trip.mov")
            touch(video)
            // Two windows at once: neither file is there when the other starts.
            async let one = RecordingFiles.make(beside: video, "compressed", "mp4") { touch($0); try await Task.sleep(for: .milliseconds(30)) }
            async let two = RecordingFiles.make(beside: video, "compressed", "mp4") { touch($0); try await Task.sleep(for: .milliseconds(30)) }
            eq(try await [one, two].map(\.lastPathComponent).sorted(), ["Trip compressed 2.mp4", "Trip compressed.mp4"], "copies at once")
            _ = try? await RecordingFiles.make(beside: video, "edited", "mp4") { touch($0); throw CancellationError() }
            eq(try FileManager.default.contentsOfDirectory(atPath: folder.path).filter { $0.hasPrefix("Trip") }.count, 3, "nothing half made is left")
        } catch { check(false, "make: \(error)") }
        do {
            _ = try await RecordingFiles.rescue(RecordingFiles.unfinished(first), to: first)
            check(false, "one byte isn't a recording")
        } catch {
            check(RecordingFiles.cutOff(in: folder).isEmpty, "not tried again")
            check(FileManager.default.fileExists(atPath: RecordingFiles.unfinished(first).path + ".damaged"), "but kept")
        }
        eq([RecordingFiles.clock(7.9), RecordingFiles.clock(754), RecordingFiles.clock(3723)], ["0:07", "12:34", "1:02:03"])
        eq([RecordingFiles.size(500), RecordingFiles.size(3_400_000), RecordingFiles.size(2_150_000_000)], ["1 KB", "3.4 MB", "2.15 GB"])
    }

    private static func gif() throws {
        let w = 120, h = 80
        func frame(_ square: Int) -> [UInt8] {
            var p = [UInt8](repeating: 255, count: w * h * 4)
            for y in 0..<h { for x in 0..<w {
                let i = (y * w + x) * 4
                let inside = x >= square && x < square + 10 && y >= 20 && y < 30
                p[i] = inside ? 20 : UInt8(x); p[i + 1] = inside ? 40 : UInt8(y); p[i + 2] = inside ? 220 : 90
            } }
            return p
        }
        var data = Data()
        let gif = try GifWriter(width: w, height: h) { data.append($0) }
        try gif.add(frame(10), rowBytes: w * 4, at: 0)
        let first = gif.bytes
        try gif.add(frame(10), rowBytes: w * 4, at: 10)
        try gif.add(frame(50), rowBytes: w * 4, at: 30)
        let whole = gif.bytes
        try gif.finish(at: 100)
        eq(gif.bytes, data.count)
        check(data.count - whole < whole, "only what changed is kept: \(first), \(whole), \(data.count)")
        guard let source = CGImageSourceCreateWithData(data as CFData, nil) else { return check(false, "ImageIO reads it") }
        eq(CGImageSourceGetCount(source), 2, "a frame with no change lasts longer")
        let delays = (0..<CGImageSourceGetCount(source)).map { i -> Double in
            let all = CGImageSourceCopyPropertiesAtIndex(source, i, nil) as? [CFString: Any]
            return (all?[kCGImagePropertyGIFDictionary] as? [CFString: Any])?[kCGImagePropertyGIFUnclampedDelayTime] as? Double ?? 0
        }
        eq(delays, [0.3, 0.7])
        guard let last = CGImageSourceCreateImageAtIndex(source, 1, nil), let p = PixelBuffer(last) else { return check(false, "its last frame") }
        func at(_ x: Int, _ y: Int) -> [Int] { let n = Int(p.color(x: x, y: y).hex.dropFirst(), radix: 16) ?? 0; return [n >> 16, n >> 8 & 255, n & 255] }
        func close(_ a: [Int], _ b: [Int]) -> Bool { zip(a, b).allSatisfy { abs($0 - $1) <= 8 } }
        check(close(at(55, 25), [220, 40, 20]), "the square where it went: \(at(55, 25))")
        check(close(at(15, 25), [90, 25, 15]), "and not where it was: \(at(15, 25))")
        check(close(at(110, 70), [90, 70, 110]), "the rest as before: \(at(110, 70))")
    }
}

/// Made-up content for the harness.
@MainActor
enum ScreenmarkSamples {
    static func image(_ w: Double, _ h: Double, _ draw: (CGContext) -> Void) -> CGImage? {
        guard let ctx = RecordingMarks.context(w, h) else { return nil }
        draw(ctx)
        return ctx.makeImage()
    }

    /// Someone in front of the camera.
    static func face() -> CGImage? {
        image(480, 360) { ctx in
            ctx.setFillColor(RecordingLook.color(0x7FB2C9)); ctx.fill(CGRect(x: 0, y: 0, width: 480, height: 360))
            ctx.setFillColor(RecordingLook.color(0x35506B)); ctx.fillEllipse(in: CGRect(x: 110, y: -170, width: 260, height: 290))
            ctx.setFillColor(RecordingLook.color(0xE9BE9A)); ctx.fillEllipse(in: CGRect(x: 175, y: 105, width: 130, height: 165))
        }
    }

    static func finished() -> FinishedRecording {
        let picture = image(640, 400) { ctx in
            ctx.setFillColor(RecordingLook.color(0xEEF1F6)); ctx.fill(CGRect(x: 0, y: 0, width: 640, height: 400))
            for i in 0..<6 {
                ctx.setFillColor(RecordingLook.color(i % 2 == 0 ? 0x5B677A : 0xB9C2D0))
                ctx.fill(CGRect(x: 40, y: 330 - i * 50, width: 520 - i * 60, height: 22))
            }
        }
        return FinishedRecording(url: URL(fileURLWithPath: "/tmp/Recording 2026-12-22 at 14.05.33.mp4"), seconds: 83, size: CGSize(width: 1920, height: 1200),
                                 bytes: 12_400_000, picture: picture)
    }

    /// The pointer going round, clicking on the way.
    static func track(_ size: CGSize, length: Double) -> RecordingTrack {
        var track = RecordingTrack(width: Int(size.width), height: Int(size.height), scale: 2)
        let arrow = NSCursor.arrow, w = arrow.image.size.width, h = arrow.image.size.height
        let drawn = image(w * 4, h * 4) { ctx in
            NSGraphicsContext.saveGraphicsState()
            NSGraphicsContext.current = NSGraphicsContext(cgContext: ctx, flipped: false)
            arrow.image.draw(in: NSRect(x: 0, y: 0, width: w * 4, height: h * 4))
            NSGraphicsContext.restoreGraphicsState()
        }
        if let png = drawn.flatMap({ NSBitmapImageRep(cgImage: $0).representation(using: .png, properties: [:]) }) {
            track.shapes = [.init(png: RecordingTrack.hex(png), hotspot: [arrow.hotSpot.x * 4, arrow.hotSpot.y * 4], width: w * 2)]
        }
        for t in stride(from: 0, through: length, by: 1000 / 60) {
            let turn = t / 4000 * 2 * Double.pi
            track.moved(.init(time: t, x: size.width * (0.5 + 0.3 * cos(turn)), y: size.height * (0.5 + 0.3 * sin(turn)), shape: 0))
        }
        for t in stride(from: 1500, to: length, by: 6000) {
            guard let at = track.moves.last(where: { $0.time <= t }) else { continue }
            track.clicks.append(.init(time: t, x: at.x, y: at.y, up: t + 120))
            track.keys.append(.init(time: t + 900, keys: "⌘C"))
        }
        return track
    }
}
