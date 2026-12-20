import AppKit
import SwiftUI

/// Cropmark's visual language: one accent color (process-ink magenta unless changed in
/// Settings → Appearance), macOS glass for panels, and printer's crop marks wherever
/// something is being framed.
enum Brand {
    /// Process-ink magenta, #E0218A: the default accent, and one of the annotation colors.
    static let magenta = NSColor(srgbRed: 0xE0 / 255, green: 0x21 / 255, blue: 0x8A / 255, alpha: 1)

    /// The accent for Cropmark's own controls and marks (selection, crop marks, the Copy button).
    /// Not for annotations: those keep the color the user drew them in.
    @MainActor static var accentColor: NSColor { Preferences.shared.accent.color }
    @MainActor static var accent: Color { Color(nsColor: accentColor) }

    /// Annotation colors offered in the editor.
    static let palette: [NSColor] = [
        .systemRed, .systemOrange, .systemYellow, .systemGreen, .systemBlue, magenta, .black, .white,
    ]
    static let paletteNames = ["Red", "Orange", "Yellow", "Green", "Blue", "Magenta", "Black", "White"]

    /// Menu bar icon: a chest of two drawers (the same drawing as Drawer's tray icon on
    /// Windows). A template image, so macOS tints it.
    static func menuBarImage() -> NSImage {
        let image = NSImage(size: NSSize(width: 18, height: 18), flipped: true) { _ in
            NSColor.black.setStroke()
            let chest = NSBezierPath(roundedRect: NSRect(x: 2.5, y: 2.5, width: 13, height: 13), xRadius: 1.6, yRadius: 1.6)
            chest.lineWidth = 1.4
            chest.stroke()
            let divider = NSBezierPath()
            divider.move(to: NSPoint(x: 2.5, y: 9))
            divider.line(to: NSPoint(x: 15.5, y: 9))
            divider.lineWidth = 1.4
            divider.stroke()
            let handles = NSBezierPath()
            for y in [5.75, 12.25] {
                handles.move(to: NSPoint(x: 7.25, y: y))
                handles.line(to: NSPoint(x: 10.75, y: y))
            }
            handles.lineWidth = 1.8
            handles.lineCapStyle = .round
            handles.stroke()
            return true
        }
        image.isTemplate = true
        image.accessibilityDescription = "Drawer"
        return image
    }
}

/// Printer's crop marks: short lines just outside each corner of a rectangle,
/// continuing its edges, the way a print shows where to cut.
enum CropMarks {
    static func path(around rect: NSRect, length: CGFloat = 16, gap: CGFloat = 5) -> NSBezierPath {
        let path = NSBezierPath()
        for (x, dx) in [(rect.minX, -1.0), (rect.maxX, 1.0)] {
            for (y, dy) in [(rect.minY, -1.0), (rect.maxY, 1.0)] {
                path.move(to: NSPoint(x: x + dx * gap, y: y))
                path.line(to: NSPoint(x: x + dx * (gap + length), y: y))
                path.move(to: NSPoint(x: x, y: y + dy * gap))
                path.line(to: NSPoint(x: x, y: y + dy * (gap + length)))
            }
        }
        return path
    }

    /// Draws the marks with a dark halo so they read on light and dark backgrounds alike.
    static func draw(around rect: NSRect, color: NSColor = .white, lineWidth: CGFloat = 2,
                     length: CGFloat = 16, gap: CGFloat = 5) {
        let path = self.path(around: rect, length: length, gap: gap)
        path.lineCapStyle = .round
        NSColor.black.withAlphaComponent(0.45).setStroke()
        path.lineWidth = lineWidth + 2
        path.stroke()
        color.setStroke()
        path.lineWidth = lineWidth
        path.stroke()
    }
}

/// A dark capsule with white text, drawn directly (for overlays that redraw on every mouse move).
enum HUDLabel {
    static var attributes: [NSAttributedString.Key: Any] {
        [.font: NSFont.monospacedDigitSystemFont(ofSize: 12, weight: .semibold), .foregroundColor: NSColor.white]
    }

    static func size(of text: String) -> NSSize {
        let s = (text as NSString).size(withAttributes: attributes)
        return NSSize(width: s.width + 20, height: s.height + 8)
    }

    /// `center` is the capsule's center. Returns the capsule's frame.
    @discardableResult
    static func draw(_ text: String, centeredAt center: NSPoint, in bounds: NSRect) -> NSRect {
        let size = size(of: text)
        var frame = NSRect(x: center.x - size.width / 2, y: center.y - size.height / 2,
                           width: size.width, height: size.height)
        frame.origin.x = min(max(frame.minX, bounds.minX + 8), bounds.maxX - frame.width - 8)
        frame.origin.y = min(max(frame.minY, bounds.minY + 8), bounds.maxY - frame.height - 8)
        let capsule = NSBezierPath(roundedRect: frame, xRadius: frame.height / 2, yRadius: frame.height / 2)
        NSColor.black.withAlphaComponent(0.72).setFill()
        capsule.fill()
        NSColor.white.withAlphaComponent(0.18).setStroke()
        capsule.lineWidth = 0.5
        capsule.stroke()
        (text as NSString).draw(at: NSPoint(x: frame.minX + 10, y: frame.minY + 4), withAttributes: attributes)
        return frame
    }
}

// MARK: - SwiftUI glass

extension View {
    /// Liquid Glass on macOS 26 and later; a translucent material before that.
    @ViewBuilder
    func glass<S: Shape>(in shape: S) -> some View {
        if #available(macOS 26.0, *) {
            self.glassEffect(.regular, in: shape)
        } else {
            self.background(.regularMaterial, in: shape)
                .overlay(shape.stroke(Color.white.opacity(0.18), lineWidth: 0.5))
        }
    }

    @ViewBuilder
    func glassButtonStyle(prominent: Bool = false) -> some View {
        if #available(macOS 26.0, *) {
            if prominent { self.buttonStyle(.glassProminent) } else { self.buttonStyle(.glass) }
        } else {
            if prominent { self.buttonStyle(.borderedProminent) } else { self.buttonStyle(.bordered) }
        }
    }
}

/// A keyboard key, for hints like "Esc  Cancel".
struct Keycap: View {
    let label: String

    var body: some View {
        Text(label)
            .font(.system(size: 11, weight: .semibold))
            .padding(.horizontal, 6)
            .padding(.vertical, 2)
            .background(RoundedRectangle(cornerRadius: 5, style: .continuous).fill(Color.primary.opacity(0.10)))
            .overlay(RoundedRectangle(cornerRadius: 5, style: .continuous).stroke(Color.primary.opacity(0.25), lineWidth: 0.5))
    }
}
