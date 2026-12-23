import Foundation

/// Writes a GIF, frame by frame. After the first frame only what changed is kept, the rest being
/// see-through: ImageIO writes every frame whole, which makes screen recordings many times bigger.
final class GifWriter {
    /// Colors this close to what's already shown stay as they are: video is never quite still.
    private static let same = 4

    let width, height: Int
    /// Bytes written so far.
    private(set) var bytes = 0
    private let write: (Data) throws -> Void
    /// What's on the screen after the last frame (BGRA).
    private var shown: [UInt8]
    private var started = false
    /// The frame that waits to learn how long it lasts, and when it starts, in hundredths.
    private var waiting: (frame: Data, control: Int, start: Int)?

    init(width: Int, height: Int, write: @escaping (Data) throws -> Void) throws {
        self.width = width
        self.height = height
        self.write = write
        shown = [UInt8](repeating: 0, count: width * height * 4)
        var head = Data("GIF89a".utf8)
        head.append(contentsOf: Self.short(width) + Self.short(height) + [0x70, 0, 0])
        // Plays again and again.
        head.append(contentsOf: [0x21, 0xFF, 0x0B] + Array("NETSCAPE2.0".utf8) + [3, 1, 0, 0, 0])
        try put(head)
    }

    private static func short(_ n: Int) -> [UInt8] { [UInt8(n & 255), UInt8(n >> 8 & 255)] }

    private func put(_ data: Data) throws {
        bytes += data.count
        try write(data)
    }

    /// As if this picture were shown already (for working out what a change costs).
    func startFrom(_ pixels: UnsafePointer<UInt8>, rowBytes: Int) {
        shown.withUnsafeMutableBufferPointer { shown in
            for y in 0..<height { memcpy(shown.baseAddress! + y * width * 4, pixels + y * rowBytes, width * 4) }
        }
        started = true
    }

    /// Adds what changed since the last frame. `pixels`: BGRA. `at`: when it starts, in
    /// hundredths of a second.
    func add(_ pixels: UnsafePointer<UInt8>, rowBytes: Int, at: Int) throws {
        let first = !started
        started = true
        var left = width, top = height, right = 0, bottom = 0
        var changed = [Bool](repeating: first, count: width * height)
        shown.withUnsafeBufferPointer { shown in
            changed.withUnsafeMutableBufferPointer { changed in
                for y in 0..<height {
                    let row = pixels + y * rowBytes, old = shown.baseAddress! + y * width * 4
                    for x in 0..<width {
                        let i = x * 4
                        let differs = first || abs(Int(row[i]) - Int(old[i])) > Self.same || abs(Int(row[i + 1]) - Int(old[i + 1])) > Self.same
                            || abs(Int(row[i + 2]) - Int(old[i + 2])) > Self.same
                        guard differs else { continue }
                        changed[y * width + x] = true
                        if x < left { left = x }
                        if x >= right { right = x + 1 }
                        if y < top { top = y }
                        bottom = y + 1
                    }
                }
            }
        }
        guard right > left else { return } // nothing did: the last frame lasts longer
        let w = right - left, h = bottom - top
        // Blue, green, red; -1 for see-through.
        var colors = [Int32](repeating: -1, count: w * h)
        colors.withUnsafeMutableBufferPointer { colors in
            shown.withUnsafeMutableBufferPointer { shown in
                for y in 0..<h {
                    let row = pixels + (top + y) * rowBytes
                    for x in 0..<w where changed[(top + y) * width + left + x] {
                        let i = (left + x) * 4, o = ((top + y) * width + left + x) * 4
                        colors[y * w + x] = Int32(row[i]) | Int32(row[i + 1]) << 8 | Int32(row[i + 2]) << 16
                        shown[o] = row[i]; shown[o + 1] = row[i + 1]; shown[o + 2] = row[i + 2]
                    }
                }
            }
        }
        let (palette, indexes) = GifPalette.reduce(colors)
        try flush(until: at)
        // Kept on the screen when the next comes (disposal 1), with the last color see-through.
        var frame = Data([0x21, 0xF9, 4, 0x05, 0, 0, 255, 0, 0x2C])
        frame.append(contentsOf: Self.short(left) + Self.short(top) + Self.short(w) + Self.short(h) + [0x87])
        frame.append(contentsOf: palette)
        frame.append(8)
        frame.append(Self.compressed(indexes))
        waiting = (frame, 4, at)
    }

    /// Writes the frame that waits, which lasts until then.
    func flush(until: Int) throws {
        guard let (made, control, start) = waiting else { return }
        var frame = made
        waiting = nil
        // Browsers slow anything under 2 down to 10.
        let delay = Self.short(min(max(until - start, 2), 65_535))
        frame[control] = delay[0]
        frame[control + 1] = delay[1]
        try put(frame)
    }

    func finish(at: Int) throws {
        try flush(until: at)
        try put(Data([0x3B]))
    }

    /// LZW with 8-bit colors, in GIF's blocks of up to 255 bytes.
    private static func compressed(_ indexes: [UInt8]) -> Data {
        var out: [UInt8] = []
        out.reserveCapacity(indexes.count / 4 + 64)
        var bits: UInt32 = 0, held = 0
        let clear = 256, end = 257
        var next = 258, size = 9
        // A hash of (prefix, color) to its code.
        let slots = 5003
        var keys = [Int32](repeating: -1, count: slots), codes = [Int32](repeating: 0, count: slots)
        func emit(_ code: Int) {
            bits |= UInt32(code) << held
            held += size
            while held >= 8 {
                out.append(UInt8(bits & 255))
                bits >>= 8
                held -= 8
            }
        }
        emit(clear)
        var prefix = -1
        for color in indexes {
            guard prefix >= 0 else { prefix = Int(color); continue }
            let key = Int32(prefix << 8 | Int(color))
            var slot = (Int(color) << 4 ^ prefix) % slots
            while keys[slot] != -1, keys[slot] != key { slot = slot + 1 == slots ? 0 : slot + 1 }
            if keys[slot] == key { prefix = Int(codes[slot]); continue }
            emit(prefix)
            if next < 4096 {
                keys[slot] = key
                codes[slot] = Int32(next)
                if next == 1 << size { size += 1 }
                next += 1
            } else {
                emit(clear)
                for i in 0..<slots { keys[i] = -1 }
                next = 258
                size = 9
            }
            prefix = Int(color)
        }
        if prefix >= 0 {
            emit(prefix)
            // The reader adds a code after this one too, which may make its codes longer.
            if next == 1 << size, size < 12 { size += 1 }
        }
        emit(end)
        if held > 0 { out.append(UInt8(bits & 255)) }
        var blocks = Data(capacity: out.count + out.count / 255 + 2)
        for start in stride(from: 0, to: out.count, by: 255) {
            let part = out[start..<min(start + 255, out.count)]
            blocks.append(UInt8(part.count))
            blocks.append(contentsOf: part)
        }
        blocks.append(0)
        return blocks
    }
}

/// Picks up to 255 colors for a frame, and each pixel's number among them. 255 is see-through.
enum GifPalette {
    private struct Bin { var r = 0.0, g = 0.0, b = 0.0, n = 0.0 }

    private struct Box {
        var bins: [Int]
        var mean = SIMD3<Double>.zero
        /// The axis it's spread along most, and by how much in all.
        var axis = 0
        var spread = 0.0

        init(_ bins: [Int], _ all: [Bin], _ centers: [SIMD3<Double>]) {
            self.bins = bins
            var n = 0.0, sum = SIMD3<Double>.zero
            for i in bins { n += all[i].n; sum += centers[i] * all[i].n }
            mean = sum / max(n, 1)
            var square = SIMD3<Double>.zero
            for i in bins {
                let d = centers[i] - mean
                square += d * d * all[i].n
            }
            axis = square.x >= square.y && square.x >= square.z ? 0 : square.y >= square.z ? 1 : 2
            spread = square[axis]
        }
    }

    /// `colors`: 0xRRGGBB, or -1 for see-through. Returns 256 × RGB, and a number for each.
    static func reduce(_ colors: [Int32]) -> (palette: [UInt8], indexes: [UInt8]) {
        var palette = [UInt8](repeating: 0, count: 768)
        var indexes = [UInt8](repeating: 255, count: colors.count)

        // Few enough to keep exactly, as in most of what changes on a screen.
        var exact: [Int32: UInt8] = [:]
        var last: Int32 = -1, lastIndex: UInt8 = 255
        var fits = true
        for (i, color) in colors.enumerated() where color >= 0 {
            if color != last {
                if let known = exact[color] {
                    lastIndex = known
                } else {
                    if exact.count == 255 { fits = false; break }
                    lastIndex = UInt8(exact.count)
                    exact[color] = lastIndex
                }
                last = color
            }
            indexes[i] = lastIndex
        }
        if fits {
            for (color, index) in exact {
                for k in 0..<3 { palette[Int(index) * 3 + k] = UInt8(color >> (16 - 8 * Int32(k)) & 255) }
            }
            return (palette, indexes)
        }

        // Otherwise near colors count as one, and the most spread-out group is halved until
        // there are enough.
        var bins = [Bin](repeating: Bin(), count: 32_768)
        // In steps: the compiler on GitHub's machines gives up on it as one expression.
        func bin(_ c: Int32) -> Int {
            let r: Int32 = (c >> 19) & 31
            let g: Int32 = (c >> 11) & 31
            let b: Int32 = (c >> 3) & 31
            return Int((r << 10) | (g << 5) | b)
        }
        for color in colors where color >= 0 {
            let i = bin(color)
            bins[i].r += Double(color >> 16 & 255)
            bins[i].g += Double(color >> 8 & 255)
            bins[i].b += Double(color & 255)
            bins[i].n += 1
        }
        let centers = bins.map { SIMD3($0.r, $0.g, $0.b) / max($0.n, 1) }
        var boxes = [Box(bins.indices.filter { bins[$0].n > 0 }, bins, centers)]
        while boxes.count < 255, let widest = boxes.indices.max(by: { boxes[$0].spread < boxes[$1].spread }), boxes[widest].spread > 0 {
            let box = boxes[widest]
            let low = box.bins.filter { centers[$0][box.axis] <= box.mean[box.axis] }
            let high = box.bins.filter { centers[$0][box.axis] > box.mean[box.axis] }
            guard !low.isEmpty, !high.isEmpty else { boxes[widest].spread = 0; continue }
            boxes[widest] = Box(low, bins, centers)
            boxes.append(Box(high, bins, centers))
        }
        var number = [UInt8](repeating: 0, count: bins.count)
        for (i, box) in boxes.enumerated() {
            for b in box.bins { number[b] = UInt8(i) }
            for k in 0..<3 { palette[i * 3 + k] = UInt8(min(max(box.mean[k].rounded(), 0), 255)) }
        }
        for (i, color) in colors.enumerated() { indexes[i] = color < 0 ? 255 : number[bin(color)] }
        return (palette, indexes)
    }
}
