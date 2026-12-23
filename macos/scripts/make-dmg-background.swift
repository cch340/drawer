// Draws the picture behind the icons in the installer's window, for normal and Retina screens.
// Usage (from macos/): swift scripts/make-dmg-background.swift   → dmg/background.tiff
// The icons' places are in dmg/settings.py: keep the two in step.
import AppKit

// Finder's tab and path bars, for people who have them on, hide up to 100 of the window's height:
// everything has to be in the top 420.
let size = NSSize(width: 640, height: 530)

func text(_ string: String, _ font: NSFont, _ gray: CGFloat, top: CGFloat, height: CGFloat) {
    let style = NSMutableParagraphStyle()
    style.alignment = .center
    style.lineSpacing = 3
    let attributes: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: NSColor(white: gray, alpha: 1), .paragraphStyle: style]
    (string as NSString).draw(in: NSRect(x: 60, y: size.height - top - height, width: size.width - 120, height: height), withAttributes: attributes)
}

func picture(scale: CGFloat) -> NSBitmapImageRep {
    let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: Int(size.width * scale), pixelsHigh: Int(size.height * scale), bitsPerSample: 8,
                               samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    rep.size = size
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    NSColor(srgbRed: 0.965, green: 0.965, blue: 0.975, alpha: 1).setFill()
    NSRect(origin: .zero, size: size).fill()

    text("Drag Drawer to Applications", .systemFont(ofSize: 21, weight: .semibold), 0.13, top: 26, height: 30)

    // From Drawer to Applications.
    let arrow = NSBezierPath(), y = size.height - 160
    arrow.move(to: NSPoint(x: 278, y: y)); arrow.line(to: NSPoint(x: 360, y: y))
    arrow.move(to: NSPoint(x: 344, y: y + 15)); arrow.line(to: NSPoint(x: 361, y: y)); arrow.line(to: NSPoint(x: 344, y: y - 15))
    arrow.lineWidth = 5
    arrow.lineCapStyle = .round
    arrow.lineJoinStyle = .round
    NSColor(srgbRed: 0xE0 / 255, green: 0x21 / 255, blue: 0x8A / 255, alpha: 1).setStroke()
    arrow.stroke()

    NSColor(white: 0, alpha: 0.05).setFill()
    NSBezierPath(roundedRect: NSRect(x: 40, y: size.height - 390, width: size.width - 80, height: 88), xRadius: 12, yRadius: 12).fill()
    text("The first time, macOS says it can’t check Drawer", .systemFont(ofSize: 13, weight: .semibold), 0.2, top: 314, height: 20)
    text("Click Done. Then open System Settings › Privacy & Security, scroll down to the message about Drawer, and click Open Anyway.",
         .systemFont(ofSize: 12.5), 0.3, top: 337, height: 44)
    NSGraphicsContext.restoreGraphicsState()
    return rep
}

let tiff = NSBitmapImageRep.representationOfImageReps(in: [picture(scale: 1), picture(scale: 2)], using: .tiff, properties: [.compressionMethod: NSNumber(value: NSBitmapImageRep.TIFFCompression.lzw.rawValue)])!
try tiff.write(to: URL(fileURLWithPath: "dmg/background.tiff"))
print("wrote dmg/background.tiff")
