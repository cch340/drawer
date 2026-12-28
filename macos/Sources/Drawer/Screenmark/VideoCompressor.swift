@preconcurrency import AVFoundation

/// Makes a smaller copy of any video: how small each choice makes it (`plan`), and making it
/// (`make`). The original never changes. The choices and their numbers are the Windows app's
/// (`compress.rs`).
enum VideoCompressor {
    /// The video to make smaller.
    struct Source: Sendable {
        var url: URL
        /// Upright, as it's seen.
        var size: CGSize
        var fps: Double
        var seconds: Double
        var bytes: Int
        var sound: Bool
        /// The label its colors get in the copy.
        var transfer = RecordingExport.transferFunction
        /// Whether its frames come so close together at times that keeping them all is more than
        /// `fps` a second: a screen recording has few frames, and then many.
        var quickest = 0.0

        /// The longer side when the shorter one is at most `short`.
        fileprivate func side(_ short: Double) -> Double {
            let scale = min(short / min(size.width, size.height), RecordingExport.largest / max(size.width, size.height), 1)
            return (max(size.width, size.height) * scale).rounded()
        }

        fileprivate func plan(_ short: Double, _ most: Double, _ soundBits: Int) -> Plan {
            let side = side(short)
            return Plan(side: side, size: RecordingLook.fit(size, side), fps: min(fps, most), asFilmed: max(quickest, fps) <= most * 1.05,
                        video: 0, sound: sound ? soundBits : 0)
        }
    }

    enum Goal: Hashable, Sendable {
        case best, balanced, small
        /// At most this many bytes.
        case limit(Int)
    }

    /// The limits offered, in MB: what chats and email take.
    static let limits = [10, 16, 25, 50, 100]
    static let megabyte = 1_000_000

    /// How a video is made smaller.
    struct Plan: Equatable, Sendable {
        var side: Double
        /// The size that makes it.
        var size: CGSize
        var fps: Double
        /// Every frame is kept, at its own time.
        var asFilmed: Bool
        /// Bits a second.
        var video: Int
        /// The same; 0 without sound.
        var sound: Int
        var limit: Int?

        /// About how big it will be.
        func bytes(_ seconds: Double) -> Int { Int((Double(video + sound) / 8 + VideoCompressor.index) * seconds) }
    }

    /// Bytes a second that say where each frame and packet of sound is.
    private static let index = 1000.0
    /// Fewer bits to a pixel than this isn't worth looking at.
    private static let least = 0.02

    /// What the shorter side may be made to fit a limit.
    private static let heights = [2160.0, 1440, 1080, 720, 540, 360, 240]

    static func open(_ url: URL) async throws -> Source {
        let asset = AVURLAsset(url: url, options: [AVURLAssetPreferPreciseDurationAndTimingKey: true])
        guard try await !asset.load(.hasProtectedContent) else { throw RecordingError("It's protected against copying.") }
        guard let track = try await asset.loadTracks(withMediaType: .video).first else { throw RecordingError("There's no picture in it.") }
        guard try await track.load(.isDecodable) else { throw RecordingError("macOS can't read this kind of video.") }
        let picture = try await RecordingExport.Picture(asset, track)
        let seconds = picture.length.seconds
        guard seconds.isFinite, seconds > 0 else { throw RecordingError("It doesn't say how long it is.") }
        let (average, shortest, formats) = try await track.load(.nominalFrameRate, .minFrameDuration, .formatDescriptions)
        let steady = 1 / picture.frame.seconds, bytes = try RecordingFiles.bytes(url)
        // The average, but for a recording of a still screen: that has few frames.
        let fps = Double(average) > steady * 0.75 ? Double(average) : steady
        var source = Source(url: url, size: picture.size, fps: min(max(fps.rounded(), 1), 120), seconds: seconds, bytes: bytes,
                            sound: try await !asset.loadTracks(withMediaType: .audio).isEmpty)
        // A few frames of a phone's come a little early.
        let quickest = shortest.isNumeric && shortest.seconds > 0 ? 1 / shortest.seconds : 0
        source.quickest = quickest < source.fps * 1.5 ? source.fps : quickest
        // A camera's colors keep their numbers, for players that don't look at the label.
        let label = formats.first.flatMap { CMFormatDescriptionGetExtension($0, extensionKey: kCMFormatDescriptionExtension_TransferFunction) as? String }
        if picture.hdr == nil, label != kCMFormatDescriptionTransferFunction_sRGB as String { source.transfer = AVVideoTransferFunction_ITU_R_709_2 }
        return source
    }

    /// How to reach `goal`, or why it can't be.
    static func plan(_ from: Source, _ goal: Goal) -> Result<Plan, RecordingError> {
        // What the video has now, as far as the file's size says.
        let now = Double(from.bytes) * 8 / from.seconds
        func bits(_ p: Plan, _ perPixel: Double) -> Double { RecordingExport.bitrate(p.size, fps: p.fps, perPixel: perPixel) }
        func quality(_ short: Double, _ fps: Double, _ sound: Int, _ perPixel: Double, _ ofNow: Double) -> Plan {
            var p = from.plan(short, fps, sound)
            p.video = Int(max(min(bits(p, perPixel), now * ofNow - Double(p.sound)), bits(p, least)))
            return p
        }
        let best = quality(2160, 60, 160_000, 0.1, 0.9)
        var plan: Plan?
        switch goal {
        case .best: plan = best
        case .balanced: plan = quality(1080, 60, 128_000, 0.06, 0.6)
        case .small: plan = quality(720, 30, 96_000, 0.05, 0.35)
        case .limit(let limit):
            guard from.bytes > limit else { return .failure(RecordingError("It's already under \(limit / megabyte) MB")) }
            // The encoder only comes close to what it's asked for.
            let room = Double(limit) * 0.94
            if Double(best.bytes(from.seconds)) <= room {
                plan = best
            } else {
                for short in heights {
                    var p = from.plan(short, 30, 96_000)
                    let left = (room / from.seconds - index) * 8 - Double(p.sound)
                    // Better small and clear than big and blurred.
                    guard left >= bits(p, 0.045) || (short == 240 && left >= bits(p, least)) else { continue }
                    p.video = Int(min(left, Double(best.video)))
                    plan = p
                    break
                }
            }
            plan?.limit = limit
            if plan == nil { return .failure(RecordingError("It's too long to fit in \(limit / megabyte) MB. Try a bigger limit")) }
        }
        guard let plan, Double(plan.bytes(from.seconds)) <= Double(from.bytes) * 0.97 else {
            return .failure(RecordingError("It's about as small as this makes it already"))
        }
        return .success(plan)
    }

    /// Writes the smaller video to `to`. Fails if it comes out no smaller.
    static func make(_ from: Source, _ plan: Plan, to: URL, progress: RecordingExport.Progress) async throws {
        var plan = plan
        for _ in 0..<4 {
            let how = RecordingExport.Encoding(side: plan.side, frame: CMTime(value: 1000, timescale: CMTimeScale((plan.fps * 1000).rounded())), asFilmed: plan.asFilmed,
                                               video: plan.video, sound: plan.sound, transfer: from.transfer, compact: true)
            let job = RecordingExport.Job(from: from.url, start: 0, end: from.seconds * 1000, look: RecordingLook(), track: nil, accent: CGColor(gray: 0, alpha: 1))
            try? FileManager.default.removeItem(at: to)
            try await RecordingExport.encode(job, how, to: to, progress: progress)
            let bytes = try RecordingFiles.bytes(to)
            if let limit = plan.limit, bytes > limit {
                // Its detail took more than was asked for: again, with less. When it's far more,
                // the encoder can't make this size any smaller, so the picture has to be.
                if Double(bytes) > Double(limit) * 1.25, let short = heights.first(where: { $0 < min(plan.size.width, plan.size.height) }) {
                    let smaller = from.plan(short, plan.fps, plan.sound)
                    (plan.side, plan.size) = (smaller.side, smaller.size)
                } else {
                    plan.video = Int(Double(plan.video) * Double(limit) / Double(bytes) * 0.93)
                }
                continue
            }
            guard bytes < from.bytes else { throw RecordingError("It came out no smaller, so it wasn't kept.") }
            return
        }
        throw RecordingError("It couldn't be made small enough. Try a bigger limit.")
    }
}
