import CoreMedia

/// Times come from the Mac's host clock, in seconds: ScreenCaptureKit, the microphone and
/// `NSEvent.timestamp` all use it.
enum HostClock {
    static var now: Double { CMClockGetTime(CMClockGetHostTimeClock()).seconds }
}

/// Where a moment falls in a recording that may have been paused.
struct RecordingTimeline: Sendable {
    let start: Double
    /// Finished pauses.
    private var pauses: [ClosedRange<Double>] = []
    private var pausedAt: Double?

    init(start: Double) { self.start = start }

    var isPaused: Bool { pausedAt != nil }

    mutating func pause(at time: Double) {
        if pausedAt == nil { pausedAt = max(time, start) }
    }

    mutating func resume(at time: Double) {
        guard let from = pausedAt else { return }
        pauses.append(from...max(time, from))
        pausedAt = nil
    }

    /// Seconds into the recording, or nil for a moment that isn't in it.
    func position(at time: Double) -> Double? {
        if time < start { return nil }
        if let pausedAt, time >= pausedAt { return nil }
        if pauses.contains(where: { $0.lowerBound <= time && time < $0.upperBound }) { return nil }
        return elapsed(at: time)
    }

    /// How long the recording was by then: it stands still during a pause.
    func elapsed(at time: Double) -> Double {
        let end = min(time, pausedAt ?? time)
        let paused = pauses.reduce(0.0) { $0 + max(0, min($1.upperBound, end) - min($1.lowerBound, end)) }
        return max(0, end - start - paused)
    }
}
