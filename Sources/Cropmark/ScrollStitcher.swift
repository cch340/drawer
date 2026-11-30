import CoreGraphics
import Foundation

/// Builds one tall image from frames captured while the user scrolls down.
///
/// For each new frame it finds how far the content moved since the last accepted
/// frame, by comparing a compact "fingerprint" of every pixel row (the row squeezed
/// to 64 gray values). The bottom rows that are new get appended.
actor ScrollStitcher {
    enum Outcome: Sendable {
        case started
        case unchanged
        case added(Int)
        case lostTrack     // no convincing match: scrolled too far between frames, or scrolled up
        case full          // hit the height limit
    }

    static let maxHeight = 30_000
    private static let columns = 64

    private var strips: [CGImage] = []
    private var previousRows: [UInt8] = []
    private var frameWidth = 0
    private var frameHeight = 0
    private(set) var height = 0

    func add(_ frame: SendableImage) -> Outcome {
        let image = frame.cgImage
        guard let rows = Self.rowFingerprints(image) else { return .unchanged }

        if strips.isEmpty {
            guard let first = Self.copyRows(image, from: 0, count: image.height) else { return .unchanged }
            strips = [first]
            previousRows = rows
            frameWidth = image.width
            frameHeight = image.height
            height = image.height
            return .started
        }

        guard image.width == frameWidth, image.height == frameHeight else { return .unchanged }
        guard let shift = Self.bestShift(previous: previousRows, next: rows, height: frameHeight) else { return .lostTrack }
        if shift == 0 { return .unchanged }
        if height + shift > Self.maxHeight { return .full }

        guard let strip = Self.copyRows(image, from: frameHeight - shift, count: shift) else { return .unchanged }
        strips.append(strip)
        previousRows = rows
        height += shift
        return .added(shift)
    }

    /// Stacks all strips into the final image.
    func compose() -> SendableImage? {
        guard let first = strips.first else { return nil }
        let space = Self.colorSpace(for: first)
        guard let ctx = CGContext(data: nil, width: frameWidth, height: height, bitsPerComponent: 8, bytesPerRow: 0,
                                  space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        else { return nil }
        var top = 0
        for strip in strips {
            // Core Graphics counts y from the bottom.
            ctx.draw(strip, in: CGRect(x: 0, y: height - top - strip.height, width: frameWidth, height: strip.height))
            top += strip.height
        }
        return ctx.makeImage().map(SendableImage.init)
    }

    // MARK: - Matching

    /// One gray value per column, `columns` per row, for every row of the image.
    static func rowFingerprints(_ image: CGImage) -> [UInt8]? {
        let h = image.height
        var data = [UInt8](repeating: 0, count: columns * h)
        let ok = data.withUnsafeMutableBytes { buffer -> Bool in
            guard let ctx = CGContext(data: buffer.baseAddress, width: columns, height: h, bitsPerComponent: 8,
                                      bytesPerRow: columns, space: CGColorSpaceCreateDeviceGray(),
                                      bitmapInfo: CGImageAlphaInfo.none.rawValue)
            else { return false }
            ctx.interpolationQuality = .high // averages each row's pixels into the 64 columns
            ctx.draw(image, in: CGRect(x: 0, y: 0, width: columns, height: h))
            return true
        }
        return ok ? data : nil
    }

    /// The downward scroll distance (in pixel rows) that best lines up `next` with `previous`,
    /// or nil if nothing lines up well. 0 means the content didn't move.
    static func bestShift(previous: [UInt8], next: [UInt8], height h: Int) -> Int? {
        let c = columns
        let minOverlap = max(h / 5, 12)
        guard h > minOverlap, previous.count == next.count else { return nil }

        var bestShift = -1
        var bestScore = Double.greatestFiniteMagnitude
        previous.withUnsafeBufferPointer { a in
            next.withUnsafeBufferPointer { b in
                for shift in 0...(h - minOverlap) {
                    let overlap = h - shift
                    let rowStep = max(1, overlap / 240) // sample up to ~240 rows per candidate
                    var total = 0
                    var count = 0
                    var i = 0
                    while i < overlap {
                        // After scrolling down by `shift`, row i of the new frame shows
                        // what row i + shift of the previous frame showed.
                        let ra = (i + shift) * c, rb = i * c
                        for k in 0..<c {
                            let d = Int(a[ra + k]) - Int(b[rb + k])
                            total += d < 0 ? -d : d
                        }
                        count += c
                        i += rowStep
                    }
                    let score = Double(total) / Double(count)
                    if score < bestScore {
                        bestScore = score
                        bestShift = shift
                    }
                }
            }
        }
        // Average difference per gray value, out of 255. Real matches are near 0.
        return bestScore <= 4 ? bestShift : nil
    }

    // MARK: - Helpers

    /// Copies a band of rows into its own image, so it doesn't keep the whole frame in memory.
    private static func copyRows(_ image: CGImage, from y: Int, count: Int) -> CGImage? {
        guard count > 0, let band = image.cropping(to: CGRect(x: 0, y: y, width: image.width, height: count)),
              let ctx = CGContext(data: nil, width: band.width, height: band.height, bitsPerComponent: 8, bytesPerRow: 0,
                                  space: colorSpace(for: image), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        else { return nil }
        ctx.draw(band, in: CGRect(x: 0, y: 0, width: band.width, height: band.height))
        return ctx.makeImage()
    }

    private static func colorSpace(for image: CGImage) -> CGColorSpace {
        if let space = image.colorSpace, space.supportsOutput { return space }
        return CGColorSpace(name: CGColorSpace.sRGB)!
    }
}
