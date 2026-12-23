import Foundation

/// Puts the computer's sound and the microphone on the recording's own timeline and mixes them.
///
/// A sound device's "48,000 a second" is by its own crystal, a little off from the Mac's clock:
/// enough to be a tenth of a second out after half an hour. Each packet's timestamp shows the
/// difference, and packets are made one frame longer or shorter until it's gone, which can't be
/// heard. (The same rules as `mixer.rs` on Windows.)
struct SoundMixer {
    static let rate = 48_000
    /// Left and right.
    typealias Frame = SIMD2<Float>

    /// Further off than this (50 ms) isn't drift but a gap, or sound that came too late.
    private static let gap = Double(rate) * 0.05
    /// How far off (1 ms) before a packet is stretched.
    private static let tolerance = Double(rate) * 0.001

    private struct Track {
        /// What's not been taken yet. Its first frame is the mixer's `taken`.
        var waiting: [Frame] = []
        /// The next packet doesn't follow on from the last: place it by its timestamp.
        var fresh = true
        /// How late the packets are against what's been written, averaged.
        var drift = 0.0
    }

    private var tracks: [Track]
    /// Frames of the recording taken so far.
    private(set) var taken = 0

    init(tracks: Int) { self.tracks = Array(repeating: Track(), count: tracks) }

    /// The next packet of this source is placed by its time, whatever came before (after a pause).
    mutating func restart(_ track: Int) { tracks[track].fresh = true }

    /// Adds a packet that was heard `at` (in frames from the start of the recording).
    mutating func push(_ index: Int, at: Double, _ packet: [Frame]) {
        let off = at - Double(taken + tracks[index].waiting.count)
        if tracks[index].fresh || abs(off) > Self.gap {
            tracks[index].fresh = false
            tracks[index].drift = 0
            let whole = Int(off.rounded())
            if whole >= 0 {
                tracks[index].waiting.append(contentsOf: repeatElement(.zero, count: whole))
                tracks[index].waiting.append(contentsOf: packet)
            } else {
                tracks[index].waiting.append(contentsOf: packet.dropFirst(-whole))
            }
            return
        }
        tracks[index].drift += (off - tracks[index].drift) * 0.05
        let drift = tracks[index].drift
        let change = drift > Self.tolerance ? 1 : drift < -Self.tolerance ? -1 : 0
        guard change != 0, packet.count >= 32 else {
            tracks[index].waiting.append(contentsOf: packet)
            return
        }
        tracks[index].drift -= Double(change)
        let count = packet.count + change
        let step = Double(packet.count - 1) / Double(count - 1)
        for i in 0..<count {
            let x = Double(i) * step
            let a = min(Int(x), packet.count - 1), b = min(a + 1, packet.count - 1)
            let part = Float(x - Double(a))
            tracks[index].waiting.append(packet[a] + (packet[b] - packet[a]) * part)
        }
    }

    /// Everything up to `until` (frames from the start), mixed, with silence where a source had
    /// nothing. Sound for this stretch that comes later is left out.
    mutating func take(until: Int) -> [Frame] {
        let count = max(until - taken, 0)
        var mixed = [Frame](repeating: .zero, count: count)
        for t in tracks.indices {
            let have = min(tracks[t].waiting.count, count)
            for i in 0..<have { mixed[i] += tracks[t].waiting[i] }
            tracks[t].waiting.removeFirst(have)
            if have < count { tracks[t].fresh = true }
        }
        taken += count
        let one = Frame(repeating: 1)
        return mixed.map { $0.clamped(lowerBound: -one, upperBound: one) }
    }
}

extension SoundMixer {
    /// How many frames of the first source wait to be taken.
    var waitingForTesting: Int { tracks.first?.waiting.count ?? 0 }
}
