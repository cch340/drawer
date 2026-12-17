import AppKit
import Vision

/// Reads text and QR/barcodes out of an image using Apple's Vision framework (on-device).
enum TextRecognizer {
    struct Result: Sendable {
        let text: String
        let codes: [String]
    }

    static func recognize(_ image: CGImage) async -> Result {
        let box = SendableImage(cgImage: image)
        return await Task.detached(priority: .userInitiated) {
            perform(on: box.cgImage)
        }.value
    }

    private static func perform(on image: CGImage) -> Result {
        let textRequest = VNRecognizeTextRequest()
        textRequest.recognitionLevel = .accurate
        textRequest.usesLanguageCorrection = true
        textRequest.automaticallyDetectsLanguage = true

        let barcodeRequest = VNDetectBarcodesRequest()

        let handler = VNImageRequestHandler(cgImage: image, options: [:])
        try? handler.perform([textRequest, barcodeRequest])

        let codes = (barcodeRequest.results ?? []).compactMap(\.payloadStringValue)
        let pieces: [(box: CGRect, text: String)] = (textRequest.results ?? []).compactMap { observation in
            guard let best = observation.topCandidates(1).first else { return nil }
            return (observation.boundingBox, best.string)
        }
        return Result(text: arrangeInReadingOrder(pieces), codes: Array(NSOrderedSet(array: codes)) as? [String] ?? codes)
    }

    /// Vision returns text pieces in no guaranteed order. Group pieces that share a
    /// line, then read lines top to bottom and pieces left to right.
    /// (Vision's boxes are 0–1 with the origin at the bottom-left.)
    private static func arrangeInReadingOrder(_ pieces: [(box: CGRect, text: String)]) -> String {
        let topDown = pieces.sorted { $0.box.midY > $1.box.midY }
        var lines: [[(box: CGRect, text: String)]] = []
        for piece in topDown {
            if let anchor = lines.last?.first,
               abs(anchor.box.midY - piece.box.midY) < min(anchor.box.height, piece.box.height) * 0.5 {
                lines[lines.count - 1].append(piece)
            } else {
                lines.append([piece])
            }
        }
        return lines
            .map { $0.sorted { $0.box.minX < $1.box.minX }.map(\.text).joined(separator: "  ") }
            .joined(separator: "\n")
    }
}
