import AppKit
@preconcurrency import AVFoundation

/// Mouse clicks and shortcuts in every app, while a recording runs. In Drawer itself, only those
/// in windows the recording shows (`CaptureVisibility`), so not clicks on the bar. Mouse clicks need no permission; shortcuts need Accessibility.
@MainActor
final class InputWatcher {
    enum Seen {
        /// Global points from the main display's top left. Times are `HostClock`'s.
        case down(CGPoint, Double), up(Double)
        case keys(Shortcut, Double)
    }

    private var monitors: [Any] = []

    init(mouse: Bool, keys: Bool, _ seen: @escaping @MainActor (Seen) -> Void) {
        if mouse {
            let kinds: NSEvent.EventTypeMask = [.leftMouseDown, .rightMouseDown, .otherMouseDown, .leftMouseUp, .rightMouseUp, .otherMouseUp]
            watch(kinds) { event in
                let down = [.leftMouseDown, .rightMouseDown, .otherMouseDown].contains(event.type)
                let at = event.cgEvent?.location, time = event.timestamp
                MainActor.assumeIsolated { seen(down ? .down(at ?? Self.pointer, time) : .up(time)) }
            }
        }
        if keys {
            watch(.keyDown) { event in
                guard let shortcut = Self.shortcut(event) else { return }
                let time = event.timestamp
                MainActor.assumeIsolated { seen(.keys(shortcut, time)) }
            }
        }
    }

    /// A global monitor gets what goes to other apps, a local one what goes to Drawer.
    private func watch(_ kinds: NSEvent.EventTypeMask, _ handle: @escaping (NSEvent) -> Void) {
        let others = NSEvent.addGlobalMonitorForEvents(matching: kinds, handler: handle)
        let own = NSEvent.addLocalMonitorForEvents(matching: kinds) { event in
            if MainActor.assumeIsolated({ event.window.map(CaptureVisibility.shows) ?? false }) { handle(event) }
            return event
        }
        monitors += [others, own].compactMap { $0 }
    }

    func stop() {
        monitors.forEach(NSEvent.removeMonitor)
        monitors = []
    }

    static var pointer: CGPoint { CGEvent(source: nil)?.location ?? .zero }

    /// The shortcut a key press is, or nil when it's typing: only keys pressed with ⌘ or ⌃, and
    /// function keys, are ever shown or kept. (⌥ types characters.)
    nonisolated static func shortcut(_ event: NSEvent) -> Shortcut? {
        // Drawer's own ⌘V, when it pastes for the person.
        if event.cgEvent?.getIntegerValueField(.eventSourceUserData) == ClipmarkController.ownEventMark { return nil }
        guard !event.isARepeat, let shortcut = Shortcut(event: event) else { return nil }
        let held = event.modifierFlags.intersection([.command, .control])
        return !held.isEmpty || !shortcut.menuModifiers.contains(.option) ? shortcut : nil
    }
}

/// Notes what the pointer does while a recording that's to be polished is made.
@MainActor
final class PointerTracker {
    private(set) var track: RecordingTrack
    private var timeline: RecordingTimeline
    /// What's recorded, in global points, and the video's pixels for each.
    private let area: CGRect
    private let perPoint: Double
    private var down = false
    private var timer: Timer?
    private var watcher: InputWatcher?
    private var shape = -1
    private var looks: [Int: Int] = [:]
    private var ticks = 0

    init(area: CGRect, size: CGSize, start: Double) {
        self.area = area
        perPoint = size.width / area.width
        timeline = RecordingTimeline(start: start)
        track = RecordingTrack(width: Int(size.width), height: Int(size.height), scale: perPoint)
    }

    /// `keys`: note the shortcuts pressed too, but for Screenmark's own.
    func watch(keys: Bool, leavingOut own: [Shortcut]) {
        watcher = InputWatcher(mouse: true, keys: keys) { [weak self] seen in
            switch seen {
            case .down(let at, let time): self?.pressed(at, time)
            case .up(let time): self?.released(time)
            case .keys(let keys, let time): if !own.contains(keys) { self?.typed(keys.display, time) }
            }
        }
        let timer = Timer(timeInterval: 1.0 / 60, repeats: true) { [weak self] _ in MainActor.assumeIsolated { self?.look() } }
        RunLoop.main.add(timer, forMode: .common)
        self.timer = timer
        look()
    }

    private func look() {
        if ticks % 4 == 0 { shape = currentShape() ?? shape }
        ticks += 1
        moved(InputWatcher.pointer, HostClock.now, shape: shape)
    }

    private func place(_ p: CGPoint) -> CGPoint { CGPoint(x: (p.x - area.minX) * perPoint, y: (p.y - area.minY) * perPoint) }
    private func milliseconds(_ time: Double) -> Double? { timeline.position(at: time).map { $0 * 1000 } }

    func moved(_ p: CGPoint, _ time: Double, shape: Int) {
        guard let t = milliseconds(time) else { return }
        let at = place(p)
        track.moved(.init(time: t, x: at.x, y: at.y, shape: shape))
    }

    func pressed(_ p: CGPoint, _ time: Double) {
        guard area.contains(p), let t = milliseconds(time) else { return }
        let at = place(p)
        track.clicks.append(.init(time: t, x: at.x, y: at.y, up: t))
        down = true
    }

    func released(_ time: Double) {
        guard down else { return }
        down = false
        if let t = milliseconds(time), let last = track.clicks.indices.last { track.clicks[last].up = max(t, track.clicks[last].time) }
    }

    func typed(_ keys: String, _ time: Double) {
        if let t = milliseconds(time) { track.keys.append(.init(time: t, keys: keys)) }
    }

    func pause(at time: Double) { timeline.pause(at: time) }
    func resume(at time: Double) { timeline.resume(at: time) }

    func finish() -> RecordingTrack {
        timer?.invalidate()
        watcher?.stop()
        return track
    }

    /// The number of the pointer's picture as it is now, noting it when it's new.
    private func currentShape() -> Int? {
        guard let cursor = NSCursor.currentSystem else { return nil }
        let size = cursor.image.size
        guard size.width > 0, size.height > 0 else { return nil }
        var hash = Hasher()
        hash.combine(cursor.image.tiffRepresentation)
        hash.combine(cursor.hotSpot.x)
        hash.combine(cursor.hotSpot.y)
        let key = hash.finalize()
        if let known = looks[key] { return known }
        // Sharper than it is on the screen: it may be drawn much bigger.
        guard let ctx = RecordingMarks.context(size.width * 4, size.height * 4) else { return nil }
        var whole = CGRect(x: 0, y: 0, width: ctx.width, height: ctx.height)
        guard let picture = cursor.image.cgImage(forProposedRect: &whole, context: nil, hints: nil) else { return nil }
        ctx.interpolationQuality = .high
        ctx.draw(picture, in: CGRect(x: 0, y: 0, width: ctx.width, height: ctx.height))
        guard let drawn = ctx.makeImage(), let png = NSBitmapImageRep(cgImage: drawn).representation(using: .png, properties: [:]) else { return nil }
        let spot = [cursor.hotSpot.x * 4, cursor.hotSpot.y * 4].map { Double($0) }
        track.shapes.append(.init(png: RecordingTrack.hex(png), hotspot: spot, width: size.width * perPoint))
        looks[key] = track.shapes.count - 1
        return track.shapes.count - 1
    }
}

extension NSPanel {
    /// A see-through window for something of Screenmark's over the screen. It never takes the
    /// focus from the app that's being recorded.
    static func overScreen(_ frame: NSRect, level: NSWindow.Level, clickThrough: Bool) -> KeyablePanel {
        let panel = KeyablePanel(contentRect: frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = false
        panel.level = level
        panel.hidesOnDeactivate = false
        panel.isReleasedWhenClosed = false
        panel.ignoresMouseEvents = clickThrough
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
        return panel
    }
}

/// What Screenmark adds to the screen while it records: a ring where the mouse clicks, and the
/// shortcuts pressed, in a see-through window over the area. It's in the recording as it looks,
/// and the person recording sees it too.
@MainActor
final class RecordingEffects {
    let window: NSPanel
    private let area: NSRect
    private let layer = CALayer()
    private var ring: CAShapeLayer?
    private var plate: CALayer?
    private var last: (keys: String, times: Int, at: Double)?
    private var watcher: InputWatcher?

    /// `area`: AppKit's global points (from the bottom left).
    init(area: NSRect) {
        self.area = area
        window = .overScreen(area, level: .screenSaver, clickThrough: true)
        let view = NSView(frame: NSRect(origin: .zero, size: area.size))
        view.wantsLayer = true
        view.layer?.addSublayer(layer)
        layer.frame = view.bounds
        window.contentView = view
        window.orderFrontRegardless()
    }

    /// `isPaused`: nothing is shown meanwhile.
    func watch(clicks: Bool, keys: Bool, leavingOut own: [Shortcut], isPaused: @escaping @MainActor () -> Bool) {
        watcher = InputWatcher(mouse: clicks, keys: keys) { [weak self] seen in
            guard let self else { return }
            switch seen {
            case .down(let at, _):
                let top = NSScreen.screens.first?.frame.maxY ?? 0
                if !isPaused() { click(at: NSPoint(x: at.x, y: top - at.y)) }
            case .up: release()
            case .keys(let keys, _): if !isPaused(), !own.contains(keys) { show(keys.display) }
            }
        }
    }

    func close() {
        watcher?.stop()
        window.orderOut(nil)
    }

    private static func circle(_ radius: Double) -> CGPath {
        CGPath(ellipseIn: CGRect(x: -radius, y: -radius, width: radius * 2, height: radius * 2), transform: nil)
    }

    func click(at point: NSPoint) {
        guard area.contains(point) else { return }
        release()
        let ring = CAShapeLayer(), r = RecordingMarks.ringRadius
        ring.position = CGPoint(x: point.x - area.minX, y: point.y - area.minY)
        ring.strokeColor = Brand.accentColor.cgColor
        ring.fillColor = Brand.accentColor.withAlphaComponent(0.27).cgColor
        ring.lineWidth = RecordingMarks.ringLine
        ring.path = Self.circle(r.held)
        let open = CABasicAnimation(keyPath: "path")
        open.fromValue = Self.circle(r.start)
        open.duration = RecordingMarks.ringOpens
        ring.add(open, forKey: "open")
        layer.addSublayer(ring)
        self.ring = ring
    }

    func release() {
        guard let ring else { return }
        self.ring = nil
        let grow = CABasicAnimation(keyPath: "path"), fade = CABasicAnimation(keyPath: "opacity"), both = CAAnimationGroup()
        grow.toValue = Self.circle(RecordingMarks.ringRadius.end)
        fade.toValue = 0
        both.animations = [grow, fade]
        both.duration = RecordingMarks.ringFades
        both.timingFunction = CAMediaTimingFunction(name: .easeOut)
        both.isRemovedOnCompletion = false
        both.fillMode = .forwards
        CATransaction.begin()
        CATransaction.setCompletionBlock { MainActor.assumeIsolated { ring.removeFromSuperlayer() } }
        ring.add(both, forKey: "gone")
        CATransaction.commit()
    }

    func show(_ keys: String) {
        let now = HostClock.now, scale = window.backingScaleFactor
        let again = last.map { $0.keys == keys && now - $0.at < RecordingMarks.keysStay } ?? false
        let times = again ? (last?.times ?? 0) + 1 : 1
        last = (keys, times, now)
        guard let image = RecordingMarks.plate(keys, times: times, scale: scale) else { return }
        plate?.removeFromSuperlayer()
        let plate = CALayer()
        plate.contents = image
        plate.contentsScale = scale
        let size = CGSize(width: Double(image.width) / scale, height: Double(image.height) / scale)
        plate.frame = CGRect(x: ((area.width - size.width) / 2).rounded(), y: min(32, area.height / 10).rounded(), width: size.width, height: size.height)
        layer.addSublayer(plate)
        self.plate = plate
        let fade = CABasicAnimation(keyPath: "opacity")
        fade.toValue = 0
        fade.beginTime = CACurrentMediaTime() + RecordingMarks.keysStay - RecordingMarks.keysFade
        fade.duration = RecordingMarks.keysFade
        fade.isRemovedOnCompletion = false
        fade.fillMode = .forwards
        CATransaction.begin()
        CATransaction.setCompletionBlock { MainActor.assumeIsolated { plate.removeFromSuperlayer() } }
        plate.add(fade, forKey: "gone")
        CATransaction.commit()
    }
}

/// The camera, in a round window on the screen, mirrored as people know themselves. It's in the
/// recording. Drag it anywhere; scroll or double-click to change its size.
@MainActor
final class CameraBubble {
    let window: NSPanel
    private let session = AVCaptureSession()

    /// At the bottom left of `area` (AppKit's points). `sample`: a picture instead of a camera
    /// (the harness). Nil when there's no camera.
    init?(area: NSRect, sample: CGImage? = nil) {
        let side = 180.0, gap = min(20, area.height / 20)
        window = .overScreen(NSRect(x: area.minX + gap, y: area.minY + gap, width: side, height: side), level: .screenSaver, clickThrough: false)
        let view = BubbleView(frame: NSRect(x: 0, y: 0, width: side, height: side))
        window.contentView = view
        if let sample {
            view.show(sample)
        } else {
            guard let device = AVCaptureDevice.default(for: .video), let input = try? AVCaptureDeviceInput(device: device), session.canAddInput(input) else { return nil }
            session.addInput(input)
            view.show(session)
            let session = Running(session: session)
            DispatchQueue.global(qos: .userInitiated).async { session.session.startRunning() }
        }
        window.orderFrontRegardless()
    }

    /// Starting and stopping take a moment, so they're done off the main thread.
    private struct Running: @unchecked Sendable { let session: AVCaptureSession }

    func close() {
        window.orderOut(nil)
        let session = Running(session: session)
        DispatchQueue.global(qos: .userInitiated).async { session.session.stopRunning() }
    }

    private final class BubbleView: NSView {
        private var picture: CALayer?

        override init(frame: NSRect) {
            super.init(frame: frame)
            wantsLayer = true
            layer?.backgroundColor = CGColor(srgbRed: 0.15, green: 0.15, blue: 0.16, alpha: 1)
            layer?.borderColor = CGColor(gray: 1, alpha: 0.9)
            layer?.borderWidth = 2
            layer?.masksToBounds = true
            toolTip = "Drag to move, scroll to resize"
        }

        required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

        func show(_ session: AVCaptureSession) {
            let preview = AVCaptureVideoPreviewLayer(session: session)
            preview.videoGravity = .resizeAspectFill
            if let connection = preview.connection, connection.isVideoMirroringSupported {
                connection.automaticallyAdjustsVideoMirroring = false
                connection.isVideoMirrored = true
            }
            put(preview)
        }

        func show(_ image: CGImage) {
            let still = CALayer()
            still.contents = image
            still.contentsGravity = .resizeAspectFill
            put(still)
        }

        private func put(_ new: CALayer) {
            layer?.insertSublayer(new, at: 0)
            picture = new
        }

        override func layout() {
            super.layout()
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            layer?.cornerRadius = bounds.width / 2
            picture?.frame = bounds
            CATransaction.commit()
        }

        override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

        override func mouseDown(with event: NSEvent) {
            if event.clickCount == 2 { resize(to: bounds.width < 230 ? 280 : 180) } else { window?.performDrag(with: event) }
        }

        override func scrollWheel(with event: NSEvent) {
            resize(to: bounds.width + event.scrollingDeltaY * (event.hasPreciseScrollingDeltas ? 1 : 8))
        }

        /// It grows and shrinks around its middle.
        private func resize(to side: Double) {
            guard let window else { return }
            let side = min(max(side.rounded(), 100), 480), f = window.frame
            window.setFrame(NSRect(x: (f.midX - side / 2).rounded(), y: (f.midY - side / 2).rounded(), width: side, height: side), display: true)
        }
    }
}
