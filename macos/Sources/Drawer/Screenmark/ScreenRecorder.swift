import AppKit
@preconcurrency import AVFoundation
@preconcurrency import ScreenCaptureKit

/// One recording: the screen and sound from ScreenCaptureKit, the microphone from AVFoundation,
/// into an MP4.
///
/// - Everything happens on `queue`, which the pictures, the sound and the timer all arrive on.
/// - macOS sends a picture only when something changed. Each goes in the file at its own time,
///   and a still screen's last one is written again now and then, so sound isn't held up waiting
///   for a picture and a recording that's cut off has all of its length.
/// - The file is written in pieces of a second (`….recording.mp4`), so a crash loses only the
///   last one. It gets its own name once it's finished.
final class ScreenRecorder: NSObject, SCStreamOutput, SCStreamDelegate, AVCaptureAudioDataOutputSampleBufferDelegate, @unchecked Sendable {
    struct Options: Sendable {
        var displayID: CGDirectDisplayID
        /// What to record: in points, from the display's top left (see `fit`).
        var rect: CGRect
        /// The video's size in pixels.
        var size: CGSize
        var fps: Int
        var pointer: Bool
        var computerSound: Bool
        var microphone: Bool
        /// Drawer's own windows that belong in the video as it starts: rings, shortcuts, the camera,
        /// and those in `CaptureVisibility`. `include` changes them.
        var ownWindows: [CGWindowID]
        var url: URL
    }

    struct Report: Sendable {
        var seconds = 0.0
        var frames = 0
        /// Pictures left out because the encoder couldn't keep up.
        var late = 0
        /// Why it ended by itself, if it did.
        var problem: String?
    }

    let options: Options
    /// It ended by itself: the display went away, the disk is full, or macOS's own menu stopped it.
    private let onEnd: @Sendable () -> Void

    private let queue = DispatchQueue(label: "Screenmark recorder", qos: .userInteractive)
    private var stream: SCStream?
    private var microphone: AVCaptureSession?
    private var writer: AVAssetWriter?
    private var video: AVAssetWriterInput?
    private var adaptor: AVAssetWriterInputPixelBufferAdaptor?
    private var sound: AVAssetWriterInput?
    private var soundFormat: CMAudioFormatDescription?
    private var mixer: SoundMixer
    private var timer: DispatchSourceTimer?
    private var timeline: RecordingTimeline?
    private var started: CheckedContinuation<Double, Error>?
    private var stoppedAt: Double?
    /// The screen as it is now, and as it was when it was last in the recording: during a pause
    /// they differ, and what's on the screen then must never get in.
    private var latest: CVPixelBuffer?
    private var recorded: CVPixelBuffer?
    private var lastTick = -1
    private var report = Report()
    private var ended = false
    private var awake: NSObjectProtocol?

    init(_ options: Options, onEnd: @escaping @Sendable () -> Void) {
        self.options = options
        self.onEnd = onEnd
        mixer = SoundMixer(tracks: 2)
    }

    /// The part of `rect` (points, from the display's top left) that can be recorded, on whole
    /// pixels, and the video's size: even, and no more than Macs' encoders take.
    static func fit(_ rect: CGRect, display: CGSize, scale: Double) -> (rect: CGRect, size: CGSize)? {
        let inside = rect.intersection(CGRect(origin: .zero, size: display))
        guard !inside.isNull else { return nil }
        let x = (inside.minX * scale).rounded(), y = (inside.minY * scale).rounded()
        let w = ((inside.maxX * scale).rounded() - x), h = ((inside.maxY * scale).rounded() - y)
        guard w >= 32, h >= 32 else { return nil }
        let pixels = CGSize(width: RecordingLook.even(w), height: RecordingLook.even(h))
        let most = 4096.0 * 2304
        let shrink = min(1, 4096 / max(pixels.width, pixels.height), (most / (pixels.width * pixels.height)).squareRoot())
        let size = shrink < 1 ? CGSize(width: RecordingLook.even(pixels.width * shrink), height: RecordingLook.even(pixels.height * shrink)) : pixels
        return (CGRect(x: x / scale, y: y / scale, width: pixels.width / scale, height: pixels.height / scale), size)
    }

    // MARK: - Starting

    /// Starts, and returns when the first picture was on the screen (`HostClock`).
    func start() async throws -> Double {
        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: false)
        guard let display = content.displays.first(where: { $0.displayID == options.displayID }) else { throw RecordingError("That display is gone.") }
        let filter = content.filter(display, own: options.ownWindows)
        let config = SCStreamConfiguration()
        config.sourceRect = options.rect
        config.width = Int(options.size.width)
        config.height = Int(options.size.height)
        // Asked for exactly the display's own rate, macOS leaves out some pictures that come a
        // moment early. So it's asked for some more, and `picture` keeps one a tick.
        config.minimumFrameInterval = CMTime(value: 2, timescale: CMTimeScale(options.fps * 3))
        config.queueDepth = 8
        config.showsCursor = options.pointer
        config.captureResolution = .best
        config.pixelFormat = kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange
        config.colorSpaceName = CGColorSpace.sRGB
        config.colorMatrix = CGDisplayStream.yCbCrMatrix_ITU_R_709_2
        config.capturesAudio = options.computerSound
        config.sampleRate = SoundMixer.rate
        config.channelCount = 2

        try prepareWriter()
        do {
            if options.microphone { try startMicrophone() }
            let stream = SCStream(filter: filter, configuration: config, delegate: self)
            try stream.addStreamOutput(self, type: .screen, sampleHandlerQueue: queue)
            if options.computerSound { try stream.addStreamOutput(self, type: .audio, sampleHandlerQueue: queue) }
            queue.sync { self.stream = stream }
            // The screen stays on, and the Mac awake, until it's over.
            awake = ProcessInfo.processInfo.beginActivity(options: [.userInitiated, .idleDisplaySleepDisabled], reason: "Recording the screen")
            try await stream.startCapture()
            return try await withCheckedThrowingContinuation { done in
                queue.async {
                    if let timeline = self.timeline { return done.resume(returning: timeline.start) }
                    self.started = done
                    self.queue.asyncAfter(deadline: .now() + 5) {
                        self.started?.resume(throwing: RecordingError("macOS sent no picture of the screen."))
                        self.started = nil
                    }
                }
            }
        } catch {
            await discard()
            throw error
        }
    }

    /// Drawer's own windows in the picture from now on. One that opened while it records isn't in
    /// it until then.
    func include(_ own: [CGWindowID]) async {
        guard let stream = queue.sync(execute: { ended ? nil : self.stream }),
              let content = try? await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: false),
              let display = content.displays.first(where: { $0.displayID == options.displayID }) else { return }
        try? await stream.updateContentFilter(content.filter(display, own: own))
    }

    private func prepareWriter() throws {
        let part = RecordingFiles.unfinished(options.url)
        try? FileManager.default.removeItem(at: part)
        let writer = try AVAssetWriter(outputURL: part, fileType: .mp4)
        writer.movieFragmentInterval = CMTime(value: 1, timescale: 1)
        // Not `shouldOptimizeForNetworkUse`: with it everything goes into a hidden file beside this one,
        // which stays empty, until the end. A crash would lose the recording.
        let video = AVAssetWriterInput(mediaType: .video, outputSettings: RecordingExport.videoSettings(options.size, fps: Double(options.fps)))
        video.expectsMediaDataInRealTime = true
        video.mediaTimeScale = 90_000
        adaptor = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: video, sourcePixelBufferAttributes: nil)
        writer.add(video)
        self.video = video
        if options.computerSound || options.microphone {
            var layout = AudioStreamBasicDescription(
                mSampleRate: Double(SoundMixer.rate), mFormatID: kAudioFormatLinearPCM, mFormatFlags: kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked,
                mBytesPerPacket: 8, mFramesPerPacket: 1, mBytesPerFrame: 8, mChannelsPerFrame: 2, mBitsPerChannel: 32, mReserved: 0)
            CMAudioFormatDescriptionCreate(allocator: nil, asbd: &layout, layoutSize: 0, layout: nil, magicCookieSize: 0, magicCookie: nil,
                                           extensions: nil, formatDescriptionOut: &soundFormat)
            let sound = AVAssetWriterInput(mediaType: .audio, outputSettings: RecordingExport.soundSettings())
            sound.expectsMediaDataInRealTime = true
            writer.add(sound)
            self.sound = sound
        }
        guard writer.startWriting() else { throw writer.error ?? RecordingError("The file can't be written.") }
        writer.startSession(atSourceTime: .zero)
        self.writer = writer
    }

    private func startMicrophone() throws {
        guard let device = AVCaptureDevice.default(for: .audio) else { throw RecordingError("There's no microphone.") }
        let session = AVCaptureSession()
        session.addInput(try AVCaptureDeviceInput(device: device))
        let output = AVCaptureAudioDataOutput()
        output.audioSettings = [
            AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: SoundMixer.rate, AVNumberOfChannelsKey: 2,
            AVLinearPCMBitDepthKey: 32, AVLinearPCMIsFloatKey: true, AVLinearPCMIsBigEndianKey: false, AVLinearPCMIsNonInterleaved: false,
        ]
        output.setSampleBufferDelegate(self, queue: queue)
        session.addOutput(output)
        session.startRunning()
        microphone = session
    }

    // MARK: - While it runs

    /// Pictures and the computer's sound.
    func stream(_ stream: SCStream, didOutputSampleBuffer sample: CMSampleBuffer, of type: SCStreamOutputType) {
        guard sample.isValid else { return }
        switch type {
        case .screen: picture(sample)
        case .audio: heard(sample, track: 0, at: sample.presentationTimeStamp.seconds)
        default: break
        }
    }

    /// The microphone's.
    func captureOutput(_ output: AVCaptureOutput, didOutput sample: CMSampleBuffer, from connection: AVCaptureConnection) {
        var time = sample.presentationTimeStamp
        if let clock = microphone?.synchronizationClock { time = CMSyncConvertTime(time, from: clock, to: CMClockGetHostTimeClock()) }
        heard(sample, track: 1, at: time.seconds)
    }

    private func picture(_ sample: CMSampleBuffer) {
        guard let all = CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]],
              let raw = all.first?[.status] as? Int, SCFrameStatus(rawValue: raw) == .complete,
              let buffer = sample.imageBuffer else { return }
        // Its numbers are sRGB, as asked, but it's labelled as video's own curve: the encoder would
        // convert it, and everything would come out lighter.
        CVBufferSetAttachment(buffer, kCVImageBufferTransferFunctionKey, RecordingExport.transferFunction as CFString, .shouldPropagate)
        CVBufferRemoveAttachment(buffer, kCVImageBufferCGColorSpaceKey)
        let time = sample.presentationTimeStamp.seconds
        if timeline == nil {
            timeline = RecordingTimeline(start: time)
            started?.resume(returning: time)
            started = nil
            startTimer()
        }
        if let stoppedAt, time > stoppedAt { return }
        latest = buffer
        guard let at = timeline?.position(at: time) else { return }
        recorded = buffer
        let exact = at * Double(options.fps)
        var tick = Int(exact.rounded())
        // Displays are a little off from 60 a second: two pictures near one tick get one each.
        if tick <= lastTick, Double(lastTick + 1) - exact < 1 { tick = lastTick + 1 }
        write(buffer, tick)
    }

    private func write(_ buffer: CVPixelBuffer, _ tick: Int) {
        guard tick > lastTick, let video, let adaptor, writer?.status == .writing else { return }
        guard video.isReadyForMoreMediaData else { report.late += 1; return }
        if adaptor.append(buffer, withPresentationTime: CMTime(value: CMTimeValue(tick), timescale: CMTimeScale(options.fps))) {
            lastTick = tick
            report.frames += 1
        }
    }

    private func heard(_ sample: CMSampleBuffer, track: Int, at time: Double) {
        guard let timeline else { return }
        // Not in the recording: before it, or during a pause.
        guard let at = timeline.position(at: time) else { return mixer.restart(track) }
        mixer.push(track, at: at * Double(SoundMixer.rate), Self.frames(sample))
    }

    /// A buffer's sound as pairs of left and right, whether they come together or apart.
    private static func frames(_ sample: CMSampleBuffer) -> [SoundMixer.Frame] {
        let count = sample.numSamples
        return (try? sample.withAudioBufferList { list, _ -> [SoundMixer.Frame] in
            guard let first = list.first?.mData?.assumingMemoryBound(to: Float.self) else { return [] }
            if list.count >= 2, let second = list[1].mData?.assumingMemoryBound(to: Float.self) {
                return (0..<count).map { SoundMixer.Frame(first[$0], second[$0]) }
            }
            let channels = Int(list[0].mNumberChannels)
            return (0..<count).map { SoundMixer.Frame(first[$0 * channels], first[$0 * channels + min(1, channels - 1)]) }
        }) ?? []
    }

    private func startTimer() {
        let timer = DispatchSource.makeTimerSource(queue: queue)
        timer.schedule(deadline: .now() + 0.1, repeating: 0.1)
        timer.setEventHandler { [weak self] in self?.tick() }
        timer.resume()
        self.timer = timer
    }

    private func tick() {
        guard let timeline, stoppedAt == nil else { return }
        if writer?.status == .failed { return end(writer?.error?.localizedDescription ?? "The file can't be written.") }
        // The screen is still. A picture that's on its way was on the screen after this.
        // Just paused, `latest` can already be what came on the screen after it.
        if let still = timeline.isPaused ? recorded : latest,
           let at = timeline.position(at: HostClock.now - 0.1), at - Double(lastTick) / Double(options.fps) > 0.25 {
            write(still, Int(at * Double(options.fps)))
        }
        // Sound is mixed a little after it was heard, so that every source's has arrived.
        writeSound(until: timeline.elapsed(at: HostClock.now - 0.25))
    }

    private func writeSound(until seconds: Double) {
        guard let sound, let soundFormat, writer?.status == .writing, sound.isReadyForMoreMediaData else { return }
        let from = mixer.taken
        let frames = mixer.take(until: Int(seconds * Double(SoundMixer.rate)))
        guard !frames.isEmpty else { return }
        let length = frames.count * MemoryLayout<SoundMixer.Frame>.stride
        var block: CMBlockBuffer?
        guard CMBlockBufferCreateWithMemoryBlock(allocator: nil, memoryBlock: nil, blockLength: length, blockAllocator: nil, customBlockSource: nil,
                                                 offsetToData: 0, dataLength: length, flags: kCMBlockBufferAssureMemoryNowFlag, blockBufferOut: &block) == noErr,
              let block else { return }
        _ = frames.withUnsafeBytes { CMBlockBufferReplaceDataBytes(with: $0.baseAddress!, blockBuffer: block, offsetIntoDestination: 0, dataLength: length) }
        var sample: CMSampleBuffer?
        CMAudioSampleBufferCreateReadyWithPacketDescriptions(
            allocator: nil, dataBuffer: block, formatDescription: soundFormat, sampleCount: frames.count,
            presentationTimeStamp: CMTime(value: CMTimeValue(from), timescale: CMTimeScale(SoundMixer.rate)), packetDescriptions: nil, sampleBufferOut: &sample)
        if let sample { sound.append(sample) }
    }

    func pause(at time: Double) { queue.async { self.timeline?.pause(at: time) } }
    func resume(at time: Double) { queue.async { self.timeline?.resume(at: time) } }

    func stream(_ stream: SCStream, didStopWithError error: Error) {
        queue.async {
            // Stopped from macOS's own menu: that's just Stop.
            let byPerson = (error as NSError).domain == SCStreamErrorDomain && (error as NSError).code == SCStreamError.Code.userStopped.rawValue
            self.end(byPerson ? nil : error.localizedDescription)
        }
    }

    private func end(_ problem: String?) {
        guard !ended, stoppedAt == nil else { return }
        ended = true
        report.problem = problem
        if let started {
            self.started = nil
            return started.resume(throwing: RecordingError(problem ?? "It was stopped."))
        }
        onEnd()
    }

    // MARK: - Ending

    /// Ends the recording at `time` and finishes the file.
    func stop(at time: Double) async throws -> Report {
        queue.sync { stoppedAt = stoppedAt ?? time }
        // What was on the screen and heard until then is still on its way.
        try? await Task.sleep(for: .milliseconds(300))
        await stopSources()
        let report: Report = await withCheckedContinuation { done in
            queue.async { done.resume(returning: self.close(at: time)) }
        }
        guard let writer else { throw RecordingError("It never started.") }
        await writer.finishWriting()
        let part = RecordingFiles.unfinished(options.url)
        guard writer.status == .completed else {
            let why = report.problem ?? writer.error?.localizedDescription ?? "the file couldn't be finished"
            // What's in it so far is kept, as after a crash.
            if (try? await RecordingFiles.rescue(part, to: options.url)) != nil {
                throw RecordingError("It stopped early (\(why)). What was recorded until then is in \(options.url.lastPathComponent)")
            }
            throw RecordingError(why)
        }
        try FileManager.default.moveItem(at: part, to: options.url)
        return report
    }

    /// The last picture lasts until the end, and so does the sound.
    private func close(at time: Double) -> Report {
        timer?.cancel()
        let ticks = max(Int(((timeline?.elapsed(at: time) ?? 0) * Double(options.fps)).rounded()), lastTick + 1, 1)
        let end = Double(ticks) / Double(options.fps)
        func whenReady(_ input: AVAssetWriterInput?) {
            var tries = 0
            while let input, !input.isReadyForMoreMediaData, writer?.status == .writing, tries < 400 { usleep(5000); tries += 1 }
        }
        whenReady(video)
        if let last = timeline?.isPaused == true ? recorded : latest { write(last, ticks - 1) }
        whenReady(sound)
        writeSound(until: end)
        latest = nil
        recorded = nil
        if writer?.status == .writing {
            video?.markAsFinished()
            sound?.markAsFinished()
            writer?.endSession(atSourceTime: CMTime(value: CMTimeValue(ticks), timescale: CMTimeScale(options.fps)))
        }
        report.seconds = end
        return report
    }

    private func stopSources() async {
        if let stream = queue.sync(execute: { stream }) { try? await stream.stopCapture() }
        microphone?.stopRunning()
        if let awake { ProcessInfo.processInfo.endActivity(awake) }
        awake = nil
    }

    /// Ends it and deletes what was recorded.
    func discard() async {
        queue.sync { stoppedAt = stoppedAt ?? 0; timer?.cancel() }
        await stopSources()
        queue.sync { if writer?.status == .writing { writer?.cancelWriting() } }
        try? FileManager.default.removeItem(at: RecordingFiles.unfinished(options.url))
    }
}
