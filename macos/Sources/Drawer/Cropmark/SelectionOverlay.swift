import AppKit
import SwiftUI

/// Shows one full-screen window per display with the frozen capture on it.
/// The user drags out an area, or clicks a window to take just that window.
/// A round magnifier follows the pointer; pressing C copies the color under it.
@MainActor
final class SelectionOverlayController {
    struct Result {
        let image: CGImage          // the cropped selection
        let scale: CGFloat          // image pixels per point
        let displayID: CGDirectDisplayID
        let rect: CGRect            // selection in points, top-left origin within its display
    }

    private var windows: [OverlayWindow] = []
    private let onFinish: (Result?) -> Void

    /// `windowRects`: on-screen app windows, front to back, in global top-left coordinates.
    /// `wholeScreen`: Return takes all of the display the keyboard is on (Screenmark).
    init(captures: [(NSScreen, CGImage)], windowRects: [CGRect], hint: String, wholeScreen: Bool = false,
         onFinish: @escaping (Result?) -> Void) {
        self.onFinish = onFinish
        for (screen, image) in captures {
            let window = OverlayWindow(screen: screen)
            let content = NSView(frame: NSRect(origin: .zero, size: screen.frame.size))
            let displayID = screen.displayID ?? 0

            // The frozen screenshot, drawn by Core Animation (cheap to keep on screen).
            let backdrop = NSView(frame: content.bounds)
            backdrop.autoresizingMask = [.width, .height]
            backdrop.wantsLayer = true
            backdrop.layer?.contents = image
            backdrop.layer?.contentsGravity = .resize
            content.addSubview(backdrop)

            // This display's windows, moved into its own top-left coordinates.
            let displayBounds = CGDisplayBounds(displayID)
            let local = windowRects.compactMap { rect -> CGRect? in
                let r = rect.offsetBy(dx: -displayBounds.minX, dy: -displayBounds.minY).intersection(content.bounds)
                return r.isNull || r.width < 20 || r.height < 20 ? nil : r
            }

            // Dimming, selection, window highlight and magnifier, redrawn as the pointer moves.
            let selection = SelectionView(frame: content.bounds, image: image, windowRects: local)
            selection.autoresizingMask = [.width, .height]
            selection.returnTakesAll = wholeScreen
            selection.onComplete = { [weak self] cropped, scale, rect in
                self?.finish(Result(image: cropped, scale: scale, displayID: displayID, rect: rect))
            }
            selection.onCancel = { [weak self] in self?.finish(nil) }
            selection.onColorPicked = { [weak self] hex in
                ImageExport.copyToClipboard(text: hex)
                self?.finish(nil)
                Toast.show("Copied \(hex)", symbol: "eyedropper.full")
            }
            content.addSubview(selection)

            // Glass hint bar along the bottom; it steps aside while dragging.
            let hintBar = PassthroughHostingView(rootView: OverlayHint(action: hint, wholeScreen: wholeScreen))
            let size = hintBar.fittingSize
            hintBar.frame = NSRect(x: (content.bounds.width - size.width) / 2, y: 56, width: size.width, height: size.height)
            hintBar.autoresizingMask = [.minXMargin, .maxXMargin, .maxYMargin]
            content.addSubview(hintBar)
            selection.onDraggingChanged = { dragging in hintBar.isHidden = dragging }

            window.contentView = content
            window.initialFirstResponder = selection
            windows.append(window)
        }
    }

    func show() {
        NSApp.comeForward()
        for window in windows { window.orderFrontRegardless() }
        let mouse = NSEvent.mouseLocation
        let key = windows.first { NSMouseInRect(mouse, $0.frame, false) } ?? windows.first
        key?.makeKey()
        if let view = key?.initialFirstResponder { key?.makeFirstResponder(view) }
        for window in windows {
            (window.initialFirstResponder as? SelectionView)?.updatePointerFromSystem()
        }
        NSCursor.crosshair.set()
    }

    private func finish(_ result: Result?) {
        guard !windows.isEmpty else { return }
        for window in windows { window.orderOut(nil) }
        windows.removeAll()
        NSCursor.arrow.set()
        onFinish(result)
    }
}

/// The bottom hint: what to do, plus the keys that matter.
private struct OverlayHint: View {
    let action: String
    var wholeScreen = false

    var body: some View {
        HStack(spacing: 14) {
            Text(action)
                .font(.system(size: 13, weight: .semibold))
            Divider().frame(height: 14)
            HStack(spacing: 6) { Keycap(label: "Click"); Text("Window") }
            if wholeScreen { HStack(spacing: 6) { Keycap(label: "↩"); Text("Full screen") } }
            HStack(spacing: 6) { Keycap(label: "C"); Text("Copy color") }
            HStack(spacing: 6) { Keycap(label: "esc"); Text("Cancel") }
        }
        .font(.system(size: 12))
        .padding(.horizontal, 18)
        .padding(.vertical, 10)
        .glass(in: Capsule())
        .environment(\.colorScheme, .dark)
        .padding(12)
    }
}

/// A hosting view that lets clicks fall through to the view underneath.
private final class PassthroughHostingView<Content: View>: NSHostingView<Content> {
    override func hitTest(_ point: NSPoint) -> NSView? { nil }
}

final class OverlayWindow: NSWindow {
    init(screen: NSScreen) {
        super.init(contentRect: screen.frame, styleMask: .borderless, backing: .buffered, defer: false)
        setFrame(screen.frame, display: false)
        level = .screenSaver
        isOpaque = true
        backgroundColor = .black
        hasShadow = false
        isReleasedWhenClosed = false
        acceptsMouseMovedEvents = true
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
    }

    // Borderless windows refuse key status by default; we need it for Esc and C.
    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { true }
}

final class SelectionView: NSView {
    var onComplete: ((CGImage, CGFloat, CGRect) -> Void)?
    var onCancel: (() -> Void)?
    var onColorPicked: ((String) -> Void)?
    var onDraggingChanged: ((Bool) -> Void)?
    var returnTakesAll = false

    private let image: CGImage
    private let windowRects: [CGRect]
    private lazy var pixels: PixelBuffer? = PixelBuffer(image)

    private var dragStart: NSPoint?
    private var dragCurrent: NSPoint?
    private var clickedWindow: CGRect?
    private var pointer: NSPoint?

    // Magnifier: 15 × 15 pixels, each drawn 8 points wide, in a circle.
    private let loupeCells = 15
    private let loupeCellSize: CGFloat = 8
    private var loupeDiameter: CGFloat { CGFloat(loupeCells) * loupeCellSize }

    init(frame: NSRect, image: CGImage, windowRects: [CGRect]) {
        self.image = image
        self.windowRects = windowRects
        super.init(frame: frame)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    // Top-left origin, matching CGImage pixel rows, so cropping needs no flipping.
    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    /// Image pixels per view point (2 on Retina).
    private var pixelScale: CGFloat { CGFloat(image.width) / max(bounds.width, 1) }

    private var selection: NSRect? {
        guard let a = dragStart, let b = dragCurrent else { return nil }
        return NSRect(x: min(a.x, b.x), y: min(a.y, b.y), width: abs(a.x - b.x), height: abs(a.y - b.y))
    }

    private var isDraggingArea: Bool {
        guard let s = selection else { return false }
        return s.width >= 3 || s.height >= 3
    }

    private var hoveredWindow: CGRect? {
        guard !isDraggingArea, let p = dragStart ?? pointer else { return nil }
        return windowRects.first { $0.contains(p) }
    }

    func updatePointerFromSystem() {
        guard let window else { return }
        let location = window.convertPoint(fromScreen: NSEvent.mouseLocation)
        let p = convert(location, from: nil)
        pointer = bounds.contains(p) ? p : nil
        needsDisplay = true
    }

    override func resetCursorRects() {
        addCursorRect(bounds, cursor: .crosshair)
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        for area in trackingAreas { removeTrackingArea(area) }
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseMoved, .mouseEnteredAndExited, .activeAlways, .inVisibleRect],
                                       owner: self, userInfo: nil))
    }

    // MARK: - Drawing

    override func draw(_ dirtyRect: NSRect) {
        let hole: NSRect? = isDraggingArea ? selection : hoveredWindow

        let dim = NSBezierPath(rect: bounds)
        if let hole {
            dim.append(NSBezierPath(rect: hole))
            dim.windingRule = .evenOdd
        }
        NSColor.black.withAlphaComponent(0.38).setFill()
        dim.fill()

        if isDraggingArea, let sel = selection {
            drawFrame(around: sel, marks: .white)
        } else if let win = hoveredWindow {
            Brand.accentColor.withAlphaComponent(0.07).setFill()
            win.fill()
            drawFrame(around: win, marks: Brand.accentColor)
        }

        if let p = dragCurrent ?? pointer { drawLoupe(at: p) }
    }

    /// Hairline edge, crop marks at the corners, and the pixel size underneath.
    private func drawFrame(around rect: NSRect, marks: NSColor) {
        NSColor.white.withAlphaComponent(0.75).setStroke()
        let edge = NSBezierPath(rect: rect.insetBy(dx: -0.5, dy: -0.5))
        edge.lineWidth = 1
        edge.stroke()
        CropMarks.draw(around: rect, color: marks, lineWidth: 2, length: 16, gap: 5)

        let px = pixelRect(for: rect)
        let label = "\(Int(px.width)) × \(Int(px.height))"
        let below = rect.maxY + 30
        let y = below + 12 < bounds.maxY ? below : rect.maxY - 24
        HUDLabel.draw(label, centeredAt: NSPoint(x: rect.midX, y: y), in: bounds)
    }

    private func loupeFrame(at p: NSPoint) -> NSRect {
        let d = loupeDiameter
        let labelHeight: CGFloat = 34
        var origin = NSPoint(x: p.x + 28, y: p.y + 28)
        if origin.x + d > bounds.maxX - 8 { origin.x = p.x - 28 - d }
        if origin.y + d + labelHeight > bounds.maxY - 8 { origin.y = p.y - 28 - d - labelHeight }
        return NSRect(x: origin.x, y: origin.y, width: d, height: d)
    }

    /// The magnifier plus its label, for redrawing just that area.
    private func loupeDirtyRect(at p: NSPoint) -> NSRect {
        let f = loupeFrame(at: p)
        return NSRect(x: f.midX - 130, y: f.minY - 6, width: 260, height: f.height + 48)
    }

    private func drawLoupe(at p: NSPoint) {
        let s = pixelScale
        let px = Int(p.x * s), py = Int(p.y * s)
        let half = loupeCells / 2
        let box = loupeFrame(at: p)
        let circle = NSBezierPath(ovalIn: box)

        // Shadow and base.
        NSGraphicsContext.saveGraphicsState()
        let shadow = NSShadow()
        shadow.shadowColor = NSColor.black.withAlphaComponent(0.45)
        shadow.shadowBlurRadius = 10
        shadow.shadowOffset = NSSize(width: 0, height: -3)
        shadow.set()
        NSColor.black.setFill()
        circle.fill()
        NSGraphicsContext.restoreGraphicsState()

        // Magnified pixels, clipped to the circle.
        NSGraphicsContext.saveGraphicsState()
        circle.addClip()
        let source = CGRect(x: px - half, y: py - half, width: loupeCells, height: loupeCells)
        let clipped = source.intersection(CGRect(x: 0, y: 0, width: image.width, height: image.height))
        if !clipped.isNull, let piece = image.cropping(to: clipped) {
            let dest = NSRect(x: box.minX + (clipped.minX - source.minX) * loupeCellSize,
                              y: box.minY + (clipped.minY - source.minY) * loupeCellSize,
                              width: clipped.width * loupeCellSize, height: clipped.height * loupeCellSize)
            NSGraphicsContext.current?.imageInterpolation = .none
            NSImage(cgImage: piece, size: clipped.size)
                .draw(in: dest, from: .zero, operation: .copy, fraction: 1, respectFlipped: true, hints: nil)
        }
        // Faint pixel grid.
        let grid = NSBezierPath()
        for i in 1..<loupeCells {
            let o = CGFloat(i) * loupeCellSize
            grid.move(to: NSPoint(x: box.minX + o, y: box.minY)); grid.line(to: NSPoint(x: box.minX + o, y: box.maxY))
            grid.move(to: NSPoint(x: box.minX, y: box.minY + o)); grid.line(to: NSPoint(x: box.maxX, y: box.minY + o))
        }
        grid.lineWidth = 0.5
        NSColor.white.withAlphaComponent(0.08).setStroke()
        grid.stroke()
        NSGraphicsContext.restoreGraphicsState()

        // The center pixel (the one C copies).
        let center = NSRect(x: box.minX + CGFloat(half) * loupeCellSize, y: box.minY + CGFloat(half) * loupeCellSize,
                            width: loupeCellSize, height: loupeCellSize)
        NSColor.black.setStroke()
        NSBezierPath(rect: center.insetBy(dx: -1, dy: -1)).stroke()
        NSColor.white.setStroke()
        NSBezierPath(rect: center).stroke()

        // Ring.
        let ring = NSBezierPath(ovalIn: box.insetBy(dx: 1.5, dy: 1.5))
        ring.lineWidth = 3
        NSColor.white.setStroke()
        ring.stroke()

        // Label: color swatch, hex, position.
        guard let rgb = pixels?.color(x: px, y: py) else { return }
        let hex = rgb.hex
        let position = "\(Int(p.x)), \(Int(p.y))"
        let strong = HUDLabel.attributes
        var faint = strong
        faint[.foregroundColor] = NSColor.white.withAlphaComponent(0.6)
        faint[.font] = NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .regular)
        let hexSize = (hex as NSString).size(withAttributes: strong)
        let posSize = (position as NSString).size(withAttributes: faint)
        let width = 12 + 12 + 8 + hexSize.width + 10 + posSize.width + 12
        let pill = NSRect(x: box.midX - width / 2, y: box.maxY + 8, width: width, height: 26)
        let capsule = NSBezierPath(roundedRect: pill, xRadius: 13, yRadius: 13)
        NSColor.black.withAlphaComponent(0.78).setFill()
        capsule.fill()

        let swatch = NSRect(x: pill.minX + 12, y: pill.midY - 6, width: 12, height: 12)
        NSColor(srgbRed: CGFloat(rgb.r) / 255, green: CGFloat(rgb.g) / 255, blue: CGFloat(rgb.b) / 255, alpha: 1).setFill()
        let dot = NSBezierPath(ovalIn: swatch)
        dot.fill()
        NSColor.white.withAlphaComponent(0.7).setStroke()
        dot.lineWidth = 1
        dot.stroke()

        (hex as NSString).draw(at: NSPoint(x: swatch.maxX + 8, y: pill.midY - hexSize.height / 2), withAttributes: strong)
        (position as NSString).draw(at: NSPoint(x: swatch.maxX + 8 + hexSize.width + 10, y: pill.midY - posSize.height / 2),
                                    withAttributes: faint)
    }

    private func pixelRect(for rect: NSRect) -> CGRect {
        let s = pixelScale
        return CGRect(x: rect.minX * s, y: rect.minY * s, width: rect.width * s, height: rect.height * s).integral
    }

    // MARK: - Mouse and keys

    private func point(for event: NSEvent) -> NSPoint {
        let p = convert(event.locationInWindow, from: nil)
        return NSPoint(x: min(max(p.x, bounds.minX), bounds.maxX), y: min(max(p.y, bounds.minY), bounds.maxY))
    }

    override func mouseMoved(with event: NSEvent) {
        let old = pointer
        let oldWindow = hoveredWindow
        pointer = point(for: event)
        if hoveredWindow != oldWindow {
            needsDisplay = true
        } else {
            if let old { setNeedsDisplay(loupeDirtyRect(at: old)) }
            if let pointer { setNeedsDisplay(loupeDirtyRect(at: pointer)) }
        }
    }

    override func mouseExited(with event: NSEvent) {
        pointer = nil
        needsDisplay = true
    }

    override func mouseDown(with event: NSEvent) {
        let p = point(for: event)
        dragStart = p
        dragCurrent = p
        pointer = p
        clickedWindow = windowRects.first { $0.contains(p) }
        needsDisplay = true
    }

    override func mouseDragged(with event: NSEvent) {
        guard dragStart != nil else { return }
        let wasDragging = isDraggingArea
        dragCurrent = point(for: event)
        pointer = dragCurrent
        if isDraggingArea != wasDragging { onDraggingChanged?(isDraggingArea) }
        needsDisplay = true
    }

    override func mouseUp(with event: NSEvent) {
        let area = selection
        let window = clickedWindow
        dragStart = nil
        dragCurrent = nil
        clickedWindow = nil
        onDraggingChanged?(false)
        needsDisplay = true

        let chosen: NSRect?
        if let area, area.width >= 3, area.height >= 3 {
            chosen = area
        } else {
            chosen = window // a click, not a drag: take the window under the pointer
        }
        guard let rect = chosen, let cropped = image.cropping(to: pixelRect(for: rect)) else { return }
        onComplete?(cropped, pixelScale, rect)
    }

    override func rightMouseDown(with event: NSEvent) {
        onCancel?()
    }

    override func keyDown(with event: NSEvent) {
        if event.keyCode == 53 { // Esc
            onCancel?()
        } else if returnTakesAll, event.keyCode == 36 || event.keyCode == 76 { // Return, Enter
            onComplete?(image, pixelScale, bounds)
        } else if event.charactersIgnoringModifiers?.lowercased() == "c", let p = pointer, let pixels {
            let s = pixelScale
            onColorPicked?(pixels.color(x: Int(p.x * s), y: Int(p.y * s)).hex)
        } else {
            super.keyDown(with: event)
        }
    }
}
