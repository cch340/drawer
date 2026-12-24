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

    /// Blocking; call it off the main thread.
    static func perform(on image: CGImage) -> Result {
        let textRequest = VNRecognizeTextRequest()
        textRequest.recognitionLevel = .accurate
        textRequest.usesLanguageCorrection = true
        textRequest.automaticallyDetectsLanguage = true

        let barcodeRequest = VNDetectBarcodesRequest()

        try? VNImageRequestHandler(cgImage: image, options: [:]).perform([barcodeRequest])

        let codes = (barcodeRequest.results ?? []).compactMap(\.payloadStringValue)
        let pieces: [(box: CGRect, text: String)] = upright(image, textRequest).compactMap { observation in
            guard let best = observation.topCandidates(1).first else { return nil }
            return (observation.boundingBox, best.string.split(separator: " ", omittingEmptySubsequences: false)
                .map { digitsInNumbers(String($0)) }.joined(separator: " "))
        }
        return Result(text: arrangeInReadingOrder(pieces), codes: Array(NSOrderedSet(array: codes)) as? [String] ?? codes)
    }

    /// What `request` reads in `image`, the right way up. At some sizes of type Vision takes whole
    /// columns of a table for upside-down text and reads "2026/12/21" as "1Z/Z1/9Z0Z"; which sizes
    /// seems to be chance, and it happens to large type too. It says so, though: such a line's
    /// corners are the other way round. Reading at another size nearly always puts it right, so
    /// it's tried until nothing is upside down, and otherwise the best reading is kept (the first,
    /// when the text really is upside down).
    private static func upright(_ image: CGImage, _ request: VNRecognizeTextRequest) -> [VNRecognizedTextObservation] {
        func read(_ picture: CGImage) -> (lines: [VNRecognizedTextObservation], flipped: Int) {
            try? VNImageRequestHandler(cgImage: picture, options: [:]).perform([request])
            let lines = request.results ?? []
            return (lines, lines.filter { $0.topLeft.x > $0.topRight.x }.count)
        }
        var best = read(image)
        let fits = [1.5, 2, 3].filter { Double(image.width * image.height) * $0 * $0 <= 40_000_000 }
        for scale in fits.isEmpty ? [0.75] : fits where best.flipped > 0 {
            guard let picture = scaled(image, by: scale) else { break }
            let again = read(picture)
            // Boxes are 0–1, so they fit the original as they are.
            if again.flipped < best.flipped, !again.lines.isEmpty { best = again }
        }
        return best.lines
    }

    private static func scaled(_ image: CGImage, by scale: Double) -> CGImage? {
        let w = Int(Double(image.width) * scale), h = Int(Double(image.height) * scale)
        guard w > 0, h > 0, let ctx = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0,
                                                space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
        ctx.interpolationQuality = .high
        ctx.draw(image, in: CGRect(x: 0, y: 0, width: w, height: h))
        return ctx.makeImage()
    }

    /// Every word in `image` with where it is (pixels, top-left origin), for Split Rows: a word
    /// is a run of characters between spaces, so "1,200" and "$5" stay whole. Read in English
    /// and in Simplified Chinese, keeping the Chinese reading only when it's mostly Chinese
    /// (as the Windows app does): automatic language detection can read a short Latin word as
    /// Cyrillic look-alikes ("Acme" as "Асте"). Blocking; call it off the main thread.
    static func words(in image: CGImage) -> [(word: RowSplitter.Word, top: CGFloat, bottom: CGFloat)] {
        let english = words(in: image, languages: ["en-US"])
        let chinese = words(in: image, languages: ["zh-Hans", "en-US"])
        let chineseText = chinese.map(\.word.text).joined()
        let ideographs = chineseText.unicodeScalars.filter { (0x3400...0x9FFF).contains($0.value) || (0xF900...0xFAFF).contains($0.value) }.count
        let letters = chineseText.unicodeScalars.filter { !$0.properties.isWhitespace }.count
        return letters > 0 && Double(ideographs) / Double(letters) > 0.2 ? chinese : english
    }

    private static func words(in image: CGImage, languages: [String]) -> [(word: RowSplitter.Word, top: CGFloat, bottom: CGFloat)] {
        let request = VNRecognizeTextRequest()
        request.recognitionLevel = .accurate
        // No language correction: table cells are mostly IDs, hashes and amounts, which it
        // "corrects" toward dictionary words. (Copy Text keeps it, for sentences.)
        request.usesLanguageCorrection = false
        request.recognitionLanguages = languages
        let w = CGFloat(image.width), h = CGFloat(image.height)
        var out: [(word: RowSplitter.Word, top: CGFloat, bottom: CGFloat)] = []
        for observation in upright(image, request) {
            guard let best = observation.topCandidates(1).first else { continue }
            let string = best.string
            var index = string.startIndex
            while index < string.endIndex {
                guard let start = string[index...].firstIndex(where: { !$0.isWhitespace }) else { break }
                let end = string[start...].firstIndex(where: \.isWhitespace) ?? string.endIndex
                // Vision's boxes are 0–1 with the origin at the bottom-left.
                let box = (try? best.boundingBox(for: start..<end))?.boundingBox ?? observation.boundingBox
                let text = digitsInNumbers(latinLookalikes(String(string[start..<end])))
                let word = RowSplitter.Word(left: box.minX * w, right: box.maxX * w, text: text)
                out.append((word, (1 - box.maxY) * h, (1 - box.minY) * h))
                index = end
            }
        }
        return out
    }

    /// Vision (macOS 27, revisions 2 and 3) can read a short Latin word as the Cyrillic letters
    /// that look like it, even when asked for English only: "Acme" comes back as "Асте". Split
    /// Rows never asks for a Cyrillic language, so a word whose Cyrillic letters all have Latin
    /// look-alikes is read as Latin. Words with other Cyrillic letters are left alone.
    static func latinLookalikes(_ word: String) -> String {
        let map: [Character: Character] = [
            "А": "A", "В": "B", "Е": "E", "К": "K", "М": "M", "Н": "H", "О": "O", "Р": "P", "С": "C", "Т": "T",
            "Х": "X", "У": "Y", "І": "I", "Ј": "J", "Ѕ": "S", "а": "a", "е": "e", "о": "o", "р": "p", "с": "c",
            "у": "y", "х": "x", "к": "k", "т": "m", "і": "i", "ј": "j", "ѕ": "s", "ԁ": "d", "һ": "h", "ӏ": "l",
        ]
        let isCyrillic = { (c: Character) in c.unicodeScalars.allSatisfy { (0x0400...0x052F).contains($0.value) } }
        guard word.contains(where: isCyrillic), word.allSatisfy({ !isCyrillic($0) || map[$0] != nil }) else { return word }
        return String(word.map { map[$0] ?? $0 })
    }

    /// The hex digit `c` is, or that OCR took for it: hex has no O, l, I, g, q, s or z.
    private static func hexDigit(_ c: Character) -> Character? {
        switch c {
        case "O", "o": "0"
        case "l", "I": "1"
        case "z", "Z": "2"
        case "s", "S": "5"
        case "g", "q": "9"
        default: c.isASCII && c.isHexDigit ? c : nil
        }
    }

    /// OCR can read digits in numbers as letters like them ("OxOf7a…", "0xgb0c", "2O26"). In a
    /// word that is plainly a number, those are digits: a hex word starting `0x` (`hexDigit`), or
    /// one made only of digits, O and number punctuation with at least one digit. Other words are
    /// left alone. (The same rule as the Windows app's `capture/ocr.rs`.)
    static func digitsInNumbers(_ word: String) -> String {
        let isO: (Character) -> Bool = { $0 == "O" || $0 == "o" }
        let isDigit: (Character) -> Bool = { $0.isASCII && $0.isNumber }
        let isDot: (Character) -> Bool = { $0 == "." || $0 == "…" }
        let chars = Array(word)
        if chars.count >= 2, chars[0] == "0" || isO(chars[0]), chars[1] == "x" || chars[1] == "X" {
            let rest = chars.dropFirst(2)
            let isHex: (Character) -> Bool = { $0.isASCII && $0.isHexDigit }
            // Letters other than O need a real digit beside them, so a name ("Oxlade") stays.
            let sure = rest.allSatisfy { isHex($0) || isO($0) || isDot($0) } ? rest.contains(where: isHex) : rest.contains(where: isDigit)
            let digits = rest.compactMap { isDot($0) ? $0 : hexDigit($0) }
            return sure && digits.count == rest.count ? "0" + String(chars[1]) + String(digits) : word
        }
        if chars.contains(where: isDigit), chars.allSatisfy({ isDigit($0) || isO($0) || ".,:/-+%".contains($0) }) {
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
