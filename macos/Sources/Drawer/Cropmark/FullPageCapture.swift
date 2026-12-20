import AppKit

/// Full Page Capture: Cropmark scrolls the page itself instead of waiting for the user to.
/// It finds which way the wheel scrolls, goes to the top, then scrolls down a step at a time,
/// waits for the page to settle after each step (browsers animate the scroll), and stitches
/// what came into view. It stops when scrolling no longer moves anything (the bottom), at the
/// height limit, or when the user presses Done or Cancel.
///
/// The loop talks to the page through `ScrollablePage`, so `--debug-fullpage` can run it on a
/// simulated page. A port of the Windows app's `scrolling/auto.rs`.
@MainActor
protocol ScrollablePage: AnyObject {
    /// The area as it looks now.
    func frame() async throws -> CGImage
    /// Scrolls by `amount` points: positive toward the end of the page, negative toward the top.
    /// (Which way is which is checked first, so a page that turns it around still works.)
    func scroll(_ amount: Int)
}

enum FullPageProgress {
    /// Going to the top of the page.
    case rewinding
    /// A stitching step, as in a manual scrolling capture.
    case step(ScrollStitcher.Outcome, height: Int)
    case problem(String)
    /// The bottom (or the height limit) was reached.
    case finished
}

@MainActor
enum FullPageCapture {
    /// How long to wait between looks while the page settles.
    static let poll: Duration = .milliseconds(60)
    /// Looks in a row without movement that count as settled.
    private static let stillLooks = 3
    /// Give up waiting for a step to settle after this many looks (an animation that never ends).
    private static let maxLooks = 30
    /// Steps up while going to the top, at most.
    private static let maxUpSteps = 60
    /// Steps in a row that move nothing before the page counts as finished. The second try
    /// waits longer, for pages that load more rows when you reach the bottom.
    private static let stuckSteps = 2
    private static let lazyWait: Duration = .milliseconds(700)
    private static let minAmount = 4

    /// Runs a full-page capture into `stitcher` until the page ends or `isStopped` says so.
    /// Returns true if it ran to the end (rather than being stopped).
    @discardableResult
    static func run(page: ScrollablePage, stitcher: ScrollStitcher, isStopped: () -> Bool,
                    report: (FullPageProgress) -> Void, wait: (Duration) async -> Void) async -> Bool {
        report(.rewinding)
        guard var last = await look(page, report) else { return false }
        let frameH = last.height
        // Points scrolled per step; adapted once a step shows how far a point moves the page.
        var amount = max(frameH / 8, minAmount)

        // Which way does a positive amount go? Scroll a little and see which way the content moved.
        var sign = 1
        page.scroll(amount)
        let probe = await settle(page, from: last, wait: wait)
        if let direction = direction(from: last, to: probe) {
            if direction < 0 { sign = -1 }
        } else {
            // Nothing moved: maybe already at the bottom. Try the other way.
            page.scroll(-amount)
            let back = await settle(page, from: probe, wait: wait)
            if let direction = direction(from: probe, to: back) {
                if direction > 0 { sign = -1 }
            }
            // Neither way moves: the page fits, so the first look is the whole page.
        }
        last = await settle(page, from: probe, wait: wait)

        // Go to the top: scroll up until it stops moving.
        for _ in 0..<maxUpSteps {
            if isStopped() { return false }
            page.scroll(-sign * frameH * 3)
            let frame = await settle(page, from: last, wait: wait)
            let moved = !same(frame, last)
            last = frame
            if !moved { break }
        }

        // Start from the top frame.
        let started = await stitcher.add(SendableImage(cgImage: last))
        report(.step(started, height: await stitcher.height))
        var stuck = 0
        while !isStopped() {
            page.scroll(sign * amount)
            let before = await stitcher.height
            var lost = false, full = false, still = 0
            looks: for _ in 0..<maxLooks {
                await wait(poll)
                if isStopped() { return false }
                guard let frame = await look(page, report) else { continue }
                let outcome = await stitcher.add(SendableImage(cgImage: frame))
                switch outcome {
                case .added:
                    still = 0
                    report(.step(outcome, height: await stitcher.height))
                case .lostTrack:
                    lost = true
                    break looks
                case .full:
                    full = true
                    break looks
                case .unchanged, .started:
                    still += 1
                    if still >= stillLooks, same(frame, last) { break looks }
                }
                last = frame
            }
            if full {
                report(.step(.full, height: await stitcher.height))
                break
            }
            if lost {
                // That step went past the last kept frame: go back and take smaller steps.
                report(.step(.lostTrack, height: await stitcher.height))
                page.scroll(-sign * amount)
                last = await settle(page, from: last, wait: wait)
                if amount <= minAmount { break } // even the smallest step jumps too far
                amount = max(amount / 2, minAmount)
                continue
            }
            let moved = await stitcher.height - before
            if moved == 0 {
                stuck += 1
                if stuck >= stuckSteps { break }
                await wait(lazyWait)
                continue
            }
            stuck = 0
            amount = nextAmount(amount, moved: moved, frameHeight: frameH)
        }
        report(.finished)
        return true
    }

    /// The amount for the next step, so a step moves about half the area: far enough to be
    /// quick, short enough that the frames always overlap.
    static func nextAmount(_ amount: Int, moved: Int, frameHeight: Int) -> Int {
        let perPoint = max(Double(moved) / Double(max(amount, 1)), 0.05)
        let want = Int((Double(frameHeight) * 0.5 / perPoint).rounded(.down))
        return min(max(want, minAmount), frameHeight * 20)
    }

    private static func look(_ page: ScrollablePage, _ report: (FullPageProgress) -> Void) async -> CGImage? {
        do {
            return try await page.frame()
        } catch {
            report(.problem("Capture failed: \(error.localizedDescription)"))
            return nil
        }
    }

    /// Waits until the page stops moving; the last frame seen.
    private static func settle(_ page: ScrollablePage, from: CGImage, wait: (Duration) async -> Void) async -> CGImage {
        var last = from
        var still = 0
        for _ in 0..<maxLooks {
            await wait(poll)
            guard let frame = try? await page.frame() else { continue }
            if same(frame, last) {
                still += 1
                if still >= stillLooks { break }
            } else {
                still = 0
                last = frame
            }
        }
        return last
    }

    /// Whether two looks show the same thing, ignoring a blinking cursor or a tiny animation.
    static func same(_ a: CGImage, _ b: CGImage) -> Bool {
        guard a.width == b.width, a.height == b.height,
              let fa = ScrollStitcher.rowFingerprints(a), let fb = ScrollStitcher.rowFingerprints(b)
        else { return false }
        var total = 0
        for i in fa.indices { total += abs(Int(fa[i]) - Int(fb[i])) }
        // Average difference per gray value, out of 255.
        return Double(total) / Double(max(fa.count, 1)) < 0.5
    }

    /// +1 if the content moved up between the looks (the page scrolled toward its end),
    /// -1 if it moved down, nil if neither can be told.
    static func direction(from a: CGImage, to b: CGImage) -> Int? {
        guard a.width == b.width, a.height == b.height,
              let fa = ScrollStitcher.rowFingerprints(a), let fb = ScrollStitcher.rowFingerprints(b)
        else { return nil }
        if let down = ScrollStitcher.bestShift(previous: fa, next: fb, height: a.height), down > 0 { return 1 }
        if let up = ScrollStitcher.bestShift(previous: fb, next: fa, height: a.height), up > 0 { return -1 }
        return nil
    }
}

/// The real page: the screen inside the capture area, scrolled with wheel events at its centre.
/// Posting the events needs Accessibility permission (`FullPageCapture.ensurePermission`).
@MainActor
final class ScreenPage: ScrollablePage {
    private let capturer: RegionCapturer
    /// The centre of the area, global top-left points (Core Graphics event coordinates).
    private let center: CGPoint
    /// Where the pointer was, to put it back afterwards.
    private let pointer: CGPoint

    init(capturer: RegionCapturer, displayID: CGDirectDisplayID, rect: CGRect) {
        self.capturer = capturer
        let display = CGDisplayBounds(displayID)
        center = CGPoint(x: display.minX + rect.midX, y: display.minY + rect.midY)
        pointer = CGEvent(source: nil)?.location ?? center
    }

    func frame() async throws -> CGImage {
        try await capturer.capture().cgImage
    }

    func scroll(_ amount: Int) {
        // The event goes to the window under the pointer, so keep the pointer on the area.
        CGWarpMouseCursorPosition(center)
        // A positive wheel value scrolls toward the top, as a wheel turned up does.
        guard let event = CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1,
                                  wheel1: Int32(clamping: -amount), wheel2: 0, wheel3: 0)
        else { return }
        event.location = center
        event.post(tap: .cghidEventTap)
    }

    func restorePointer() {
        CGWarpMouseCursorPosition(pointer)
    }
}

extension FullPageCapture {
    /// Scrolling another app's page means posting events, which macOS allows only with
    /// Accessibility permission. Asks for it the first time; after that, explains where to turn it on.
    static func ensurePermission() -> Bool {
        if CGPreflightPostEventAccess() { return true }
        // Ask every time (see ClipmarkController.askForPostEventAccess): the first time macOS
        // prompts; later it only puts this build in the list in System Settings.
        let askedKey = "askedForPostEventAccess"
        let firstTime = !UserDefaults.standard.bool(forKey: askedKey)
        UserDefaults.standard.set(true, forKey: askedKey)
        if CGRequestPostEventAccess() { return true }
        if firstTime { return false }
        NSApp.activate()
        let alert = NSAlert()
        alert.messageText = "Accessibility permission needed"
        alert.informativeText = """
            Full page capture scrolls the page for you, which needs Accessibility permission.

            Turn on Drawer in System Settings → Privacy & Security → Accessibility, then try again.
            """
        alert.addButton(withTitle: "Open System Settings")
        alert.addButton(withTitle: "Cancel")
        if alert.runModal() == .alertFirstButtonReturn,
           let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility") {
            NSWorkspace.shared.open(url)
        }
        return false
    }
}

/// A tall image seen through a window, for `--debug-fullpage`. Like a browser, a scroll takes a
/// few looks to finish (it moves a third of the way each look) unless `instant`.
@MainActor
final class SimulatedPage: ScrollablePage {
    private(set) var image: CGImage
    private let view: Int
    private let perPoint: Double
    private let inverted: Bool
    private let instant: Bool
    private var lazyRows: Int?
    private let source: CGImage
    private var top: Double
    private var target: Int
    private(set) var looks = 0

    /// Shows the top `total` rows of `source` (more appear when the bottom is reached if `lazyRows`).
    init(source: CGImage, total: Int, view: Int, perPoint: Double, start: Int, inverted: Bool, instant: Bool, lazyRows: Int?) {
        self.source = source
        image = source.cropping(to: CGRect(x: 0, y: 0, width: source.width, height: total)) ?? source
        self.view = view
        self.perPoint = perPoint
        self.inverted = inverted
        self.instant = instant
        self.lazyRows = lazyRows
        top = Double(start)
        target = start
    }

    private var maxTop: Int { image.height - view }

    func frame() async throws -> CGImage {
        looks += 1
        let gap = Double(target) - top
        top = instant || abs(gap) < 3 ? Double(target) : top + gap / 3
        let y = Int(top.rounded())
        guard let frame = image.cropping(to: CGRect(x: 0, y: y, width: image.width, height: view)) else {
            throw CocoaError(.featureUnsupported)
        }
        return frame
    }

    func scroll(_ amount: Int) {
        let rows = Int((Double(inverted ? -amount : amount) * perPoint).rounded())
        target = min(max(target + rows, 0), maxTop)
        if target == maxTop, let more = lazyRows {
            lazyRows = nil
            let total = min(image.height + more, source.height)
            image = source.cropping(to: CGRect(x: 0, y: 0, width: source.width, height: total)) ?? image
        }
    }
}
