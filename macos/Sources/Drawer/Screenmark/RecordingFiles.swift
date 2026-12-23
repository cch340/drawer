import AppKit
import AVFoundation
import ImageIO

/// A finished recording, with what the panel shows of it.
struct FinishedRecording: @unchecked Sendable {
    var url: URL
    var seconds: Double
    var size: CGSize
    var bytes: Int
    var picture: CGImage?
    /// Found after Drawer was cut off while recording.
    var rescued = false
    /// Made by the editor.
    var edited = false

    var isGif: Bool { url.pathExtension.lowercased() == "gif" }

    var title: String {
        if rescued { return "Recording recovered" }
        if isGif { return "GIF saved" }
        return edited ? "Video saved" : "Recording saved"
    }
}

struct RecordingError: LocalizedError {
    var errorDescription: String?
    init(_ message: String) { errorDescription = message }
}

/// The recordings' files: their names, and finding one that was cut off.
enum RecordingFiles {
    /// Where a recording is kept until it's finished.
    static func unfinished(_ url: URL) -> URL {
        url.deletingPathExtension().appendingPathExtension("recording.mp4")
    }

    private static func exists(_ url: URL) -> Bool { FileManager.default.fileExists(atPath: url.path) }

    /// "Name.mp4", or "Name 2.mp4" and so on if it's taken.
    private static func unique(_ folder: URL, _ name: String, _ ext: String, taken: (URL) -> Bool = exists) -> URL {
        var n = 1
        while true {
            let url = folder.appendingPathComponent(n == 1 ? "\(name).\(ext)" : "\(name) \(n).\(ext)")
            if !taken(url) { return url }
            n += 1
        }
    }

    /// "Recording 2026-12-22 at 14.05.33.mp4", or numbered if it's taken, by a recording cut off too.
    static func new(in folder: URL, at date: Date = Date()) -> URL {
        let format = DateFormatter()
        format.locale = Locale(identifier: "en_US_POSIX")
        format.dateFormat = "yyyy-MM-dd 'at' HH.mm.ss"
        return unique(folder, "Recording " + format.string(from: date), "mp4") { exists($0) || exists(unfinished($0)) }
    }

    /// Where the edited version of a recording goes: "… edited.mp4" (or .gif), next to it.
    static func edited(_ recording: URL, _ ext: String) -> URL {
        var name = recording.deletingPathExtension().lastPathComponent
        if name.hasSuffix(" edited") { name.removeLast(" edited".count) }
        return unique(recording.deletingLastPathComponent(), name + " edited", ext)
    }

    /// Recordings in `folder` that were never finished, with the name each would have had.
    static func cutOff(in folder: URL) -> [(part: URL, url: URL)] {
        let suffix = ".recording.mp4"
        let names = (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? []
        return names.filter { $0.hasPrefix("Recording ") && $0.hasSuffix(suffix) }.sorted().map { name in
            (folder.appendingPathComponent(name), unique(folder, String(name.dropLast(suffix.count)), "mp4"))
        }
    }

    /// Finishes a recording that was cut off: whatever was written of it, as an ordinary file.
    static func rescue(_ part: URL, to url: URL) async throws -> FinishedRecording {
        do {
            try await RecordingExport.copy(part, to: url, start: 0, end: nil)
            let finished = try await describe(url, rescued: true)
            guard finished.seconds > 0 else { throw RecordingError("nothing was recorded") }
            try? FileManager.default.removeItem(at: part)
            return finished
        } catch {
            // Nothing in it could be read. It's left where it is, and not tried again.
            try? FileManager.default.removeItem(at: url)
            let damaged = part.appendingPathExtension("damaged")
            try? FileManager.default.moveItem(at: part, to: damaged)
            throw RecordingError("One was cut off and can't be read (\(error.localizedDescription)): \(damaged.lastPathComponent)")
        }
    }

    /// What the panel shows of a file.
    static func describe(_ url: URL, rescued: Bool = false, edited: Bool = false) async throws -> FinishedRecording {
        let bytes = (try? FileManager.default.attributesOfItem(atPath: url.path)[.size] as? Int) ?? 0
        var finished = FinishedRecording(url: url, seconds: 0, size: .zero, bytes: bytes, rescued: rescued, edited: edited)
        if finished.isGif {
            guard let source = CGImageSourceCreateWithURL(url as CFURL, nil), let first = CGImageSourceCreateImageAtIndex(source, 0, nil) else {
                throw RecordingError("The GIF can't be read back.")
            }
            finished.picture = first
            finished.size = CGSize(width: first.width, height: first.height)
            for i in 0..<CGImageSourceGetCount(source) {
                let all = CGImageSourceCopyPropertiesAtIndex(source, i, nil) as? [CFString: Any]
                let gif = all?[kCGImagePropertyGIFDictionary] as? [CFString: Any]
                finished.seconds += gif?[kCGImagePropertyGIFUnclampedDelayTime] as? Double ?? 0
            }
            return finished
        }
        let asset = AVURLAsset(url: url)
        guard let track = try await asset.loadTracks(withMediaType: .video).first else { throw RecordingError("There's no picture in it.") }
        finished.size = try await track.load(.naturalSize)
        finished.seconds = try await asset.load(.duration).seconds
        let generator = AVAssetImageGenerator(asset: asset)
        generator.maximumSize = CGSize(width: 640, height: 640)
        finished.picture = try? await generator.image(at: .zero).image
        return finished
    }

    /// "3.4 MB".
    static func size(_ bytes: Int) -> String {
        switch bytes {
        case ..<1_000_000: "\((bytes + 999) / 1000) KB"
        case ..<1_000_000_000: String(format: "%.1f MB", Double(bytes) / 1e6)
        default: String(format: "%.2f GB", Double(bytes) / 1e9)
        }
    }

    /// "0:07", "12:34", "1:02:03".
    static func clock(_ seconds: Double) -> String {
        let s = Int(max(seconds, 0))
        return s >= 3600 ? String(format: "%d:%02d:%02d", s / 3600, s / 60 % 60, s % 60) : String(format: "%d:%02d", s / 60, s % 60)
    }
}
