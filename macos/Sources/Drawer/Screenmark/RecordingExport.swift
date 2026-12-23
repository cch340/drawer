@preconcurrency import AVFoundation
import CoreVideo

/// Writes the edited recording: a video, or a GIF.
enum RecordingExport {
    /// What to export. `start` and `end`: the part that's kept, in milliseconds.
    struct Job: Sendable {
        var from: URL
        var start, end: Double
        var look: RecordingLook
        var track: RecordingTrack?
        var accent: CGColor
    }

    /// How a GIF is made. `side`: its longer side at most.
    struct GifSize: Equatable, Sendable {
        var side = 800
        var fps = 15
        static let sides = [480, 640, 800, 1080]
        static let speeds = [10, 15, 20]
    }

    /// How far an export is, and a way to end it.
    final class Progress: @unchecked Sendable {
        private let lock = NSLock()
        private var done = 0.0
        private var ended = false
        var part: Double { lock.withLock { done } }
        var isCancelled: Bool { lock.withLock { ended } }
        func cancel() { lock.withLock { ended = true } }
        func at(_ part: Double) throws {
            lock.withLock { done = part }
            if isCancelled { throw CancellationError() }
        }
    }

    /// The largest side a video is made with.
    static let largest = 4096.0

    // MARK: - Video settings, the recorder's too

    /// Bits a second: screens are mostly still and sharp, so this is about small text staying
    /// readable while something scrolls. (As on Windows.)
    static func bitrate(_ size: CGSize, fps: Double) -> Int {
        // 60 frames need less than twice what 30 do: they differ less from each other.
        let rate = size.width * size.height * 30 * pow(fps / 30, 0.6) * 0.1
        return Int(min(max(rate, 1_500_000), 60_000_000))
    }

    /// macOS 14 can't label a file as sRGB: there it's marked as ordinary video, which is close.
    static var transferFunction: String {
        if #available(macOS 15.0, *) { return AVVideoTransferFunction_IEC_sRGB }
        return AVVideoTransferFunction_ITU_R_709_2
    }

    static func videoSettings(_ size: CGSize, fps: Double) -> [String: Any] {
        let compression: [String: Any] = [
            AVVideoAverageBitRateKey: bitrate(size, fps: fps),
            AVVideoProfileLevelKey: AVVideoProfileLevelH264HighAutoLevel,
            AVVideoMaxKeyFrameIntervalDurationKey: 2,
            AVVideoExpectedSourceFrameRateKey: Int(fps.rounded()),
            AVVideoAllowFrameReorderingKey: false,
        ]
        // The numbers in the file are the screen's own (sRGB) and say so: they look right both in
        // players that go by the label and in those that don't.
        let colors: [String: Any] = [
            AVVideoColorPrimariesKey: AVVideoColorPrimaries_ITU_R_709_2,
            AVVideoTransferFunctionKey: transferFunction,
            AVVideoYCbCrMatrixKey: AVVideoYCbCrMatrix_ITU_R_709_2,
        ]
        return [
            AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: Int(size.width), AVVideoHeightKey: Int(size.height),
            AVVideoCompressionPropertiesKey: compression, AVVideoColorPropertiesKey: colors,
        ]
    }

    static var soundSettings: [String: Any] {
        [AVFormatIDKey: kAudioFormatMPEG4AAC, AVSampleRateKey: SoundMixer.rate, AVNumberOfChannelsKey: 2, AVEncoderBitRateKey: 192_000]
    }

    // MARK: - Video

    /// Copies a video as it is, without encoding it again, from `start` to `end` milliseconds.
    static func copy(_ from: URL, to: URL, start: Double, end: Double?) async throws {
        let asset = AVURLAsset(url: from)
        guard let export = AVAssetExportSession(asset: asset, presetName: AVAssetExportPresetPassthrough) else {
            throw RecordingError("It can't be copied.")
        }
        export.outputURL = to
        export.outputFileType = .mp4
        export.shouldOptimizeForNetworkUse = true
        if let end { export.timeRange = CMTimeRange(start: time(start), end: time(end)) }
        await export.export()
        if let error = export.error { throw error }
        guard export.status == .completed else { throw RecordingError("It couldn't be copied.") }
    }

    private static func time(_ ms: Double) -> CMTime { CMTime(value: CMTimeValue((ms * 90).rounded()), timescale: 90_000) }

    static func video(_ job: Job, to: URL, progress: Progress) async throws {
        do {
            if job.look.isPlain(polished: job.track != nil), job.start < 8 {
                // Nothing changes but the end: the frames are copied as they are.
                try await copy(job.from, to: to, start: 0, end: job.end)
            } else {
                try await encode(job, to: to, progress: progress)
            }
            try progress.at(1)
        } catch {
            try? FileManager.default.removeItem(at: to)
            throw error
        }
    }

    /// How long each frame of a video lasts. (`nominalFrameRate` is only an average, and a
    /// recording of a still screen has few frames.)
    static func frameDuration(_ track: AVAssetTrack) async throws -> CMTime {
        let shortest = try await track.load(.minFrameDuration)
        guard shortest.isNumeric, shortest.seconds > 0 else { return CMTime(value: 1, timescale: 30) }
        return shortest.seconds < 1.0 / 61 ? CMTime(value: 1, timescale: 60) : shortest.seconds > 0.1 ? CMTime(value: 1, timescale: 10) : shortest
    }

    private static func reader(_ job: Job, side: Double, frame: CMTime?, format: OSType, sound: Bool, range: CMTimeRange? = nil) async throws
        -> (reader: AVAssetReader, video: AVAssetReaderVideoCompositionOutput, sound: AVAssetReaderTrackOutput?, scene: RecordingScene, frame: CMTime) {
        let asset = AVURLAsset(url: job.from)
        guard let track = try await asset.loadTracks(withMediaType: .video).first else { throw RecordingError("There's no picture in it.") }
        let own = try await frameDuration(track)
        let frame = frame ?? own
        let length = try await asset.load(.duration).seconds * 1000
        let scene = RecordingScene(job.look, track: job.track, recording: try await track.load(.naturalSize), length: length, side: side, accent: job.accent)
        let reader = try AVAssetReader(asset: asset)
        reader.timeRange = range ?? CMTimeRange(start: time(job.start), end: time(job.end))
        let video = AVAssetReaderVideoCompositionOutput(videoTracks: [track], videoSettings: [kCVPixelBufferPixelFormatTypeKey as String: format])
        video.videoComposition = scene.composition(for: asset, frame: frame)
        video.alwaysCopiesSampleData = false
        reader.add(video)
        var heard: AVAssetReaderTrackOutput?
        if sound, let track = try await asset.loadTracks(withMediaType: .audio).first {
            let output = AVAssetReaderTrackOutput(track: track, outputSettings: [
                AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: SoundMixer.rate, AVNumberOfChannelsKey: 2,
                AVLinearPCMBitDepthKey: 16, AVLinearPCMIsFloatKey: false, AVLinearPCMIsBigEndianKey: false, AVLinearPCMIsNonInterleaved: false,
            ])
            reader.add(output)
            heard = output
        }
        guard reader.startReading() else { throw reader.error ?? RecordingError("It can't be read.") }
        return (reader, video, heard, scene, frame)
    }

    private static func encode(_ job: Job, to: URL, progress: Progress) async throws {
        let (reader, video, sound, scene, frame) = try await reader(job, side: largest, frame: nil, format: kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange, sound: true)
        let writer = try AVAssetWriter(outputURL: to, fileType: .mp4)
        writer.shouldOptimizeForNetworkUse = true
        var pairs: [(from: AVAssetReaderOutput, to: AVAssetWriterInput)] = []
        pairs.append((video, AVAssetWriterInput(mediaType: .video, outputSettings: videoSettings(scene.size, fps: 1 / frame.seconds))))
        if let sound { pairs.append((sound, AVAssetWriterInput(mediaType: .audio, outputSettings: soundSettings))) }
        for pair in pairs { writer.add(pair.to) }
        guard writer.startWriting() else { throw writer.error ?? RecordingError("The file can't be written.") }
        writer.startSession(atSourceTime: time(job.start))
        let used = OneThread(value: (reader, writer, pairs))
        try await onThread {
            let (reader, writer, inputs) = used.value
            defer { if writer.status == .writing, progress.isCancelled { writer.cancelWriting() } }
            var open = [Bool](repeating: true, count: inputs.count)
            while open.contains(true) {
                var idle = true
                for (i, pair) in inputs.enumerated() where open[i] && pair.to.isReadyForMoreMediaData {
                    idle = false
                    guard let sample = pair.from.copyNextSampleBuffer() else {
                        pair.to.markAsFinished()
                        open[i] = false
                        continue
                    }
                    if i == 0 {
                        let at = CMSampleBufferGetPresentationTimeStamp(sample).seconds * 1000
                        do { try progress.at(min(max((at - job.start) / max(job.end - job.start, 1), 0), 0.99)) } catch {
                            reader.cancelReading()
                            throw error
                        }
                    }
                    guard pair.to.append(sample) else {
                        reader.cancelReading()
                        throw writer.error ?? RecordingError("The file can't be written.")
                    }
                }
                if writer.status == .failed { throw writer.error ?? RecordingError("The file can't be written.") }
                if idle { usleep(2000) }
            }
            if reader.status == .failed { throw reader.error ?? RecordingError("It can't be read.") }
        }
        writer.endSession(atSourceTime: time(job.end))
        await writer.finishWriting()
        guard writer.status == .completed else { throw writer.error ?? RecordingError("The file can't be finished.") }
    }

    /// AVFoundation's readers and writers, handed to the one thread that uses them.
    private struct OneThread<T>: @unchecked Sendable { let value: T }

    /// Runs long work on a thread of its own, behind everything else: a recording may be going on.
    private static func onThread<T: Sendable>(_ work: @escaping @Sendable () throws -> T) async throws -> T {
        try await withCheckedThrowingContinuation { done in
            DispatchQueue.global(qos: .utility).async { done.resume(with: Result { try work() }) }
        }
    }

    // MARK: - GIF

    /// Reads the frames `range` (numbers, `size.fps` a second, from the job's start), in order.
    private static func frames(_ job: Job, _ size: GifSize, _ range: Range<Int>, take: @escaping @Sendable (Int, CVPixelBuffer) throws -> Void) async throws {
        let step = CMTime(value: 1, timescale: CMTimeScale(size.fps))
        let start = time(job.start) + CMTime(value: CMTimeValue(range.lowerBound), timescale: CMTimeScale(size.fps))
        let span = CMTimeRange(start: start, duration: CMTime(value: CMTimeValue(range.count), timescale: CMTimeScale(size.fps)))
        let (reader, video, _, _, _) = try await reader(job, side: Double(size.side), frame: step, format: kCVPixelFormatType_32BGRA, sound: false, range: span)
        let used = OneThread(value: (reader, video))
        try await onThread {
            let (reader, video) = used.value
            var n = range.lowerBound
            while n < range.upperBound, let sample = video.copyNextSampleBuffer() {
                guard let buffer = CMSampleBufferGetImageBuffer(sample) else { continue }
                do { try take(n, buffer) } catch {
                    reader.cancelReading()
                    throw error
                }
                n += 1
            }
            if reader.status == .failed { throw reader.error ?? RecordingError("It can't be read.") }
            reader.cancelReading()
        }
    }

    /// The writer made with the first frame, whose size it has. Used on one thread at a time.
    private final class Making: @unchecked Sendable {
        var gif: GifWriter?

        func add(_ buffer: CVPixelBuffer, at: Int, onlyAsShown: Bool = false, write: @escaping (Data) throws -> Void) throws {
            CVPixelBufferLockBaseAddress(buffer, .readOnly)
            defer { CVPixelBufferUnlockBaseAddress(buffer, .readOnly) }
            guard let base = CVPixelBufferGetBaseAddress(buffer)?.assumingMemoryBound(to: UInt8.self) else { return }
            let row = CVPixelBufferGetBytesPerRow(buffer)
            if gif == nil {
                gif = try GifWriter(width: CVPixelBufferGetWidth(buffer), height: CVPixelBufferGetHeight(buffer), write: write)
                if onlyAsShown { gif?.startFrom(base, rowBytes: row); return }
            }
            try gif?.add(base, rowBytes: row, at: at)
        }
    }

    private static func count(_ job: Job, _ size: GifSize) -> Int {
        max(Int(((job.end - job.start) / 1000 * Double(size.fps)).rounded()), 1)
    }

    static func hundredths(_ n: Int, _ fps: Int) -> Int { Int((Double(n) * 100 / Double(fps)).rounded()) }

    static func gif(_ job: Job, _ size: GifSize, to: URL, progress: Progress) async throws {
        let count = count(job, size), making = Making()
        do {
            FileManager.default.createFile(atPath: to.path, contents: nil)
            let file = try FileHandle(forWritingTo: to)
            defer { try? file.close() }
            try await frames(job, size, 0..<count) { n, buffer in
                try progress.at(Double(n) / Double(count))
                try making.add(buffer, at: hundredths(n, size.fps)) { try file.write(contentsOf: $0) }
            }
            guard let gif = making.gif else { throw RecordingError("Nothing was recorded there.") }
            try gif.finish(at: hundredths(count, size.fps))
        } catch {
            try? FileManager.default.removeItem(at: to)
            throw error
        }
    }

    /// About how big the GIF will be: its first frame, and what changes at some places along it.
    static func estimate(_ job: Job, _ size: GifSize, progress: Progress) async throws -> Int {
        let count = count(job, size)
        let asset = AVURLAsset(url: job.from)
        guard let track = try await asset.loadTracks(withMediaType: .video).first else { throw RecordingError("There's no picture in it.") }
        let motion = RecordingMotion(track: job.track, size: try await track.load(.naturalSize), length: try await asset.load(.duration).seconds * 1000,
                                     zooms: job.look.zooms, smooth: job.look.smooth)
        // While a zoom moves everything changes, which takes many times more: those count on their own.
        func view(_ n: Int) -> RecordingMotion.View { motion.view(at: job.start + Double(n) * 1000 / Double(size.fps)) }
        var moving: [Int] = [], still: [Int] = []
        for n in 1..<max(count, 1) + 1 where n < count { if view(n) != view(n - 1) { moving.append(n) } else { still.append(n) } }

        func bytes(_ range: Range<Int>, whole: Bool) async throws -> Int {
            try progress.at(0)
            let making = Making()
            let before = Counter()
            try await frames(job, size, range) { n, buffer in
                try progress.at(0)
                before.value = making.gif?.bytes ?? 0
                // Changes too small to draw add up over a few frames, so each comes with some before it.
                try making.add(buffer, at: n * 10, onlyAsShown: !whole) { _ in }
                try making.gif?.flush(until: n * 10 + 10)
            }
            return (making.gif?.bytes ?? 0) - (whole ? 0 : before.value)
        }
        func average(_ numbers: [Int], few: Int) async throws -> Double {
            let some = numbers.count <= few ? numbers : (0..<few).map { numbers[($0 * 2 + 1) * numbers.count / (few * 2)] }
            guard !some.isEmpty else { return 0 }
            var sum = 0
            for n in some { sum += try await bytes(max(n - 4, 0)..<n + 1, whole: false) }
            return Double(sum) / Double(some.count)
        }
        let first = try await bytes(0..<1, whole: true)
        let moved = try await average(moving, few: 8) * Double(moving.count)
        let stayed = try await average(still, few: 12) * Double(still.count)
        return first + Int(moved + stayed)
    }

    private final class Counter: @unchecked Sendable { var value = 0 }
}
