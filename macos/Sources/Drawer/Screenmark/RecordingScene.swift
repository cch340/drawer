import AppKit
@preconcurrency import AVFoundation
import CoreImage
import CoreText

/// What the person chose in the editor.
struct RecordingLook: Equatable, Sendable {
    enum Shape: CaseIterable, Sendable {
        /// The recording's own.
        case same, wide, square, tall

        var title: String {
            switch self {
            case .same: "Original"
            case .wide: "16:9"
            case .square: "Square"
            case .tall: "Vertical"
            }
        }

        /// The video's size for a recording of `size`.
        func size(for size: CGSize) -> CGSize {
            switch self {
            case .same: return size
            case .wide:
                let w = min(max(size.width, size.height * 16 / 9), 2560)
                let wide = max(w, 1280)
                return CGSize(width: RecordingLook.even(wide), height: RecordingLook.even(wide * 9 / 16))
            case .square: return CGSize(width: 1080, height: 1080)
            case .tall: return CGSize(width: 1080, height: 1920)
            }
        }
    }

    struct Background: Sendable {
        let name: String
        /// Two colors, from the top left to the bottom right.
        let from, to: Int
    }

    static let backgrounds = [
        Background(name: "Magenta", from: 0xE0218A, to: 0x6A1B9A),
        Background(name: "Ocean", from: 0x2E8BE8, to: 0x153E90),
        Background(name: "Mint", from: 0x3FC4A0, to: 0x126E82),
        Background(name: "Sunset", from: 0xFF9A56, to: 0xD93A6B),
        Background(name: "Slate", from: 0x5B677A, to: 0x252C38),
        Background(name: "Light", from: 0xF4F5F7, to: 0xD8DCE3),
        Background(name: "Black", from: 0x101012, to: 0x101012),
        Background(name: "White", from: 0xFFFFFF, to: 0xFFFFFF),
    ]

    var shape = Shape.same
    /// An index into `backgrounds`; nil for none (then there's no padding either).
    var background: Int?
    /// The gap around the recording, as part of the video's shorter side.
    var padding = 0.06
    /// How much bigger the pointer is than it was.
    var pointer = 1.5
    var smooth = true
    var clicks = true
    var keys = false
    var zooms: [RecordingZoom] = []

    /// Whether the video comes out as it was recorded.
    func isPlain(polished: Bool) -> Bool { shape == .same && background == nil && !polished }

    static func even(_ v: Double) -> Double { max(2, (v / 2).rounded(.down) * 2) }

    /// `size` made to fit in a square of `side`, in whole even pixels. Never made bigger.
    static func fit(_ size: CGSize, _ side: Double) -> CGSize {
        let scale = min(1, side / max(size.width, size.height))
        return CGSize(width: even((size.width * scale).rounded()), height: even((size.height * scale).rounded()))
    }

    static func color(_ rgb: Int) -> CGColor {
        CGColor(srgbRed: Double(rgb >> 16 & 255) / 255, green: Double(rgb >> 8 & 255) / 255, blue: Double(rgb & 255) / 255, alpha: 1)
    }
}

/// The ring around a click and the plate with a shortcut's keys: on the screen while recording,
/// and drawn by the editor for a polished recording.
enum RecordingMarks {
    /// How long a ring takes to open, and to fade once the button is up.
    static let ringOpens = 0.12, ringFades = 0.45
    static let ringSide = 72.0
    static let ringLine = 3.0
    /// Its radius when it appears, while it's held, and when it's gone.
    static let ringRadius = (start: 10.0, held: 18.0, end: 32.0)
    /// How long a shortcut stays, and its fade at the end.
    static let keysStay = 1.6, keysFade = 0.25

    static func context(_ width: Double, _ height: Double) -> CGContext? {
        CGContext(data: nil, width: max(Int(width.rounded(.up)), 1), height: max(Int(height.rounded(.up)), 1), bitsPerComponent: 8, bytesPerRow: 0,
                  space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
    }

    /// A ring `open` (0–1) of the way to its held size, `fade` (0–1) of the way to gone.
    static func ring(open: Double, fade: Double, scale: Double, color: CGColor) -> CGImage? {
        let side = ringSide * scale
        guard let ctx = context(side, side) else { return nil }
        let ease = 1 - (1 - fade) * (1 - fade)
        let r = ringRadius
        let radius = (r.start + (r.held - r.start) * open + (r.end - r.held) * ease) * scale
        let middle = Double(ctx.width) / 2
        let circle = CGRect(x: middle - radius, y: middle - radius, width: radius * 2, height: radius * 2)
        ctx.setAlpha(1 - fade)
        ctx.setFillColor(color.copy(alpha: 0.27) ?? color)
        ctx.fillEllipse(in: circle)
        ctx.setStrokeColor(color)
        ctx.setLineWidth(ringLine * scale)
        ctx.strokeEllipse(in: circle)
        return ctx.makeImage()
    }

    /// The keys one by one: "⌃⇧S" is ⌃, ⇧ and S; "Ctrl+Shift+S" (from Windows) goes by its plus signs.
    static func parts(_ keys: String) -> [String] {
        if keys.count > 1, keys.contains("+"), keys.first?.isLetter == true {
            var parts = keys.split(separator: "+").map(String.init)
            if keys.hasSuffix("+") { parts.append("+") }
            return parts
        }
        let modifiers = keys.prefix { "⌃⌥⇧⌘".contains($0) }
        let rest = keys.dropFirst(modifiers.count)
        return modifiers.map(String.init) + (rest.isEmpty ? [] : [String(rest)])
    }

    /// The keys of a shortcut on a dark plate, with "×2" when it's pressed again.
    static func plate(_ keys: String, times: Int, scale: Double) -> CGImage? {
        let font = CTFontCreateUIFontForLanguage(.emphasizedSystem, 18 * scale, nil) ?? CTFontCreateWithName("Helvetica-Bold" as CFString, 18 * scale, nil)
        func line(_ text: String, _ alpha: Double) -> CTLine {
            let attributes: [CFString: Any] = [kCTFontAttributeName: font, kCTForegroundColorAttributeName: CGColor(gray: 1, alpha: alpha)]
            return CTLineCreateWithAttributedString(CFAttributedStringCreate(nil, text as CFString, attributes as CFDictionary))
        }
        func width(_ line: CTLine) -> Double { CTLineGetTypographicBounds(line, nil, nil, nil) }
        let height = 34 * scale, gap = 6 * scale, pad = 10 * scale
        let lines = parts(keys).map { line($0, 1) }
        let widths = lines.map { max(width($0) + 18 * scale, height) }
        let again = times > 1 ? line("×\(times)", 0.86) : nil
        let againWidth = again.map { width($0) + 2 * gap } ?? 0
        let w = widths.reduce(0, +) + gap * Double(lines.count - 1) + againWidth + 2 * pad
        guard let ctx = context(w, height + 2 * pad) else { return nil }
        func fill(_ rect: CGRect, _ radius: Double, _ color: CGColor) {
            ctx.setFillColor(color)
            ctx.addPath(CGPath(roundedRect: rect, cornerWidth: radius, cornerHeight: radius, transform: nil))
            ctx.fillPath()
        }
        func draw(_ line: CTLine, middle: Double) {
            ctx.textPosition = CGPoint(x: middle - width(line) / 2, y: (height + 2 * pad - CTFontGetCapHeight(font)) / 2)
            CTLineDraw(line, ctx)
        }
        fill(CGRect(x: 0, y: 0, width: w, height: height + 2 * pad), 14 * scale, CGColor(srgbRed: 0.094, green: 0.094, blue: 0.106, alpha: 0.88))
        var x = pad
        for (line, width) in zip(lines, widths) {
            fill(CGRect(x: x, y: pad, width: width, height: height), 6 * scale, CGColor(srgbRed: 0.26, green: 0.26, blue: 0.28, alpha: 1))
            draw(line, middle: x + width / 2)
            x += width + gap
        }
        if let again { draw(again, middle: x + (againWidth - gap) / 2) }
        return ctx.makeImage()
    }
}

/// Draws a frame of the edited video: the recording on its background, zoomed, with the pointer,
/// click rings and shortcuts. The preview, the exported video and the GIF all come from here, so
/// they look the same. Everything that doesn't change from frame to frame is made once.
///
/// Places are from the top left, as in the track; Core Image's are from the bottom left, and
/// `draw` turns them over at the end.
final class RecordingScene: @unchecked Sendable { // nothing changes after init
    /// The size it's drawn at.
    let size: CGSize
    private let recording: CGSize
    private let look: RecordingLook
    private let track: RecordingTrack?
    private let motion: RecordingMotion
    private let accent: CGColor
    private let shapes: [CIImage?]
    /// The background with the recording's shadow; nil when the recording covers it all.
    private let behind: CIImage?
    /// Where the recording goes.
    let place: CGRect
    /// White where the recording shows, for its round corners.
    private let mask: CIImage?
    /// Each shortcut's plate, and when it shows.
    private let plates: [(from: Double, until: Double, image: CIImage)]

    /// `recording`: its size. `length`: in milliseconds. `side`: draw it no bigger than this.
    init(_ look: RecordingLook, track: RecordingTrack?, recording: CGSize, length: Double, side: Double, accent: CGColor) {
        self.look = look
        self.track = track
        self.recording = recording
        self.accent = accent
        let size = RecordingLook.fit(look.shape.size(for: recording), side)
        self.size = size
        let short = min(size.width, size.height)
        let pad = look.background == nil ? 0 : look.padding * short
        let scale = min((size.width - 2 * pad) / recording.width, (size.height - 2 * pad) / recording.height)
        // On whole pixels, so an unscaled recording stays sharp.
        let w = min((recording.width * scale).rounded(), size.width), h = min((recording.height * scale).rounded(), size.height)
        let place = CGRect(x: ((size.width - w) / 2).rounded(), y: ((size.height - h) / 2).rounded(), width: max(w, 1), height: max(h, 1))
        self.place = place
        let corner = pad > 0 ? 0.018 * short : 0
        let covered = w >= size.width && h >= size.height
        behind = covered ? nil : Self.background(size, look.background, card: pad > 0 ? place : nil, corner: corner)
        mask = corner > 0 ? Self.mask(size, place, corner) : nil
        motion = RecordingMotion(track: track, size: recording, length: length, zooms: look.zooms, smooth: look.smooth)
        shapes = track?.shapes.map { shape in RecordingTrack.data(hex: shape.png).flatMap { CIImage(data: $0) } } ?? []

        var plates: [(from: Double, until: Double, image: CIImage)] = []
        if look.keys, let keys = track?.keys {
            var times = 1
            for (i, key) in keys.enumerated() {
                let again = i > 0 && keys[i - 1].keys == key.keys && key.time - keys[i - 1].time < RecordingMarks.keysStay * 1000
                times = again ? times + 1 : 1
                let until = key.time + RecordingMarks.keysStay * 1000
                if i > 0, !plates.isEmpty { plates[plates.count - 1].until = min(plates[plates.count - 1].until, key.time) }
                if let image = RecordingMarks.plate(key.keys, times: times, scale: 1.5 * short / 1080) {
                    plates.append((key.time, until, CIImage(cgImage: image)))
                }
            }
        }
        self.plates = plates
    }

    /// The frame at `t` milliseconds into the recording. `picture`: the recording's own.
    func draw(_ picture: CIImage, at t: Double) -> CIImage {
        let whole = CGRect(origin: .zero, size: size)
        let view = motion.view(at: t)
        let zoom = place.width / recording.width * view.scale
        let left = view.x - place.width / 2 / zoom, top = view.y - place.height / 2 / zoom
        let card = CGRect(x: place.minX, y: size.height - place.maxY, width: place.width, height: place.height)
        // From a point in the recording to one in the video, both from the top left.
        func out(_ x: Double, _ y: Double) -> CGPoint { CGPoint(x: place.minX + (x - left) * zoom, y: place.minY + (y - top) * zoom) }
        /// Puts an image with its top left at `at` (from the top left).
        func put(_ image: CIImage, at: CGPoint) -> CIImage {
            let e = image.extent
            return image.transformed(by: CGAffineTransform(translationX: at.x - e.minX, y: size.height - at.y - e.height - e.minY))
        }

        // The picture may come at another size than the recording's.
        let per = CGPoint(x: zoom * recording.width / picture.extent.width, y: zoom * recording.height / picture.extent.height)
        let corner = out(0, recording.height)
        let toVideo = CGAffineTransform(a: per.x, b: 0, c: 0, d: per.y, tx: corner.x, ty: size.height - corner.y)
        var shown = picture
        if !toVideo.isIdentity {
            shown = picture.clampedToExtent().transformed(by: toVideo, highQualityDownsample: min(per.x, per.y) < 0.75)
        }
        shown = shown.cropped(to: card)

        if let track {
            var marks: [CIImage] = []
            if look.clicks {
                // Big enough to see at any size, and bigger while zoomed.
                let drawn = zoom * max(track.scale, 1)
                let fades = RecordingMarks.ringFades * 1000
                for click in track.clicks where t >= click.time && t < click.up + fades {
                    let open = min((t - click.time) / (RecordingMarks.ringOpens * 1000), 1)
                    let fade = min(max((t - click.up) / fades, 0), 1)
                    guard let ring = RecordingMarks.ring(open: open, fade: fade, scale: drawn, color: accent) else { continue }
                    let at = out(click.x, click.y)
                    marks.append(put(CIImage(cgImage: ring), at: CGPoint(x: at.x - Double(ring.width) / 2, y: at.y - Double(ring.height) / 2)))
                }
            }
            if let p = motion.pointer(at: t), p.shape < shapes.count, let image = shapes[p.shape] {
                let shape = track.shapes[p.shape]
                let scale = shape.width / image.extent.width * look.pointer * zoom
                let at = out(p.x, p.y)
                let spot = shape.hotspot.count == 2 ? shape.hotspot : [0, 0]
                let scaled = image.transformed(by: CGAffineTransform(scaleX: scale, y: scale), highQualityDownsample: true)
                marks.append(put(scaled, at: CGPoint(x: at.x - spot[0] * scale, y: at.y - spot[1] * scale)))
            }
            for mark in marks { shown = mark.cropped(to: card).composited(over: shown) }
        }

        if let behind {
            shown = mask.map { shown.applyingFilter("CIBlendWithMask", parameters: [kCIInputBackgroundImageKey: behind, kCIInputMaskImageKey: $0]) }
                ?? shown.composited(over: behind)
        }
        if let plate = plates.last(where: { $0.from <= t }), t < plate.until {
            let left = (plate.from + RecordingMarks.keysStay * 1000 - t) / (RecordingMarks.keysFade * 1000)
            var image = plate.image
            if left < 1 { image = image.applyingFilter("CIColorMatrix", parameters: ["inputAVector": CIVector(x: 0, y: 0, z: 0, w: max(left, 0))]) }
            let e = image.extent, unit = min(size.width, size.height) / 1080
            shown = put(image, at: CGPoint(x: ((size.width - e.width) / 2).rounded(), y: (size.height - e.height - 40 * unit).rounded())).composited(over: shown)
        }
        return shown.cropped(to: whole)
    }

    /// For AVFoundation, which then asks for a frame at every step of the picture's `frame`, or
    /// whenever the video has one (`asFilmed`).
    func composition(for asset: AVAsset, _ picture: RecordingExport.Picture, asFilmed: Bool = false, transfer: String = RecordingExport.transferFunction)
        -> AVVideoComposition {
        let composition: AVMutableVideoComposition
        if let hdr = picture.hdr {
            composition = HDRPicture.composition(hdr, picture, transfer: transfer) { self.draw($0, at: $1 * 1000) }
        } else {
            composition = AVMutableVideoComposition(asset: asset, applyingCIFiltersWithHandler: { request in
                // Where the sound starts before the picture it's a plain one without an end, and
                // scaling that ended Drawer: black instead.
                var image = request.sourceImage
                if image.extent.isInfinite || image.extent.isEmpty { image = CIImage(color: .black).cropped(to: CGRect(origin: .zero, size: picture.size)) }
                request.finish(with: self.draw(image, at: request.compositionTime.seconds * 1000), context: nil)
            })
        }
        composition.renderSize = size
        composition.frameDuration = picture.frame
        // Always said: left alone, macOS goes by the video's own frames, and the pointer and the
        // zooms would stand still wherever the recording does.
        composition.sourceTrackIDForFrameTiming = asFilmed ? picture.track : kCMPersistentTrackID_Invalid
        if picture.hdr == nil {
            composition.colorPrimaries = AVVideoColorPrimaries_ITU_R_709_2
            composition.colorTransferFunction = transfer
            composition.colorYCbCrMatrix = AVVideoYCbCrMatrix_ITU_R_709_2
        }
        return composition
    }

    private static func mask(_ size: CGSize, _ place: CGRect, _ corner: Double) -> CIImage? {
        guard let ctx = RecordingMarks.context(size.width, size.height) else { return nil }
        ctx.setFillColor(CGColor(gray: 0, alpha: 1))
        ctx.fill(CGRect(origin: .zero, size: size))
        ctx.setFillColor(CGColor(gray: 1, alpha: 1))
        ctx.addPath(CGPath(roundedRect: CGRect(x: place.minX, y: size.height - place.maxY, width: place.width, height: place.height),
                           cornerWidth: corner, cornerHeight: corner, transform: nil))
        ctx.fillPath()
        return ctx.makeImage().map { CIImage(cgImage: $0) }
    }

    /// The background, with a soft shadow under `card`.
    private static func background(_ size: CGSize, _ index: Int?, card: CGRect?, corner: Double) -> CIImage? {
        guard let ctx = RecordingMarks.context(size.width, size.height) else { return nil }
        let colors = index.flatMap { RecordingLook.backgrounds.indices.contains($0) ? RecordingLook.backgrounds[$0] : nil }
        let from = RecordingLook.color(colors?.from ?? 0), to = RecordingLook.color(colors?.to ?? 0)
        if let gradient = CGGradient(colorsSpace: ctx.colorSpace, colors: [from, to] as CFArray, locations: [0, 1]) {
            ctx.drawLinearGradient(gradient, start: CGPoint(x: 0, y: size.height), end: CGPoint(x: size.width, y: 0),
                                   options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
        }
        if let card {
            let short = min(size.width, size.height)
            ctx.setShadow(offset: CGSize(width: 0, height: -0.0105 * short), blur: 0.045 * short, color: CGColor(gray: 0, alpha: 0.5))
            ctx.setFillColor(CGColor(gray: 0, alpha: 1))
            ctx.addPath(CGPath(roundedRect: CGRect(x: card.minX, y: size.height - card.maxY, width: card.width, height: card.height).insetBy(dx: 1, dy: 1),
                               cornerWidth: corner, cornerHeight: corner, transform: nil))
            ctx.fillPath()
        }
        return ctx.makeImage().map { CIImage(cgImage: $0) }
    }
}
