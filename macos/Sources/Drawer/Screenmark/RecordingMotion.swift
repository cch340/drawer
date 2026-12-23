import Foundation

/// A stretch that's zoomed in, in milliseconds.
struct RecordingZoom: Equatable, Sendable {
    var from, to: Double
    var scale: Double

    static let automaticScale = 1.8
    /// A zoom starts this long before its first click and stays this long after its last.
    private static let before = 700.0, after = 1700.0
    /// Clicks closer than this share a zoom.
    private static let shared = 3000.0

    /// Zooms for a recording: around its clicks.
    static func automatic(_ clicks: [RecordingTrack.Click], length: Double) -> [RecordingZoom] {
        var zooms: [RecordingZoom] = []
        for click in clicks {
            let from = max(click.time - before, 0), to = min(max(click.time, click.up) + after, length)
            if let last = zooms.last, from - last.to < shared - before {
                zooms[zooms.count - 1].to = max(to, last.to)
            } else if to > from {
                zooms.append(RecordingZoom(from: from, to: to, scale: automaticScale))
            }
        }
        return zooms
    }
}

/// How a polished recording moves: the pointer's smoothed path, and the zooming in and out. All
/// of it is worked out before anything is drawn, so a moment looks the same however it's reached.
struct RecordingMotion: Sendable {
    /// The part of the video that's shown at a moment: its middle, and how much bigger it is.
    struct View: Equatable, Sendable { var x, y, scale: Double }
    /// The pointer at a moment. `shape`: its number in the track.
    struct Pointer: Equatable, Sendable { var x, y: Double; var shape: Int }
    private typealias Point = SIMD2<Double>

    /// Steps a second that paths are worked out at.
    private static let rate = 60.0
    /// How long zooming in or out takes, in milliseconds.
    private static let ease = 650.0

    private let size: Point
    private var pointer: [Point] = []
    private var shapes: [(time: Double, shape: Int)] = []
    private var views: [View] = []

    init(track: RecordingTrack?, size: CGSize, length: Double, zooms: [RecordingZoom], smooth: Bool) {
        let size = Point(size.width, size.height)
        self.size = size
        let steps = Int((length / 1000 * Self.rate).rounded(.up)) + 1
        func time(_ i: Int) -> Double { Double(i) * 1000 / Self.rate }

        var raw: [Point] = []
        if let track, !track.moves.isEmpty {
            var next = 0
            for i in 0..<steps {
                while next < track.moves.count, track.moves[next].time <= time(i) { next += 1 }
                raw.append(Self.place(track.moves, next, time(i)))
            }
        }
        pointer = smooth ? Self.averaged(raw, 7) : raw
        if smooth, let clicks = track?.clicks, !clicks.isEmpty {
            // A click has to be on the thing that was clicked.
            for i in pointer.indices {
                let t = time(i)
                let near = clicks.reduce(Double.infinity) { min($0, t < $1.time ? $1.time - t : max(t - $1.up, 0)) }
                pointer[i] += (raw[i] - pointer[i]) * (1 - Self.smoothstep(near / 150))
            }
        }
        // The camera follows the pointer from well behind and ahead, so it glides.
        let followed = Self.averaged(Self.averaged(raw, 30), 30)
        views = (0..<steps).map { i in
            let scale = Self.scale(zooms, time(i))
            let at = i < followed.count ? followed[i] : size / 2
            let half = size / scale / 2
            // Never past the video's edges, which also brings it to the middle at 1.
            return View(x: min(max(at.x, half.x), size.x - half.x), y: min(max(at.y, half.y), size.y - half.y), scale: scale)
        }
        shapes = track?.moves.map { ($0.time, $0.shape) } ?? []
    }

    static func smoothstep(_ t: Double) -> Double {
        let t = min(max(t, 0), 1)
        return t * t * (3 - 2 * t)
    }

    /// How much bigger it is at `t`.
    private static func scale(_ zooms: [RecordingZoom], _ t: Double) -> Double {
        zooms.reduce(1.0) { most, z in
            let ease = max(min(Self.ease, (z.to - z.from) / 2), 1)
            let inside = min(smoothstep((t - z.from) / ease), smoothstep((z.to - t) / ease))
            return max(most, 1 + (z.scale - 1) * inside)
        }
    }

    /// Where the pointer really was. `after`: the first move later than `t`.
    private static func place(_ moves: [RecordingTrack.Move], _ after: Int, _ t: Double) -> Point {
        let a = moves[max(after - 1, 0)], b = moves[min(after, moves.count - 1)]
        let f = b.time > a.time ? min(max((t - a.time) / (b.time - a.time), 0), 1) : 0
        let from = Point(a.x, a.y), to = Point(b.x, b.y)
        return from + (to - from) * f
    }

    /// `path` averaged over `reach` steps each way, nearer ones counting more. It lags neither way.
    private static func averaged(_ path: [Point], _ reach: Int) -> [Point] {
        path.indices.map { i in
            var sum = Point.zero, all = 0.0
            for k in -reach...reach {
                let weight = Double(reach + 1 - abs(k))
                sum += path[min(max(i + k, 0), path.count - 1)] * weight
                all += weight
            }
            return sum / all
        }
    }

    private static func step(_ t: Double, _ count: Int) -> (Int, Int, Double) {
        let at = min(max(t / 1000 * rate, 0), Double(count - 1))
        let i = Int(at)
        return (i, min(i + 1, count - 1), at - Double(i))
    }

    func view(at t: Double) -> View {
        let (i, j, f) = Self.step(t, views.count)
        let a = views[i], b = views[j]
        return View(x: a.x + (b.x - a.x) * f, y: a.y + (b.y - a.y) * f, scale: a.scale + (b.scale - a.scale) * f)
    }

    func pointer(at t: Double) -> Pointer? {
        guard !pointer.isEmpty else { return nil }
        // The last shape noted by then.
        var low = 0, high = shapes.count
        while low < high {
            let mid = (low + high) / 2
            if shapes[mid].time <= t { low = mid + 1 } else { high = mid }
        }
        guard low > 0, shapes[low - 1].shape >= 0 else { return nil }
        let (i, j, f) = Self.step(t, pointer.count)
        let p = pointer[i] + (pointer[j] - pointer[i]) * f
        return Pointer(x: p.x, y: p.y, shape: shapes[low - 1].shape)
    }
}
