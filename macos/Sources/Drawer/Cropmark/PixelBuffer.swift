import CoreGraphics
import Foundation

/// Direct access to an image's pixel colors (sRGB, top-left origin).
/// Used by the ruler (finding edges) and the color picker.
final class PixelBuffer {
    let width: Int
    let height: Int
    private var data: [UInt8]

    init?(_ image: CGImage) {
        width = image.width
        height = image.height
        data = [UInt8](repeating: 0, count: width * height * 4)
        let w = width, h = height
        let ok = data.withUnsafeMutableBytes { buffer -> Bool in
            guard let ctx = CGContext(data: buffer.baseAddress, width: w, height: h, bitsPerComponent: 8,
                                      bytesPerRow: w * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
            else { return false }
            ctx.draw(image, in: CGRect(x: 0, y: 0, width: w, height: h))
            return true
        }
        if !ok { return nil }
    }

    struct RGB: Equatable {
        let r: UInt8, g: UInt8, b: UInt8

        var hex: String { String(format: "#%02X%02X%02X", r, g, b) }

        func isClose(to other: RGB, tolerance: Int) -> Bool {
            abs(Int(r) - Int(other.r)) <= tolerance
                && abs(Int(g) - Int(other.g)) <= tolerance
                && abs(Int(b) - Int(other.b)) <= tolerance
        }
    }

    func color(x: Int, y: Int) -> RGB {
        let cx = min(max(x, 0), width - 1), cy = min(max(y, 0), height - 1)
        let i = (cy * width + cx) * 4
        return RGB(r: data[i], g: data[i + 1], b: data[i + 2])
    }

    /// The pixel as 0xRRGGBBAA (premultiplied), for counting colors.
    func rgba(x: Int, y: Int) -> UInt32 {
        let cx = min(max(x, 0), width - 1), cy = min(max(y, 0), height - 1)
        let i = (cy * width + cx) * 4
        return UInt32(data[i]) << 24 | UInt32(data[i + 1]) << 16 | UInt32(data[i + 2]) << 8 | UInt32(data[i + 3])
    }

    /// Every pixel's luminance (0–255), row by row: `[y * width + x]`. Split Rows reads these.
    func luma() -> [Int32] {
        var out = [Int32](repeating: 0, count: width * height)
        data.withUnsafeBufferPointer { d in
            for i in 0..<(width * height) {
                out[i] = (Int32(d[i * 4]) * 299 + Int32(d[i * 4 + 1]) * 587 + Int32(d[i * 4 + 2]) * 114) / 1000
            }
        }
        return out
    }

    /// From (x, y), how far the same color continues in each direction.
    /// Returns inclusive pixel bounds — the ruler's "distance to the nearest edge".
    func span(x: Int, y: Int, tolerance: Int = 12) -> (left: Int, right: Int, top: Int, bottom: Int) {
        let base = color(x: x, y: y)
        var left = x, right = x, top = y, bottom = y
        while left > 0, color(x: left - 1, y: y).isClose(to: base, tolerance: tolerance) { left -= 1 }
        while right < width - 1, color(x: right + 1, y: y).isClose(to: base, tolerance: tolerance) { right += 1 }
        while top > 0, color(x: x, y: top - 1).isClose(to: base, tolerance: tolerance) { top -= 1 }
        while bottom < height - 1, color(x: x, y: bottom + 1).isClose(to: base, tolerance: tolerance) { bottom += 1 }
        return (left, right, top, bottom)
    }
}
