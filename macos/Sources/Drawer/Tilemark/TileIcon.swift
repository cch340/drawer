import AppKit

/// A small picture of each layout for the menu and Settings: a screen with the window's part filled.
@MainActor
enum TileIcon {
    static func image(_ action: TileAction) -> NSImage {
        let symbol: String? = switch action {
        case .nextDisplay: "arrow.right.to.line"
        case .previousDisplay: "arrow.left.to.line"
        case .restore: "arrow.uturn.backward"
        default: nil
        }
        if let symbol, let image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil) { return image }

        let part = action.part() ?? CGRect(x: 0.25, y: 0.25, width: 0.5, height: 0.5) // center
        let image = NSImage(size: NSSize(width: 18, height: 13), flipped: true) { bounds in
            NSColor.black.set()
            let outline = NSBezierPath(roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5), xRadius: 2.5, yRadius: 2.5)
            outline.lineWidth = 1
            outline.stroke()
            let inner = bounds.insetBy(dx: 2, dy: 2)
            NSBezierPath(roundedRect: CGRect(x: inner.minX + part.minX * inner.width, y: inner.minY + part.minY * inner.height,
                                             width: part.width * inner.width, height: part.height * inner.height),
                         xRadius: 1, yRadius: 1).fill()
            return true
        }
        image.isTemplate = true
        return image
    }
}
