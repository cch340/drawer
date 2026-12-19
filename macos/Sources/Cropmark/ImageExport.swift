import AppKit

/// Lets a CGImage cross into background tasks. CGImage is immutable, so this is safe.
struct SendableImage: @unchecked Sendable {
    let cgImage: CGImage
}

enum ImageExport {
    /// PNG at full resolution. The size is recorded in points, so a Retina capture
    /// is tagged 144 dpi and pastes at the size it had on screen.
    static func pngData(_ image: CGImage, scale: CGFloat) -> Data? {
        let rep = NSBitmapImageRep(cgImage: image)
        let s = max(scale, 1)
        rep.size = NSSize(width: CGFloat(image.width) / s, height: CGFloat(image.height) / s)
        return rep.representation(using: .png, properties: [:])
    }

    @MainActor
    @discardableResult
    static func copyToClipboard(_ image: CGImage, scale: CGFloat) -> Bool {
        guard let png = pngData(image, scale: scale) else { return false }
        let pasteboard = NSPasteboard.general
        pasteboard.clearContents()
        pasteboard.setData(png, forType: .png)
        if let tiff = NSBitmapImageRep(data: png)?.tiffRepresentation {
            pasteboard.setData(tiff, forType: .tiff) // for apps that don't read PNG from the clipboard
        }
        return true
    }

    @MainActor
    static func copyToClipboard(text: String) {
        let pasteboard = NSPasteboard.general
        pasteboard.clearContents()
        pasteboard.setString(text, forType: .string)
    }

    static func defaultFileName() -> String {
        let formatter = DateFormatter()
        formatter.dateFormat = "yyyy-MM-dd 'at' HH.mm.ss"
        return "Screenshot \(formatter.string(from: Date())).png"
    }

    /// Saves a PNG into `folder` with the default name, adding " 2", " 3"… if the name is taken.
    static func save(_ image: CGImage, scale: CGFloat, in folder: URL) throws -> URL {
        guard let png = pngData(image, scale: scale) else { throw CocoaError(.fileWriteUnknown) }
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let base = (defaultFileName() as NSString).deletingPathExtension
        var url = folder.appendingPathComponent(base + ".png")
        var n = 2
        while FileManager.default.fileExists(atPath: url.path) {
            url = folder.appendingPathComponent("\(base) \(n).png")
            n += 1
        }
        try png.write(to: url, options: .withoutOverwriting)
        return url
    }

    /// Writes the image to a temporary PNG, for dragging into other apps.
    static func temporaryFile(_ image: CGImage, scale: CGFloat) -> URL? {
        guard let png = pngData(image, scale: scale) else { return nil }
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("Cropmark", isDirectory: true)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let url = folder.appendingPathComponent(defaultFileName())
        do {
            try png.write(to: url, options: .atomic)
            return url
        } catch {
            return nil
        }
    }
}
