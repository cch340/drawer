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
            return (observation.boundingBox, best.string.split(separator: " ", omittingEmptySubsequences: false)
                .map { zerosInNumbers(String($0)) }.joined(separator: " "))
        }
        return Result(text: arrangeInReadingOrder(pieces), codes: Array(NSOrderedSet(array: codes)) as? [String] ?? codes)
    }

    /// OCR can read zeros in numbers as the letter O ("OxOf7a…", "2O26"). In a word that is
    /// plainly a number, O means 0: a hex word starting `0x` (hex has no O), or one made only
    /// of digits, O and number punctuation with at least one digit. Other words are left alone.
    /// (The same rule as the Windows app's `capture/ocr.rs`.)
    static func zerosInNumbers(_ word: String) -> String {
        let isO: (Character) -> Bool = { $0 == "O" || $0 == "o" }
        let chars = Array(word)
        if chars.count >= 2, chars[0] == "0" || isO(chars[0]), chars[1] == "x" || chars[1] == "X" {
            let rest = chars.dropFirst(2)
            if !rest.isEmpty,
               rest.allSatisfy({ $0.isHexDigit || isO($0) || $0 == "." || $0 == "…" }),
               rest.contains(where: { $0.isHexDigit }) {
                return "0" + String(chars[1]) + String(rest.map { isO($0) ? "0" : $0 })
            }
            return word
        }
        let numberish: (Character) -> Bool = { $0.isASCII && $0.isNumber || isO($0) || ".,:/-+%".contains($0) }
        if chars.contains(where: { $0.isASCII && $0.isNumber }), chars.allSatisfy(numberish) {
            return String(chars.map { isO($0) ? "0" : $0 })
        }
        return word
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
