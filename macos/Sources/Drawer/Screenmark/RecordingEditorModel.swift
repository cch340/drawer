@preconcurrency import AVFoundation
import Combine
import SwiftUI

/// What the editor has open: the recording, the choices made, and the player that shows them.
/// The recording itself is never changed. Times are milliseconds into it.
@MainActor
final class RecordingEditorModel: ObservableObject {
    enum Kind: Equatable { case video, gif }

    /// What the pointer holds on the timeline.
    enum Hold: Equatable {
        case start, end, play
        /// A zoom, and how far into it it was taken.
        case zoom(Int, Double)
        case zoomStart(Int), zoomEnd(Int)
    }

    /// How big the GIF would be.
    enum Guess: Equatable { case working, bytes(Int), unknown }

    /// Never cut to less than this, and no zoom shorter than that.
    static let shortest = 200.0, shortestZoom = 500.0
    /// The preview is drawn no bigger than this.
    private static let previewSide = 1280.0

    let url: URL
    let size: CGSize
    let length: Double
    let track: RecordingTrack?
    let player: AVPlayer
    private let asset: AVURLAsset
    private let picture: RecordingExport.Picture

    @Published var look: RecordingLook { didSet { if look != oldValue { lookChanged() } } }
    @Published private(set) var start = 0.0
    @Published private(set) var end: Double
    /// The chosen zoom.
    @Published var zoom: Int?
    @Published var kind = Kind.video { didSet { guessLater() } }
    @Published var gif = RecordingExport.GifSize() { didSet { guessLater() } }
    @Published private(set) var position = 0.0
    @Published private(set) var playing = false
    @Published private(set) var guess = Guess.working
    /// How far a save is; nil when none is going on.
    @Published private(set) var exported: Double?

    var onExported: (FinishedRecording) -> Void = { _ in }

    private var export: RecordingExport.Progress?
    private var guessing: (task: Task<Void, Never>, progress: RecordingExport.Progress)?
    private var redraw: Task<Void, Never>?
    private var watcher: Any?
    private var status: AnyCancellable?
    private var hold: Hold?
    private var seeking = false
    private var wanted: Double?

    init(url: URL) async throws {
        self.url = url
        asset = AVURLAsset(url: url, options: [AVURLAssetPreferPreciseDurationAndTimingKey: true])
        guard let video = try await asset.loadTracks(withMediaType: .video).first else { throw RecordingError("There's no picture in it.") }
        let picture = try await RecordingExport.Picture(asset, video), size = picture.size
        self.picture = picture
        self.size = size
        length = picture.length.seconds * 1000
        guard length >= Self.shortest else { throw RecordingError("It's too short.") }
        // One that belongs to another video would put the pointer in the wrong places.
        let found = RecordingTrack.load(beside: url)
        track = found.flatMap { CGSize(width: $0.width, height: $0.height) == size ? $0 : nil }
        var look = RecordingLook()
        if let track {
            look.zooms = RecordingZoom.automatic(track.clicks, length: length)
            look.background = 0
        }
        self.look = look
        end = length
        player = AVPlayer(playerItem: AVPlayerItem(asset: asset))
        player.actionAtItemEnd = .pause
        showLook()
        watcher = player.addPeriodicTimeObserver(forInterval: CMTime(value: 1, timescale: 30), queue: .main) { [weak self] time in
            MainActor.assumeIsolated {
                guard let self, self.playing, !self.seeking else { return }
                self.position = min(max(time.seconds * 1000, self.start), self.end)
            }
        }
        status = player.publisher(for: \.timeControlStatus).receive(on: DispatchQueue.main).sink { [weak self] status in
            MainActor.assumeIsolated {
                guard let self else { return }
                let now = status != .paused
                if self.playing, !now, self.player.currentTime().seconds * 1000 >= self.end - 60 { self.position = self.end }
                self.playing = now
            }
        }
    }

    /// Ends everything it's doing. The window is closing.
    func close() {
        export?.cancel()
        guessing?.progress.cancel()
        guessing?.task.cancel()
        redraw?.cancel()
        player.pause()
        if let watcher { player.removeTimeObserver(watcher) }
        watcher = nil
        player.replaceCurrentItem(with: nil)
    }

    // MARK: - Playing

    private func time(_ ms: Double) -> CMTime { CMTime(seconds: ms / 1000, preferredTimescale: 90_000) }

    func togglePlay() {
        guard exported == nil else { return }
        if playing { return player.pause() }
        if position >= end - 30 || position < start { seek(start) }
        player.currentItem?.forwardPlaybackEndTime = time(end)
        player.play()
    }

    /// Shows the moment `ms`. While one is on its way only the latest asked for comes after it.
    func seek(_ ms: Double) {
        position = min(max(ms, 0), length)
        wanted = position
        guard !seeking else { return }
        goToWanted()
    }

    private func goToWanted() {
        guard let to = wanted else { return seeking = false }
        wanted = nil
        seeking = true
        // The very end has no picture.
        player.seek(to: time(min(to, length - 1)), toleranceBefore: .zero, toleranceAfter: .zero) { [weak self] _ in
            Task { @MainActor in self?.goToWanted() }
        }
    }

    private func lookChanged() {
        guessLater()
        // A slider sends many changes: the preview follows as fast as it can, not one by one.
        guard redraw == nil else { return }
        redraw = Task {
            try? await Task.sleep(for: .milliseconds(40))
            redraw = nil
            if !Task.isCancelled { showLook() }
        }
    }

    private func showLook() {
        let scene = RecordingScene(look, track: track, recording: size, length: length, side: Self.previewSide, accent: Brand.accentColor.cgColor)
        player.currentItem?.videoComposition = scene.composition(for: asset, picture)
        if !playing { seek(position) } // a paused player draws again only when it's asked
    }

    // MARK: - The timeline

    var isCut: Bool { start > 0 || end < length }

    func undoCut() {
        (start, end) = (0, length)
        guessLater()
    }

    func addZoom() {
        let from = max(min(position, length - 1000), 0)
        look.zooms.append(RecordingZoom(from: from, to: min(position + 3000, length), scale: RecordingZoom.automaticScale))
        zoom = look.zooms.count - 1
    }

    func removeZoom() {
        guard let i = zoom, look.zooms.indices.contains(i) else { return }
        zoom = nil
        look.zooms.remove(at: i)
    }

    func take(_ hold: Hold) {
        self.hold = hold
        switch hold {
        case .zoom(let i, _), .zoomStart(let i), .zoomEnd(let i): zoom = i
        default: zoom = nil
        }
        if playing { player.pause() }
    }

    func letGo() {
        hold = nil
        guessLater()
    }

    /// The pointer is at `ms` with what it holds.
    func drag(to ms: Double) {
        guard let hold else { return }
        switch hold {
        case .start:
            start = min(max(ms, 0), end - Self.shortest)
            seek(start)
        case .end:
            end = max(min(ms, length), start + Self.shortest)
            seek(end)
        case .play: seek(ms)
        case .zoom(let i, let into):
            guard look.zooms.indices.contains(i) else { return }
            var z = look.zooms[i]
            let long = z.to - z.from
            z.from = min(max(ms - into, 0), max(length - long, 0))
            z.to = z.from + long
            look.zooms[i] = z
        case .zoomStart(let i):
            if look.zooms.indices.contains(i) { look.zooms[i].from = max(min(ms, look.zooms[i].to - Self.shortestZoom), 0) }
        case .zoomEnd(let i):
            if look.zooms.indices.contains(i) { look.zooms[i].to = min(max(ms, look.zooms[i].from + Self.shortestZoom), length) }
        }
    }

    // MARK: - Saving

    private var job: RecordingExport.Job {
        .init(from: url, start: start, end: end, look: look, track: track, accent: Brand.accentColor.cgColor)
    }

    func save() {
        guard exported == nil else { return }
        player.pause()
        guessing?.progress.cancel()
        let progress = RecordingExport.Progress(), job = job, kind = kind, size = gif
        export = progress
        exported = 0
        let watch = Task {
            while !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(100))
                if exported != nil, !Task.isCancelled { exported = progress.part }
            }
        }
        Task {
            defer {
                watch.cancel()
                export = nil
                exported = nil
                guessLater()
            }
            do {
                let to = try await RecordingFiles.make(beside: job.from, "edited", kind == .gif ? "gif" : "mp4") { to in
                    if kind == .gif {
                        try await RecordingExport.gif(job, size, to: to, progress: progress)
                    } else {
                        try await RecordingExport.video(job, to: to, progress: progress)
                    }
                }
                onExported(try await RecordingFiles.describe(to, edited: true))
            } catch {
                guard !progress.isCancelled else { return }
                Toast.show("Couldn't save it", detail: error.localizedDescription, symbol: "exclamationmark.triangle.fill", duration: 5)
            }
        }
    }

    func cancelSave() { export?.cancel() }

    /// Works out how big the GIF would be once the choices have been still for a moment.
    private func guessLater() {
        guessing?.progress.cancel()
        guessing?.task.cancel()
        guessing = nil
        guard kind == .gif, exported == nil else { return }
        guess = .working
        let progress = RecordingExport.Progress()
        let task = Task {
            try? await Task.sleep(for: .milliseconds(500))
            guard !Task.isCancelled, hold == nil else { return }
            let answer = try? await RecordingExport.estimate(job, gif, progress: progress)
            guard !Task.isCancelled else { return }
            guess = answer.map { .bytes($0) } ?? .unknown
        }
        guessing = (task, progress)
    }
}
