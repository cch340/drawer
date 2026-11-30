// Draws the Cropmark app icon and writes Resources/AppIcon.icns.
// Usage: swift scripts/make-icon.swift            (run from the project folder)
//
// Design: a sheet of cool paper-white with a magenta print on it, and printer's
// crop marks (the thin lines that show where to cut) at the print's corners.
import AppKit

let magentaTop = NSColor(srgbRed: 0.93, green: 0.24, blue: 0.61, alpha: 1)    // #EC3D9B
let magentaBottom = NSColor(srgbRed: 0.78, green: 0.07, blue: 0.48, alpha: 1) // #C8137A
let ink = NSColor(srgbRed: 0.11, green: 0.11, blue: 0.13, alpha: 1)           // #1C1C21
let paperTop = NSColor(srgbRed: 1.00, green: 1.00, blue: 1.00, alpha: 1)
let paperBottom = NSColor(srgbRed: 0.89, green: 0.90, blue: 0.93, alpha: 1)   // #E3E6EE

/// Apple-style rounded square (a superellipse), on the standard 1024 grid: 824 × 824 at (100, 100).
func squircle(in rect: CGRect, exponent n: CGFloat = 5) -> NSBezierPath {
    let path = NSBezierPath()
    let a = rect.width / 2, b = rect.height / 2
    let cx = rect.midX, cy = rect.midY
    for i in 0...720 {
        let t = CGFloat(i) / 720 * 2 * .pi
        let c = cos(t), s = sin(t)
        let x = cx + a * (c < 0 ? -1 : 1) * pow(abs(c), 2 / n)
        let y = cy + b * (s < 0 ? -1 : 1) * pow(abs(s), 2 / n)
        i == 0 ? path.move(to: CGPoint(x: x, y: y)) : path.line(to: CGPoint(x: x, y: y))
    }
    path.close()
    return path
}

func drawIcon(pixels: Int) -> NSBitmapImageRep {
    let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: pixels, pixelsHigh: pixels, bitsPerSample: 8,
                               samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
                               bytesPerRow: 0, bitsPerPixel: 0)!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    let s = CGFloat(pixels) / 1024
    let transform = NSAffineTransform()
    transform.scale(by: s)
    transform.concat()

    // Paper sheet with a soft drop shadow.
    let body = squircle(in: CGRect(x: 100, y: 100, width: 824, height: 824))
    NSGraphicsContext.saveGraphicsState()
    let shadow = NSShadow()
    shadow.shadowColor = NSColor.black.withAlphaComponent(0.30)
    shadow.shadowOffset = NSSize(width: 0, height: -10 * s)
    shadow.shadowBlurRadius = 24 * s
    shadow.set()
    paperBottom.setFill()
    body.fill()
    NSGraphicsContext.restoreGraphicsState()
    NSGradient(starting: paperTop, ending: paperBottom)!.draw(in: body, angle: -90)

    // The print.
    let print = CGRect(x: 292, y: 362, width: 440, height: 330)
    let printPath = NSBezierPath(roundedRect: print, xRadius: 12, yRadius: 12)
    NSGradient(starting: magentaTop, ending: magentaBottom)!.draw(in: printPath, angle: -90)

    // Crop marks: short lines just outside each corner, continuing the print's edges.
    // Thicker at small sizes so they stay visible.
    let lineWidth = min(40, max(16, 1.3 / s))
    let gap: CGFloat = 28, length: CGFloat = 96
    let marks = NSBezierPath()
    for (x, dx) in [(print.minX, -1.0), (print.maxX, 1.0)] {
        for (y, dy) in [(print.minY, -1.0), (print.maxY, 1.0)] {
            marks.move(to: CGPoint(x: x + dx * gap, y: y))
            marks.line(to: CGPoint(x: x + dx * (gap + length), y: y))
            marks.move(to: CGPoint(x: x, y: y + dy * gap))
            marks.line(to: CGPoint(x: x, y: y + dy * (gap + length)))
        }
    }
    marks.lineWidth = lineWidth
    marks.lineCapStyle = .butt
    ink.setStroke()
    marks.stroke()

    NSGraphicsContext.restoreGraphicsState()
    return rep
}

let root = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
let iconset = FileManager.default.temporaryDirectory.appendingPathComponent("AppIcon.iconset")
try? FileManager.default.removeItem(at: iconset)
try FileManager.default.createDirectory(at: iconset, withIntermediateDirectories: true)

for base in [16, 32, 128, 256, 512] {
    for scale in [1, 2] {
        let pixels = base * scale
        let name = scale == 1 ? "icon_\(base)x\(base).png" : "icon_\(base)x\(base)@2x.png"
        let png = drawIcon(pixels: pixels).representation(using: .png, properties: [:])!
        try png.write(to: iconset.appendingPathComponent(name))
    }
}
// A large preview next to the icns, for looking at the design.
try drawIcon(pixels: 1024).representation(using: .png, properties: [:])!
    .write(to: root.appendingPathComponent("Resources/AppIcon-preview.png"))

let iconutil = Process()
iconutil.executableURL = URL(fileURLWithPath: "/usr/bin/iconutil")
iconutil.arguments = ["-c", "icns", iconset.path, "-o", root.appendingPathComponent("Resources/AppIcon.icns").path]
try iconutil.run()
iconutil.waitUntilExit()
print(iconutil.terminationStatus == 0 ? "Wrote Resources/AppIcon.icns" : "iconutil failed")
