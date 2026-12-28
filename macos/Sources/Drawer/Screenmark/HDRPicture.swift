@preconcurrency import AVFoundation
import CoreImage

/// Ordinary colors out of an HDR picture, such as what iPhones film (HLG). macOS's own conversion
/// makes filmed white a middling gray (155 of 255, seen on macOS 27.2): it keeps the room for
/// highlights. This puts white where white belongs and presses the highlights together above it,
/// with the numbers `hlg.rs` has on Windows.
enum HDRPicture {
    enum Kind: Sendable {
        case hlg, pq

        init?(_ format: CMFormatDescription) {
            guard let name = CMFormatDescriptionGetExtension(format, extensionKey: kCMFormatDescriptionExtension_TransferFunction) as? String else { return nil }
            switch name as CFString {
            case kCMFormatDescriptionTransferFunction_ITU_R_2100_HLG: self = .hlg
            case kCMFormatDescriptionTransferFunction_SMPTE_ST_2084_PQ: self = .pq
            default: return nil
            }
        }
    }

    /// The brightness of the brightest highlight, and of white, by the standard (BT.2408).
    private static let peak = 1000.0, white = 203.0
    /// Up to this much of what the screen can show, brightness stays as it is.
    private static let knee = 0.6

    /// How bright something `light` times as bright as white is shown.
    private static func pressed(_ light: Double) -> Double {
        guard light > knee else { return light }
        // In steps, here and below: GitHub's older Swift gives up on long sums.
        let brightest: Double = peak / white, room: Double = 1 - knee
        let t: Double = (min(light, brightest) - knee) / room
        let most: Double = (brightest - knee) / room
        let part: Double = t * (1 + t / (most * most)) / (1 + t)
        return knee + room * part
    }

    private static func dot(_ c: SIMD3<Double>, _ r: Double, _ g: Double, _ b: Double) -> Double {
        let red: Double = c.x * r, green: Double = c.y * g, blue: Double = c.z * b
        return red + green + blue
    }

    /// One color: its red, green and blue as the video has them (BT.2020), to those of a screen.
    static func color(_ kind: Kind, _ signal: SIMD3<Double>) -> SIMD3<Double> {
        // Light, where 1 is white.
        var light: SIMD3<Double>
        switch kind {
        case .hlg:
            func scene(_ v: Double) -> Double {
                if v <= 0.5 { return v * v / 3 }
                let power: Double = exp((v - 0.559_910_7) / 0.178_832_77)
                return (power + 0.284_668_92) / 12
            }
            light = SIMD3(scene(signal.x), scene(signal.y), scene(signal.z))
            let all: Double = dot(light, 0.2627, 0.678, 0.0593)
            let much: Double = pow(all, 0.2) * peak / white
            light *= much
        case .pq:
            func shown(_ v: Double) -> Double {
                let p: Double = pow(max(v, 0), 1 / 78.84375)
                let over: Double = max(p - 0.8359375, 0), under: Double = 18.8515625 - 18.6875 * p
                let nits: Double = pow(over / under, 1 / 0.1593017578125) * 10_000
                return nits / white
            }
            light = SIMD3(shown(signal.x), shown(signal.y), shown(signal.z))
        }
        // All three alike, so a highlight keeps its color.
        let brightest = light.max()
        if brightest > knee { light *= pressed(brightest) / brightest }
        // To BT.709's colors.
        let red: Double = dot(light, 1.6605, -0.5876, -0.0728)
        let green: Double = dot(light, -0.1246, 1.1329, -0.0083)
        let blue: Double = dot(light, -0.0182, -0.1006, 1.1187)
        func code(_ v: Double) -> Double { pow(min(max(v, 0), 1), 1 / 2.4) }
        return SIMD3(code(red), code(green), code(blue))
    }

    /// `color` for a grid of colors: the graphics card fills in the ones between.
    private static func cube(_ kind: Kind) -> CIFilter? {
        let side = 64
        var data = [Float]()
        data.reserveCapacity(side * side * side * 4)
        for b in 0..<side { for g in 0..<side { for r in 0..<side {
            let at = SIMD3<Double>(Double(r), Double(g), Double(b))
            let c = color(kind, at / Double(side - 1))
            data += [Float(c.x), Float(c.y), Float(c.z), 1]
        } } }
        return CIFilter(name: "CIColorCube", parameters: ["inputCubeDimension": side, "inputCubeData": data.withUnsafeBytes { Data($0) }])
    }

    /// For AVFoundation: `draw` gets each frame upright, in ordinary colors. Don't set the
    /// composition's own colors: macOS then converts the frames before they come here. The label
    /// for `transfer` goes on each finished frame instead.
    static func composition(_ kind: Kind, _ picture: RecordingExport.Picture, transfer: String, draw: @escaping @Sendable (CIImage, Double) -> CIImage) -> AVMutableVideoComposition {
        let composition = AVMutableVideoComposition()
        composition.customVideoCompositorClass = Compositor.self
        composition.instructions = [Instruction(cube: cube(kind), picture, transfer: transfer, draw: draw)]
        return composition
    }

    private final class Instruction: NSObject, AVVideoCompositionInstructionProtocol, @unchecked Sendable { // nothing changes after init
        let timeRange: CMTimeRange
        let enablePostProcessing = false
        let containsTweening = true
        let requiredSourceTrackIDs: [NSValue]?
        let passthroughTrackID = kCMPersistentTrackID_Invalid
        let cube: CIFilter?
        let track: CMPersistentTrackID
        /// From the picture as it's stored to upright, as Core Image counts (from the bottom left).
        let turn: CGAffineTransform
        let draw: @Sendable (CIImage, Double) -> CIImage
        /// What the frames are drawn in.
        let colors: CGColorSpace?
        let transfer: String
        let size: CGSize

        init(cube: CIFilter?, _ picture: RecordingExport.Picture, transfer: String, draw: @escaping @Sendable (CIImage, Double) -> CIImage) {
            timeRange = CMTimeRange(start: .zero, duration: picture.length)
            requiredSourceTrackIDs = [NSNumber(value: picture.track)]
            self.cube = cube
            self.transfer = transfer
            size = picture.size
            colors = RecordingExport.colors(transfer)
            track = picture.track
            self.draw = draw
            let over = CGAffineTransform(a: 1, b: 0, c: 0, d: -1, tx: 0, ty: picture.stored.height)
            turn = over.concatenating(picture.transform).concatenating(CGAffineTransform(scaleX: 1, y: -1))
        }
    }

    private final class Compositor: NSObject, AVVideoCompositing, @unchecked Sendable { // CIContext may be used from any thread
        private let context = CIContext(options: [.cacheIntermediates: false])
        let sourcePixelBufferAttributes: [String: any Sendable]? = [
            kCVPixelBufferPixelFormatTypeKey as String: [kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange],
        ]
        let requiredPixelBufferAttributesForRenderContext: [String: any Sendable] = [
            kCVPixelBufferPixelFormatTypeKey as String: [kCVPixelFormatType_32BGRA],
        ]
        // Otherwise macOS converts them before they come here.
        let supportsHDRSourceFrames = true
        let supportsWideColorSourceFrames = true

        func renderContextChanged(_ new: AVVideoCompositionRenderContext) {}

        func startRequest(_ request: AVAsynchronousVideoCompositionRequest) {
            guard let todo = request.videoCompositionInstruction as? Instruction, let out = request.renderContext.newPixelBuffer() else {
                return request.finish(with: RecordingError("A frame couldn't be drawn."))
            }
            let whole = CGRect(origin: .zero, size: request.renderContext.size)
            // Black where the sound starts before the picture or outlasts it.
            var image = todo.draw(CIImage(color: .black).cropped(to: CGRect(origin: .zero, size: todo.size)), request.compositionTime.seconds)
            if let frame = request.sourceFrame(byTrackID: todo.track), let sRGB = CGColorSpace(name: CGColorSpace.sRGB),
               let cube = todo.cube?.copy() as? CIFilter {
                // The video's own numbers go in the table, and a screen's come out.
                cube.setValue(CIImage(cvPixelBuffer: frame, options: [.colorSpace: NSNull()]), forKey: kCIInputImageKey)
                if let shown = cube.outputImage?.matchedToWorkingSpace(from: sRGB)?.transformed(by: todo.turn) {
                    let upright = shown.transformed(by: CGAffineTransform(translationX: -shown.extent.minX, y: -shown.extent.minY))
                    image = todo.draw(upright, request.compositionTime.seconds)
                }
            }
            context.render(image, to: out, bounds: whole, colorSpace: todo.colors)
            for (key, value) in [kCVImageBufferColorPrimariesKey: kCVImageBufferColorPrimaries_ITU_R_709_2, kCVImageBufferTransferFunctionKey: todo.transfer as CFString,
                                 kCVImageBufferYCbCrMatrixKey: kCVImageBufferYCbCrMatrix_ITU_R_709_2] {
                CVBufferSetAttachment(out, key, value, .shouldPropagate)
            }
            request.finish(withComposedVideoFrame: out)
        }
    }
}
