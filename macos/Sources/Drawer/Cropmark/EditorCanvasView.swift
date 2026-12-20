import AppKit

/// Shows the screenshot and turns mouse input into annotations.
/// Lives inside a scroll view. By default it fits the image to the window (very tall
/// images fit the width and scroll); zooming switches to a fixed percentage.
final class EditorCanvasView: NSView, NSTextFieldDelegate {
    struct State {
        var annotations: [Annotation] = []
        var crop: CGRect?
    }

    var tool: Tool = .arrow {
        didSet { if oldValue != tool { toolDidChange() } }
    }
    var color: NSColor = .systemRed {
        didSet { colorDidChange() }
    }
    var size: StrokeSize = .medium {
        didSet { if oldValue != size { sizeDidChange() } }
    }
    var onSizeChangedByKey: ((StrokeSize) -> Void)?
    var onToolChangedByKey: ((Tool) -> Void)?
    var onEscape: (() -> Void)?
    /// Reports the zoom percentage (100% = the size it was on screen).
    var onZoomChanged: ((CGFloat) -> Void)?

    enum ZoomMode: Equatable { case fit, percent(CGFloat) }
    private(set) var zoomMode: ZoomMode = .fit
    var zoomPercent: CGFloat { zoom * pixelScale * 100 }
    private static let zoomSteps: [CGFloat] = [10, 25, 33, 50, 67, 75, 100, 125, 150, 200, 300, 400, 600, 800, 1200, 1600]

    let renderer: AnnotationRenderer
    let pixelScale: CGFloat
    private(set) var state = State()
    /// Goes up with every change (including undo), for "unsaved changes" tracking.
    private(set) var changeCount = 0

    private var selectedIndex: Int?
    private var draft: Annotation?
    private var draftCrop: CGRect?
    private var dragStart: CGPoint?
    private var penPoints: [CGPoint] = []
    private var move: (start: CGPoint, original: State, index: Int, moved: Bool)?
    private var measureDrag: CGRect?
    private var hoverPoint: CGPoint?

    private var textField: NSTextField?
    private var textOrigin: CGPoint = .zero
    private var textFontSize: CGFloat = 0
    private var editingIndex: Int?

    private lazy var pixels: PixelBuffer? = PixelBuffer(renderer.cgImage)

    /// View points per image pixel.
    private(set) var zoom: CGFloat = 1
    private var availableSize: NSSize = .zero
    private let padding: CGFloat = 20
    /// Space kept clear at the bottom for the floating tool palette.
    var reservedBottom: CGFloat = 0

    /// Split Rows, while it's open: the canvas shows the cuts and takes the mouse for them.
    var split: SplitModel? {
        didSet {
            splitHover = nil
            splitDrag = nil
            selectedIndex = nil
            hoverPoint = nil
            measureDrag = nil
            window?.invalidateCursorRects(for: self)
            needsDisplay = true
        }
    }
    /// Return (true) or Esc (false) while splitting.
    var onSplitKey: ((Bool) -> Void)?
    private var splitHover: Int?
    private var splitDrag: Int?

    init(image: CGImage, pixelScale: CGFloat) {
        renderer = AnnotationRenderer(cgImage: image)
        self.pixelScale = max(pixelScale, 1)
        super.init(frame: NSRect(x: 0, y: 0, width: 400, height: 300))
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    // Sizes in image pixels, scaled so they look the same on Retina and non-Retina captures.
    private var lineWidth: CGFloat { size.lineWidth * pixelScale }
    private var fontSize: CGFloat { size.fontSize * pixelScale }

    // MARK: - Geometry

    /// The part of the image being shown: the crop, or the whole image.
    var region: CGRect { state.crop ?? CGRect(origin: .zero, size: renderer.pixelSize) }

    /// Sizes the canvas for the scroll view's visible area.
    func fit(to available: NSSize) {
        availableSize = available
        let r = region.size
        let pointScale: CGFloat
        switch zoomMode {
        case .fit:
            let natural = NSSize(width: r.width / pixelScale, height: r.height / pixelScale)
            let aw = max(available.width - padding * 2, 50), ah = max(available.height - padding * 2 - reservedBottom, 50)
            let fitWidth = min(1, aw / natural.width)
            let fitBoth = min(fitWidth, ah / natural.height)
            // Fit tall images to the width and scroll; fit everything else entirely.
            pointScale = natural.height * fitWidth > ah * 2 ? fitWidth : fitBoth
        case let .percent(percent):
            pointScale = percent / 100
        }
        zoom = pointScale / pixelScale
        let shown = NSSize(width: r.width * zoom, height: r.height * zoom)
        super.setFrameSize(NSSize(width: max(available.width, shown.width + padding * 2),
                                  height: max(available.height, shown.height + padding * 2 + reservedBottom)))
        needsDisplay = true
        onZoomChanged?(zoomPercent)
    }

    // MARK: - Zoom

    /// Zooms to `percent`, keeping the image point under `anchor` (view coordinates) where it is.
    func setZoom(percent: CGFloat, anchor: NSPoint? = nil) {
        guard availableSize != .zero else { return }
        commitText()
        let visible = visibleRect
        let anchorPoint = anchor ?? NSPoint(x: visible.midX, y: visible.midY)
        let imageAnchor = unclampedImagePoint(anchorPoint)
        let offset = NSPoint(x: anchorPoint.x - visible.minX, y: anchorPoint.y - visible.minY)

        zoomMode = .percent(min(max(percent, 5), 1600))
        fit(to: availableSize)

        let moved = viewPoint(imageAnchor)
        scroll(NSPoint(x: moved.x - offset.x, y: moved.y - offset.y))
        if let clip = enclosingScrollView?.contentView { enclosingScrollView?.reflectScrolledClipView(clip) }
    }

    @objc func zoomIn(_ sender: Any?) {
        setZoom(percent: Self.zoomSteps.first { $0 > zoomPercent + 0.5 } ?? zoomPercent * 1.25)
    }

    @objc func zoomOut(_ sender: Any?) {
        setZoom(percent: Self.zoomSteps.last { $0 < zoomPercent - 0.5 } ?? zoomPercent / 1.25)
    }

    @objc func zoomToActualSize(_ sender: Any?) {
        setZoom(percent: 100)
    }

    @objc func zoomToFit(_ sender: Any?) {
        commitText()
        zoomMode = .fit
        fit(to: availableSize)
        scroll(.zero)
    }

    /// Trackpad pinch.
    override func magnify(with event: NSEvent) {
        setZoom(percent: zoomPercent * (1 + event.magnification), anchor: convert(event.locationInWindow, from: nil))
    }

    /// ⌘ + scroll zooms around the pointer; plain scrolling scrolls.
    override func scrollWheel(with event: NSEvent) {
        guard event.modifierFlags.contains(.command) else { return super.scrollWheel(with: event) }
        let step = event.hasPreciseScrollingDeltas ? 0.01 : 0.1
        setZoom(percent: zoomPercent * (1 + event.scrollingDeltaY * step), anchor: convert(event.locationInWindow, from: nil))
    }

    private func refit() {
        if availableSize != .zero { fit(to: availableSize) }
    }

    /// Centered while it fits; pinned to the padding once it's bigger than the window.
    private var imageRect: NSRect {
        let size = NSSize(width: region.width * zoom, height: region.height * zoom)
        let x = size.width + padding * 2 <= bounds.width ? bounds.midX - size.width / 2 : padding
        let usable = bounds.height - reservedBottom
        let y = size.height + padding * 2 <= usable ? usable / 2 - size.height / 2 : padding
        return NSRect(x: x, y: y, width: size.width, height: size.height)
    }

    private func unclampedImagePoint(_ v: NSPoint) -> CGPoint {
        let r = imageRect
        return CGPoint(x: region.minX + (v.x - r.minX) / zoom, y: region.minY + (v.y - r.minY) / zoom)
    }

    private func imagePoint(_ v: NSPoint) -> CGPoint {
        let r = imageRect, reg = region
        return CGPoint(x: min(max(reg.minX + (v.x - r.minX) / zoom, reg.minX), reg.maxX),
                       y: min(max(reg.minY + (v.y - r.minY) / zoom, reg.minY), reg.maxY))
    }

    private func viewPoint(_ p: CGPoint) -> NSPoint {
        let r = imageRect
        return NSPoint(x: r.minX + (p.x - region.minX) * zoom, y: r.minY + (p.y - region.minY) * zoom)
    }

    private func viewRect(_ rect: CGRect) -> NSRect {
        let o = viewPoint(rect.origin)
        return NSRect(x: o.x, y: o.y, width: rect.width * zoom, height: rect.height * zoom)
    }

    // MARK: - Drawing

    override func draw(_ dirtyRect: NSRect) {
        NSColor.underPageBackgroundColor.setFill()
        dirtyRect.fill()

        let r = imageRect
        NSGraphicsContext.saveGraphicsState()
        let shadow = NSShadow()
        shadow.shadowBlurRadius = 12
        shadow.shadowColor = NSColor.black.withAlphaComponent(0.35)
        shadow.set()
        NSColor.white.setFill()
        r.fill()
        NSGraphicsContext.restoreGraphicsState()

        NSGraphicsContext.saveGraphicsState()
        // Smooth when shrunk; sharp, blocky pixels when zoomed in past the screen's own pixels.
        let screenPixelsPerImagePixel = zoom * (window?.backingScaleFactor ?? 2)
        NSGraphicsContext.current?.imageInterpolation = screenPixelsPerImagePixel > 1.01 ? .none : .high
        let transform = NSAffineTransform()
        transform.translateX(by: r.minX, yBy: r.minY)
        transform.scale(by: zoom)
        transform.translateX(by: -region.minX, yBy: -region.minY)
        transform.concat()
        NSBezierPath(rect: region).addClip()

        var visible = state.annotations.enumerated().filter { $0.offset != editingIndex }.map(\.element)
        if let draft { visible.append(draft) }
        renderer.draw(visible)

        if let i = selectedIndex, i < state.annotations.count, i != editingIndex {
            let outline = NSBezierPath(rect: state.annotations[i].bounds.insetBy(dx: -4 / zoom, dy: -4 / zoom))
            outline.lineWidth = 1 / zoom
            outline.setLineDash([4 / zoom, 3 / zoom], count: 2, phase: 0)
            Brand.accentColor.setStroke()
            outline.stroke()
        }
        NSGraphicsContext.restoreGraphicsState()

        if let split {
            drawSplit(split)
            return
        }
        if let crop = draftCrop { drawCropDraft(crop) }
        if tool == .measure { drawMeasurements() }
    }

    // MARK: - Split Rows

    /// How near (view points) the pointer must be to a cut to take it.
    private static let splitGrab: CGFloat = 6

    private func splitViewY(_ y: Int) -> CGFloat {
        viewPoint(CGPoint(x: region.minX, y: region.minY + CGFloat(y))).y
    }

    /// The image's pixel row (from the top of the shown area) under a view point.
    private func splitImageY(_ v: NSPoint) -> CGFloat {
        unclampedImagePoint(v).y - region.minY
    }

    private func nearestCut(_ v: NSPoint, in split: SplitModel) -> Int? {
        split.cuts.indices
            .map { ($0, abs(splitViewY(split.cuts[$0]) - v.y)) }
            .filter { $0.1 <= Self.splitGrab }
            .min { $0.1 < $1.1 }?.0
    }

    /// The cut lines across the screenshot, a number beside each row, and a shade over the
    /// first row when it's repeated or left out.
    private func drawSplit(_ split: SplitModel) {
        let r = imageRect
        let accent = Brand.accentColor
        let rows = RowSplitter.rows(split.cuts, height: split.height)
        for (i, row) in rows.enumerated() {
            let top = splitViewY(row.top), bottom = splitViewY(row.bottom)
            let band = NSRect(x: r.minX, y: top, width: r.width, height: bottom - top)
            switch (split.header, i) {
            case (.repeat, 0): accent.withAlphaComponent(0.11).setFill(); band.fill(using: .sourceOver)
            case (.skip, 0): NSColor.black.withAlphaComponent(0.43).setFill(); band.fill(using: .sourceOver)
            default: break
            }
            guard bottom - top >= 14 else { continue }
            let label: String = switch (split.header, i) {
            case (.repeat, 0): "Header"
            case (.skip, 0): "Left out"
            case (.row, let n): "\(n + 1)"
            case (_, let n): "\(n)"
            }
            let text = NSAttributedString(string: label, attributes: [
                .font: NSFont.systemFont(ofSize: 11, weight: .semibold), .foregroundColor: NSColor.white,
            ])
            let size = text.size()
            let pill = NSRect(x: r.minX + 4, y: (top + bottom) / 2 - 9, width: size.width + 12, height: 18)
            NSColor.black.withAlphaComponent(0.67).setFill()
            NSBezierPath(roundedRect: pill, xRadius: 9, yRadius: 9).fill()
            text.draw(at: NSPoint(x: pill.minX + 6, y: pill.midY - size.height / 2))
        }
        for (i, cut) in split.cuts.enumerated() {
            let y = splitViewY(cut)
            let width: CGFloat = splitHover == i || splitDrag == i ? 3 : 2
            for (color, w) in [(NSColor.white.withAlphaComponent(0.6), width + 2), (accent, width)] {
                let line = NSBezierPath()
                line.move(to: NSPoint(x: r.minX, y: y))
                line.line(to: NSPoint(x: r.maxX, y: y))
                line.lineWidth = w
                color.setStroke()
                line.stroke()
            }
            // A grip just right of the image, to show the line can be dragged.
            let grip = NSRect(x: r.maxX + 3, y: y - 7, width: 18, height: 14)
            accent.setFill()
            NSBezierPath(roundedRect: grip, xRadius: 4, yRadius: 4).fill()
            let arrows = NSAttributedString(string: "↕", attributes: [
                .font: NSFont.systemFont(ofSize: 10, weight: .bold), .foregroundColor: NSColor.white,
            ])
            let size = arrows.size()
            arrows.draw(at: NSPoint(x: grip.midX - size.width / 2, y: grip.midY - size.height / 2))
        }
    }

    private func splitMouseDown(_ v: NSPoint, _ split: SplitModel) {
        if let i = nearestCut(v, in: split) {
            splitDrag = i
        } else if imageRect.insetBy(dx: -24, dy: 0).contains(v) {
            split.addCut(Int(splitImageY(v).rounded()))
        }
        needsDisplay = true
    }

    private func splitMouseDragged(_ v: NSPoint, _ split: SplitModel) {
        guard let i = splitDrag, i < split.cuts.count else { return }
        split.cuts[i] = Int(min(max(splitImageY(v).rounded(), 0), CGFloat(split.height)))
        needsDisplay = true
    }

    private func splitMouseUp(_ v: NSPoint, _ split: SplitModel) {
        guard let i = splitDrag else { return }
        splitDrag = nil
        let y = splitImageY(v)
        var cuts = split.cuts
        // Dragged off the image, or onto its edge: removed.
        if i < cuts.count, y < CGFloat(RowSplitter.minRow) || y > CGFloat(split.height - RowSplitter.minRow) {
            cuts.remove(at: i)
        }
        split.cuts = Array(Set(cuts)).sorted()
        splitHover = nearestCut(v, in: split)
        needsDisplay = true
    }

    override func rightMouseDown(with event: NSEvent) {
        guard let split else { return super.rightMouseDown(with: event) }
        let v = convert(event.locationInWindow, from: nil)
        if let i = nearestCut(v, in: split) {
            split.cuts.remove(at: i)
            splitHover = nil
            needsDisplay = true
        }
    }

    private func drawCropDraft(_ crop: CGRect) {
        let r = imageRect, c = viewRect(crop)
        let dim = NSBezierPath(rect: r)
        dim.append(NSBezierPath(rect: c))
        dim.windingRule = .evenOdd
        NSColor.black.withAlphaComponent(0.45).setFill()
        dim.fill()
        NSColor.white.withAlphaComponent(0.75).setStroke()
        let border = NSBezierPath(rect: c.insetBy(dx: -0.5, dy: -0.5))
        border.lineWidth = 1
        border.stroke()
        CropMarks.draw(around: c, color: .white, lineWidth: 2, length: 14, gap: 4)
        drawPill("\(Int(crop.width)) × \(Int(crop.height)) px", at: NSPoint(x: c.midX, y: c.maxY + 30))
    }

    // MARK: - Ruler

    private func measureLabel(_ pixels: CGFloat) -> String {
        if pixelScale <= 1 { return "\(Int(pixels)) px" }
        let points = pixels / pixelScale
        return points == points.rounded() ? "\(Int(points)) pt" : String(format: "%.1f pt", points)
    }

    private func drawMeasurements() {
        let color = Brand.accentColor
        color.setStroke()

        if let m = measureDrag {
            let v = viewRect(m)
            let box = NSBezierPath(rect: v)
            box.lineWidth = 1
            box.stroke()
            drawPill("\(measureLabel(m.width)) × \(measureLabel(m.height))", at: NSPoint(x: v.midX, y: v.maxY + 14))
            return
        }

        guard let hover = hoverPoint, let pixels else { return }
        let x = Int(hover.x), y = Int(hover.y)
        let span = pixels.span(x: x, y: y)
        let reg = region
        let left = max(CGFloat(span.left), reg.minX), right = min(CGFloat(span.right + 1), reg.maxX)
        let top = max(CGFloat(span.top), reg.minY), bottom = min(CGFloat(span.bottom + 1), reg.maxY)

        let midY = CGFloat(y) + 0.5, midX = CGFloat(x) + 0.5
        let h1 = viewPoint(CGPoint(x: left, y: midY)), h2 = viewPoint(CGPoint(x: right, y: midY))
        let v1 = viewPoint(CGPoint(x: midX, y: top)), v2 = viewPoint(CGPoint(x: midX, y: bottom))

        let path = NSBezierPath()
        path.move(to: h1); path.line(to: h2)
        path.move(to: v1); path.line(to: v2)
        // End ticks
        path.move(to: NSPoint(x: h1.x, y: h1.y - 4)); path.line(to: NSPoint(x: h1.x, y: h1.y + 4))
        path.move(to: NSPoint(x: h2.x, y: h2.y - 4)); path.line(to: NSPoint(x: h2.x, y: h2.y + 4))
        path.move(to: NSPoint(x: v1.x - 4, y: v1.y)); path.line(to: NSPoint(x: v1.x + 4, y: v1.y))
        path.move(to: NSPoint(x: v2.x - 4, y: v2.y)); path.line(to: NSPoint(x: v2.x + 4, y: v2.y))
        path.lineWidth = 1
        path.stroke()

        let cursor = viewPoint(hover)
        drawPill(measureLabel(right - left), at: NSPoint(x: (h1.x + h2.x) / 2, y: cursor.y - 16))
        drawPill(measureLabel(bottom - top), at: NSPoint(x: cursor.x + 8, y: (v1.y + v2.y) / 2), leftAligned: true)
    }

    private func drawPill(_ text: String, at point: NSPoint, leftAligned: Bool = false) {
        let width = HUDLabel.size(of: text).width
        let center = leftAligned ? NSPoint(x: point.x + 6 + width / 2, y: point.y) : point
        HUDLabel.draw(text, centeredAt: center, in: visibleRect)
    }

    // MARK: - Cursor and hover

    override func resetCursorRects() {
        var cursor: NSCursor = switch tool {
        case .select: .arrow
        case .text: .iBeam
        default: .crosshair
        }
        if split != nil { cursor = .crosshair }
        addCursorRect(visibleRect, cursor: cursor)
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        for area in trackingAreas { removeTrackingArea(area) }
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseMoved, .mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect],
                                       owner: self, userInfo: nil))
    }

    override func mouseMoved(with event: NSEvent) {
        if let split {
            let near = nearestCut(convert(event.locationInWindow, from: nil), in: split)
            if near != splitHover {
                splitHover = near
                needsDisplay = true
            }
            (near != nil ? NSCursor.resizeUpDown : NSCursor.crosshair).set()
            return
        }
        guard tool == .measure else { return }
        let v = convert(event.locationInWindow, from: nil)
        hoverPoint = imageRect.contains(v) ? imagePoint(v) : nil
        measureDrag = nil
        needsDisplay = true
    }

    override func mouseExited(with event: NSEvent) {
        if hoverPoint != nil {
            hoverPoint = nil
            needsDisplay = true
        }
    }

    // MARK: - Mouse

    override func mouseDown(with event: NSEvent) {
        window?.makeFirstResponder(self)
        if textField != nil {
            commitText() // clicking away finishes the text being typed
            return
        }
        let v = convert(event.locationInWindow, from: nil)
        if let split { return splitMouseDown(v, split) }
        let p = imagePoint(v)
        let inside = imageRect.contains(v)

        switch tool {
        case .select:
            if inside, let hit = annotationIndex(at: p) {
                selectedIndex = hit
                if event.clickCount == 2, case let .text(string, origin) = state.annotations[hit].shape {
                    beginText(at: origin, editing: hit, initial: string)
                    return
                }
                move = (p, state, hit, false)
            } else {
                selectedIndex = nil
            }

        case .text:
            guard inside else { return }
            if let hit = annotationIndex(at: p), case let .text(string, origin) = state.annotations[hit].shape {
                beginText(at: origin, editing: hit, initial: string)
            } else {
                beginText(at: p)
            }

        case .step:
            guard inside else { return }
            add(makeAnnotation(.step(at: p)))

        case .measure:
            dragStart = p
            measureDrag = nil

        case .crop:
            guard inside else { return }
            dragStart = p
            draftCrop = CGRect(corner: p, corner: p)

        case .pen:
            guard inside else { return }
            dragStart = p
            penPoints = [p]
            draft = makeAnnotation(.pen(penPoints))

        default:
            guard inside else { return }
            dragStart = p
            draft = annotation(from: p, to: p)
        }
        needsDisplay = true
    }

    override func mouseDragged(with event: NSEvent) {
        if let split { return splitMouseDragged(convert(event.locationInWindow, from: nil), split) }
        let p = imagePoint(convert(event.locationInWindow, from: nil))
        let shift = event.modifierFlags.contains(.shift)

        if tool == .select, let m = move {
            var moved = m.original
            moved.annotations[m.index] = m.original.annotations[m.index].offsetBy(dx: p.x - m.start.x, dy: p.y - m.start.y)
            state = moved
            move?.moved = true
            needsDisplay = true
            return
        }

        guard let start = dragStart else { return }
        let end = shift ? constrained(from: start, to: p) : p
        switch tool {
        case .measure:
            measureDrag = CGRect(corner: start, corner: end)
        case .crop:
            draftCrop = CGRect(corner: start, corner: end)
        case .pen:
            if let last = penPoints.last, hypot(p.x - last.x, p.y - last.y) * zoom >= 1 {
                penPoints.append(p)
                draft = makeAnnotation(.pen(penPoints))
            }
        case .select, .text, .step:
            break
        default:
            draft = annotation(from: start, to: end)
        }
        needsDisplay = true
    }

    override func mouseUp(with event: NSEvent) {
        if let split { return splitMouseUp(convert(event.locationInWindow, from: nil), split) }
        defer {
            dragStart = nil
            draft = nil
            needsDisplay = true
        }

        switch tool {
        case .select:
            if let m = move {
                move = nil
                if m.moved {
                    let moved = state
                    state = m.original
                    commit(moved, actionName: "Move", select: m.index)
                }
            }

        case .measure:
            if let m = measureDrag, m.width < 2 || m.height < 2 { measureDrag = nil }

        case .crop:
            guard let crop = draftCrop else { return }
            draftCrop = nil
            let clipped = crop.intersection(region).integral
            guard clipped.width >= 8, clipped.height >= 8 else { return }
            var next = state
            next.crop = clipped
            commit(next, actionName: "Crop")
            tool = .select
            onToolChangedByKey?(.select)

        default:
            if let draft, !draft.isTiny { add(draft) }
        }
    }

    private func annotationIndex(at p: CGPoint) -> Int? {
        let tolerance = 6 / zoom
        return state.annotations.indices.reversed().first { state.annotations[$0].contains(p, tolerance: tolerance) }
    }

    /// Shift-drag: lines snap to 45°, boxes become squares.
    private func constrained(from s: CGPoint, to p: CGPoint) -> CGPoint {
        let dx = p.x - s.x, dy = p.y - s.y
        switch tool {
        case .arrow, .line:
            let step = CGFloat.pi / 4
            let angle = (atan2(dy, dx) / step).rounded() * step
            let length = hypot(dx, dy)
            return CGPoint(x: s.x + cos(angle) * length, y: s.y + sin(angle) * length)
        default:
            let side = max(abs(dx), abs(dy))
            return CGPoint(x: s.x + (dx < 0 ? -side : side), y: s.y + (dy < 0 ? -side : side))
        }
    }

    private func makeAnnotation(_ shape: Annotation.Shape) -> Annotation {
        Annotation(shape: shape, color: color, lineWidth: lineWidth, fontSize: fontSize)
    }

    private func annotation(from a: CGPoint, to b: CGPoint) -> Annotation {
        let rect = CGRect(corner: a, corner: b)
        let shape: Annotation.Shape = switch tool {
        case .line: .line(from: a, to: b)
        case .box: .box(rect)
        case .oval: .oval(rect)
        case .highlight: .highlight(rect)
        case .blur: .blur(rect)
        default: .arrow(from: a, to: b)
        }
        return makeAnnotation(shape)
    }

    // MARK: - Changes and undo

    /// Every change goes through here, so undo/redo covers all of them.
    private func commit(_ next: State, actionName: String, select: Int? = nil) {
        let previous = state
        state = next
        changeCount += 1
        selectedIndex = select.flatMap { $0 < next.annotations.count ? $0 : nil }
        undoManager?.registerUndo(withTarget: self) { view in
            MainActor.assumeIsolated { view.commit(previous, actionName: actionName) }
        }
        undoManager?.setActionName(actionName)
        if previous.crop != next.crop {
            zoomMode = .fit
            refit()
        }
        needsDisplay = true
    }

    private func add(_ annotation: Annotation) {
        var next = state
        next.annotations.append(annotation)
        commit(next, actionName: annotation.actionName)
    }

    private func deleteSelection() {
        guard let i = selectedIndex, i < state.annotations.count else { return }
        var next = state
        next.annotations.remove(at: i)
        commit(next, actionName: "Delete")
    }

    private func nudgeSelection(dx: CGFloat, dy: CGFloat) {
        guard let i = selectedIndex, i < state.annotations.count else { return }
        var next = state
        next.annotations[i] = next.annotations[i].offsetBy(dx: dx, dy: dy)
        commit(next, actionName: "Move", select: i)
    }

    private func toolDidChange() {
        commitText()
        if tool != .select { selectedIndex = nil }
        hoverPoint = nil
        measureDrag = nil
        draftCrop = nil
        window?.invalidateCursorRects(for: self)
        needsDisplay = true
    }

    /// A new size applies to the text being typed, or else to the selected item.
    private func sizeDidChange() {
        if let field = textField {
            textFontSize = fontSize
            field.font = NSFont.systemFont(ofSize: textFontSize * zoom, weight: .semibold)
            field.frame.size.height = ceil(textFontSize * zoom * 1.35)
            return
        }
        guard let i = selectedIndex, i < state.annotations.count else { return }
        var next = state
        next.annotations[i].lineWidth = lineWidth
        next.annotations[i].fontSize = fontSize
        commit(next, actionName: "Size", select: i)
    }

    private func colorDidChange() {
        textField?.textColor = color
        guard let i = selectedIndex, i < state.annotations.count, textField == nil else { return }
        var next = state
        next.annotations[i].color = color
        commit(next, actionName: "Color", select: i)
    }

    // MARK: - Text

    private func beginText(at imagePoint: CGPoint, editing index: Int? = nil, initial: String = "") {
        textOrigin = imagePoint
        editingIndex = index
        let existing = index.map { state.annotations[$0] }
        textFontSize = existing?.fontSize ?? fontSize
        let shownSize = textFontSize * zoom
        let field = NSTextField(string: initial)
        field.font = NSFont.systemFont(ofSize: shownSize, weight: .semibold)
        field.textColor = existing?.color ?? color
        field.isBordered = false
        field.drawsBackground = false
        field.focusRingType = .none
        field.placeholderString = "Type, then press Return"
        field.cell?.isScrollable = true
        field.cell?.wraps = false
        field.delegate = self
        field.target = self
        field.action = #selector(textFieldReturn(_:))

        // NSTextField insets its text by about 2pt, so shift the field to line the text up with the click.
        let origin = viewPoint(imagePoint)
        let height = ceil(shownSize * 1.35)
        let width = max(160, imageRect.maxX - origin.x)
        field.frame = NSRect(x: origin.x - 2, y: origin.y, width: width, height: height)
        addSubview(field)
        textField = field
        window?.makeFirstResponder(field)
        needsDisplay = true
    }

    @objc private func textFieldReturn(_ sender: NSTextField) {
        commitText()
    }

    func controlTextDidEndEditing(_ obj: Notification) {
        commitText()
    }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy commandSelector: Selector) -> Bool {
        if commandSelector == #selector(cancelOperation(_:)) { // Esc while typing: discard
            discardText()
            return true
        }
        return false
    }

    /// Turns the text being typed (if any) into an annotation.
    func commitText() {
        guard let field = textField else { return }
        textField = nil // clear first: removing focus calls back into controlTextDidEndEditing
        let string = field.stringValue
        let fieldColor = field.textColor ?? color
        let editing = editingIndex
        editingIndex = nil
        field.removeFromSuperview()
        window?.makeFirstResponder(self)

        let isEmpty = string.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        if let i = editing, i < state.annotations.count {
            var next = state
            if isEmpty {
                next.annotations.remove(at: i)
                commit(next, actionName: "Delete Text")
            } else if case let .text(old, _) = next.annotations[i].shape,
                      old != string || next.annotations[i].color != fieldColor || next.annotations[i].fontSize != textFontSize {
                next.annotations[i].shape = .text(string, at: textOrigin)
                next.annotations[i].color = fieldColor
                next.annotations[i].fontSize = textFontSize
                commit(next, actionName: "Edit Text", select: i)
            }
        } else if !isEmpty {
            add(Annotation(shape: .text(string, at: textOrigin), color: fieldColor, lineWidth: lineWidth, fontSize: textFontSize))
        }
        needsDisplay = true
    }

    private func discardText() {
        guard let field = textField else { return }
        textField = nil
        editingIndex = nil
        field.removeFromSuperview()
        window?.makeFirstResponder(self)
        needsDisplay = true
    }

    override func setFrameSize(_ newSize: NSSize) {
        commitText() // the text field's position would go stale
        super.setFrameSize(newSize)
    }

    // MARK: - Keys

    override func keyDown(with event: NSEvent) {
        if split != nil {
            switch event.keyCode {
            case 53: onSplitKey?(false)      // Esc
            case 36, 76: onSplitKey?(true)   // Return, Enter
            default: super.keyDown(with: event)
            }
            return
        }
        let plain = event.modifierFlags.intersection([.command, .control, .option]).isEmpty
        let step: CGFloat = event.modifierFlags.contains(.shift) ? 10 : 1
        switch event.keyCode {
        case 53: // Esc
            if selectedIndex != nil {
                selectedIndex = nil
                needsDisplay = true
            } else {
                onEscape?()
            }
        case 51, 117: deleteSelection()              // Delete, Forward Delete
        case 123 where selectedIndex != nil: nudgeSelection(dx: -step, dy: 0)
        case 124 where selectedIndex != nil: nudgeSelection(dx: step, dy: 0)
        case 125 where selectedIndex != nil: nudgeSelection(dx: 0, dy: step)
        case 126 where selectedIndex != nil: nudgeSelection(dx: 0, dy: -step)
        default:
            if plain, let key = event.charactersIgnoringModifiers, key == "[" || key == "]" {
                size = key == "[" ? size.smaller : size.larger
                onSizeChangedByKey?(size)
            } else if plain, let key = event.charactersIgnoringModifiers?.lowercased(),
               let picked = Tool.allCases.first(where: { $0.key == key }) {
                tool = picked
                onToolChangedByKey?(picked)
            } else {
                super.keyDown(with: event)
            }
        }
    }

    // MARK: - Output

    func renderFinalImage() -> CGImage? {
        commitText()
        return renderer.export(state.annotations, region: region)
    }

    /// The (cropped) screenshot without annotations, for text recognition.
    var plainImage: CGImage {
        renderer.cgImage.cropping(to: region.integral) ?? renderer.cgImage
    }
}
