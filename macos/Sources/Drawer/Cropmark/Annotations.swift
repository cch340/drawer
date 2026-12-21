import AppKit
import CoreImage

enum Tool: Int, CaseIterable {
    case select, arrow, line, box, oval, pen, highlight, text, step, blur, crop, measure

    /// The tools an editor can start with (Settings › Cropmark › Default tool): all but Crop and
    /// Ruler, which are for one-off jobs.
    static let starting: [Tool] = allCases.filter { $0 != .crop && $0 != .measure }

    /// Its name in the settings ("box"), which stays the same if the cases are reordered.
    var storedName: String { String(describing: self) }

    /// The starting tool stored as `name`; nil if there's none by that name.
    static func starting(named name: String?) -> Tool? {
        starting.first { $0.storedName == name }
    }

    var title: String {
        switch self {
        case .select: "Select"
        case .arrow: "Arrow"
        case .line: "Line"
        case .box: "Box"
        case .oval: "Oval"
        case .pen: "Pen"
        case .highlight: "Highlight"
        case .text: "Text"
        case .step: "Numbered step"
        case .blur: "Blur"
        case .crop: "Crop"
        case .measure: "Ruler"
        }
    }

    /// Single-key shortcut in the editor.
    var key: String {
        switch self {
        case .select: "v"
        case .arrow: "a"
        case .line: "l"
        case .box: "r"
        case .oval: "o"
        case .pen: "p"
        case .highlight: "h"
        case .text: "t"
        case .step: "n"
        case .blur: "b"
        case .crop: "c"
        case .measure: "m"
        }
    }

    var symbol: String {
        switch self {
        case .select: "cursorarrow"
        case .arrow: "arrow.up.right"
        case .line: "line.diagonal"
        case .box: "rectangle"
        case .oval: "circle"
        case .pen: "scribble"
        case .highlight: "highlighter"
        case .text: "textformat"
        case .step: "1.circle"
        case .blur: "checkerboard.rectangle"
        case .crop: "crop"
        case .measure: "ruler"
        }
    }
}

/// How thick lines are and how big text and numbered steps are. Sizes are in points.
enum StrokeSize: Int, CaseIterable {
    case small, medium, large, extraLarge

    var title: String {
        switch self {
        case .small: "Small"
        case .medium: "Medium"
        case .large: "Large"
        case .extraLarge: "Extra large"
        }
    }

    var lineWidth: CGFloat { [2, 3, 5, 8][rawValue] }
    var fontSize: CGFloat { [14, 20, 28, 40][rawValue] }
    /// Diameter of the preview dot in the palette.
    var dot: CGFloat { [5, 8, 11, 15][rawValue] }

    var smaller: StrokeSize { StrokeSize(rawValue: rawValue - 1) ?? self }
    var larger: StrokeSize { StrokeSize(rawValue: rawValue + 1) ?? self }
}

/// Everything is stored in image pixels with a top-left origin, so the same
/// annotation renders identically on screen (scaled) and in the exported PNG.
struct Annotation {
    enum Shape {
        case arrow(from: CGPoint, to: CGPoint)
        case line(from: CGPoint, to: CGPoint)
        case box(CGRect)
        case oval(CGRect)
        case highlight(CGRect)
        case pen([CGPoint])
        case text(String, at: CGPoint)
        case step(at: CGPoint)
        case blur(CGRect)
    }

    var shape: Shape
    var color: NSColor
    var lineWidth: CGFloat
    var fontSize: CGFloat

    var stepRadius: CGFloat { fontSize * 0.8 }

    var actionName: String {
        switch shape {
        case .arrow: "Arrow"
        case .line: "Line"
        case .box: "Box"
        case .oval: "Oval"
        case .highlight: "Highlight"
        case .pen: "Pen"
        case .text: "Text"
        case .step: "Step"
        case .blur: "Blur"
        }
    }

    /// Too small to be intentional (a click rather than a drag).
    var isTiny: Bool {
        switch shape {
        case let .arrow(a, b), let .line(a, b): hypot(b.x - a.x, b.y - a.y) < 4
        case let .box(r), let .oval(r), let .highlight(r), let .blur(r): r.width < 4 || r.height < 4
        case let .pen(points): points.count < 2
        case let .text(s, _): s.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        case .step: false
        }
    }

    static func textAttributes(fontSize: CGFloat, color: NSColor) -> [NSAttributedString.Key: Any] {
        [.font: NSFont.systemFont(ofSize: fontSize, weight: .semibold), .foregroundColor: color]
    }

    /// The area the annotation covers, for the selection outline.
    var bounds: CGRect {
        switch shape {
        case let .arrow(a, b), let .line(a, b):
            return CGRect(corner: a, corner: b).insetBy(dx: -lineWidth * 2, dy: -lineWidth * 2)
        case let .box(r), let .oval(r), let .highlight(r), let .blur(r):
            return r
        case let .pen(points):
            let xs = points.map(\.x), ys = points.map(\.y)
            guard let minX = xs.min(), let maxX = xs.max(), let minY = ys.min(), let maxY = ys.max() else { return .zero }
            return CGRect(x: minX, y: minY, width: maxX - minX, height: maxY - minY)
                .insetBy(dx: -lineWidth, dy: -lineWidth)
        case let .text(s, origin):
            let size = (s as NSString).size(withAttributes: Self.textAttributes(fontSize: fontSize, color: color))
            return CGRect(origin: origin, size: size)
        case let .step(center):
            return CGRect(x: center.x - stepRadius, y: center.y - stepRadius, width: stepRadius * 2, height: stepRadius * 2)
        }
    }

    /// Whether a click at `p` (image pixels) lands on this annotation.
    func contains(_ p: CGPoint, tolerance: CGFloat) -> Bool {
        switch shape {
        case let .arrow(a, b), let .line(a, b):
            return distance(from: p, toSegment: a, b) <= lineWidth / 2 + tolerance
        case let .pen(points):
            return zip(points, points.dropFirst()).contains { distance(from: p, toSegment: $0, $1) <= lineWidth / 2 + tolerance }
        case let .step(center):
            return hypot(p.x - center.x, p.y - center.y) <= stepRadius + tolerance
        default:
            return bounds.insetBy(dx: -tolerance, dy: -tolerance).contains(p)
        }
    }

    func offsetBy(dx: CGFloat, dy: CGFloat) -> Annotation {
        func move(_ p: CGPoint) -> CGPoint { CGPoint(x: p.x + dx, y: p.y + dy) }
        var copy = self
        switch shape {
        case let .arrow(a, b): copy.shape = .arrow(from: move(a), to: move(b))
        case let .line(a, b): copy.shape = .line(from: move(a), to: move(b))
        case let .box(r): copy.shape = .box(r.offsetBy(dx: dx, dy: dy))
        case let .oval(r): copy.shape = .oval(r.offsetBy(dx: dx, dy: dy))
        case let .highlight(r): copy.shape = .highlight(r.offsetBy(dx: dx, dy: dy))
        case let .blur(r): copy.shape = .blur(r.offsetBy(dx: dx, dy: dy))
        case let .pen(points): copy.shape = .pen(points.map(move))
        case let .text(s, origin): copy.shape = .text(s, at: move(origin))
        case let .step(center): copy.shape = .step(at: move(center))
        }
        return copy
    }
}

private func distance(from p: CGPoint, toSegment a: CGPoint, _ b: CGPoint) -> CGFloat {
    let dx = b.x - a.x, dy = b.y - a.y
    let lengthSquared = dx * dx + dy * dy
    guard lengthSquared > 0 else { return hypot(p.x - a.x, p.y - a.y) }
    let t = max(0, min(1, ((p.x - a.x) * dx + (p.y - a.y) * dy) / lengthSquared))
    return hypot(p.x - (a.x + t * dx), p.y - (a.y + t * dy))
}

extension CGRect {
    init(corner a: CGPoint, corner b: CGPoint) {
        self.init(x: min(a.x, b.x), y: min(a.y, b.y), width: abs(a.x - b.x), height: abs(a.y - b.y))
    }
}

/// Draws the screenshot and its annotations into the current (flipped) graphics
/// context, where one unit is one image pixel.
@MainActor
final class AnnotationRenderer {
    let cgImage: CGImage
    let pixelSize: NSSize
    private let baseImage: NSImage
    private var blurredImage: NSImage?

    init(cgImage: CGImage) {
        self.cgImage = cgImage
        pixelSize = NSSize(width: cgImage.width, height: cgImage.height)
        baseImage = NSImage(cgImage: cgImage, size: pixelSize)
    }

    func draw(_ annotations: [Annotation]) {
        let full = NSRect(origin: .zero, size: pixelSize)
        baseImage.draw(in: full, from: .zero, operation: .copy, fraction: 1, respectFlipped: true, hints: nil)
        var stepNumber = 0
        for annotation in annotations {
            if case .step = annotation.shape { stepNumber += 1 }
            draw(annotation, stepNumber: stepNumber)
        }
    }

    private func draw(_ a: Annotation, stepNumber: Int) {
        switch a.shape {
        case let .arrow(from, to):
            drawArrow(from: from, to: to, width: a.lineWidth, color: a.color)

        case let .line(from, to):
            a.color.setStroke()
            let path = NSBezierPath()
            path.move(to: from)
            path.line(to: to)
            path.lineWidth = a.lineWidth
            path.lineCapStyle = .round
            path.stroke()

        case let .box(rect):
            a.color.setStroke()
            let path = NSBezierPath(roundedRect: rect, xRadius: a.lineWidth, yRadius: a.lineWidth)
            path.lineWidth = a.lineWidth
            path.stroke()

        case let .oval(rect):
            a.color.setStroke()
            let path = NSBezierPath(ovalIn: rect)
            path.lineWidth = a.lineWidth
            path.stroke()

        case let .highlight(rect):
            // Multiply keeps dark text dark while tinting the background, like a real marker.
            a.color.withAlphaComponent(0.45).setFill()
            rect.fill(using: .multiply)

        case let .pen(points):
            guard let first = points.first else { return }
            a.color.setStroke()
            let path = NSBezierPath()
            path.move(to: first)
            for point in points.dropFirst() { path.line(to: point) }
            path.lineWidth = a.lineWidth
            path.lineCapStyle = .round
            path.lineJoinStyle = .round
            path.stroke()

        case let .text(string, origin):
            (string as NSString).draw(at: origin, withAttributes: Annotation.textAttributes(fontSize: a.fontSize, color: a.color))

        case let .step(center):
            let r = a.stepRadius
            let circle = NSBezierPath(ovalIn: CGRect(x: center.x - r, y: center.y - r, width: r * 2, height: r * 2))
            a.color.setFill()
            circle.fill()
            NSColor.white.setStroke()
            circle.lineWidth = max(1, a.lineWidth * 0.5)
            circle.stroke()
            let label = "\(stepNumber)" as NSString
            let attributes: [NSAttributedString.Key: Any] = [
                .font: NSFont.systemFont(ofSize: r * 1.15, weight: .bold),
                .foregroundColor: NSColor.white,
            ]
            let size = label.size(withAttributes: attributes)
            label.draw(at: CGPoint(x: center.x - size.width / 2, y: center.y - size.height / 2), withAttributes: attributes)

        case let .blur(rect):
            guard let blurred = blurred() else { return }
            NSGraphicsContext.saveGraphicsState()
            NSBezierPath(rect: rect).addClip()
            blurred.draw(in: NSRect(origin: .zero, size: pixelSize), from: .zero, operation: .copy,
                         fraction: 1, respectFlipped: true, hints: nil)
            NSGraphicsContext.restoreGraphicsState()
        }
    }

    private func drawArrow(from a: CGPoint, to b: CGPoint, width w: CGFloat, color: NSColor) {
        let dx = b.x - a.x, dy = b.y - a.y
        let length = hypot(dx, dy)
        guard length > 0 else { return }
        let ux = dx / length, uy = dy / length

        let headLength = min(length, max(w * 4.5, 12))
        let headHalfWidth = headLength * 0.55
        let base = CGPoint(x: b.x - ux * headLength, y: b.y - uy * headLength)
        let left = CGPoint(x: base.x - uy * headHalfWidth, y: base.y + ux * headHalfWidth)
        let right = CGPoint(x: base.x + uy * headHalfWidth, y: base.y - ux * headHalfWidth)

        color.setStroke()
        color.setFill()

        // Stop the shaft inside the head so its round cap doesn't poke out of the tip.
        let shaftEnd = CGPoint(x: b.x - ux * headLength * 0.6, y: b.y - uy * headLength * 0.6)
        let shaft = NSBezierPath()
        shaft.move(to: a)
        shaft.line(to: shaftEnd)
        shaft.lineWidth = w
        shaft.lineCapStyle = .round
        shaft.stroke()

        let head = NSBezierPath()
        head.move(to: b)
        head.line(to: left)
        head.line(to: right)
        head.close()
        head.lineJoinStyle = .round
        head.lineWidth = w * 0.5
        head.fill()
        head.stroke()
    }

    /// A pixelated copy of the whole screenshot; blur boxes show a clipped piece of it.
    /// Pixelation (rather than a soft blur) keeps hidden text unreadable.
    private func blurred() -> NSImage? {
        if let blurredImage { return blurredImage }
        let input = CIImage(cgImage: cgImage)
        let block = max(8, min(pixelSize.width, 2400) / 120)
        let output = input.clampedToExtent()
            .applyingFilter("CIPixellate", parameters: [kCIInputScaleKey: block,
                                                        kCIInputCenterKey: CIVector(x: 0, y: 0)])
            .cropped(to: input.extent)
        guard let cg = CIContext().createCGImage(output, from: input.extent) else { return nil }
        let image = NSImage(cgImage: cg, size: pixelSize)
        blurredImage = image
        return image
    }

    /// Renders the final image at full resolution, cut to `region` (the crop).
    func export(_ annotations: [Annotation], region: CGRect) -> CGImage? {
        let r = region.integral
        let width = Int(r.width), height = Int(r.height)
        guard width > 0, height > 0 else { return nil }
        let space = (cgImage.colorSpace?.supportsOutput == true ? cgImage.colorSpace : nil)
            ?? CGColorSpace(name: CGColorSpace.sRGB)!
        guard let ctx = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
                                  space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        else { return nil }

        // Flip to top-left origin (matching how annotations are stored), then shift to the crop.
        ctx.translateBy(x: 0, y: CGFloat(height))
        ctx.scaleBy(x: 1, y: -1)
        ctx.translateBy(x: -r.minX, y: -r.minY)

        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(cgContext: ctx, flipped: true)
        draw(annotations)
        NSGraphicsContext.restoreGraphicsState()
        return ctx.makeImage()
    }
}
