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
        try? VNImageRequestHandler(cgImage: image, options: [:]).perform([request])
        let w = CGFloat(image.width), h = CGFloat(image.height)
        var out: [(word: RowSplitter.Word, top: CGFloat, bottom: CGFloat)] = []
        for observation in request.results ?? [] {
            guard let best = observation.topCandidates(1).first else { continue }
            let string = best.string
            var index = string.startIndex
            while index < string.endIndex {
                guard let start = string[index...].firstIndex(where: { !$0.isWhitespace }) else { break }
                let end = string[start...].firstIndex(where: \.isWhitespace) ?? string.endIndex
                // Vision's boxes are 0–1 with the origin at the bottom-left.
                let box = (try? best.boundingBox(for: start..<end))?.boundingBox ?? observation.boundingBox
                let text = zerosInNumbers(latinLookalikes(String(string[start..<end])))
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
