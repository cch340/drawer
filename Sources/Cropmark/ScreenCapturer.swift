import AppKit
import ScreenCaptureKit

/// One frozen image of one display, at native pixel resolution.
struct DisplayShot: @unchecked Sendable {
    let displayID: CGDirectDisplayID
    let image: CGImage
}

enum ScreenCapturer {
    static var hasPermission: Bool { CGPreflightScreenCaptureAccess() }

    /// Captures every display. `scales` maps display IDs to their backing scale factor
    /// (2 on Retina) so the images come out at full pixel resolution.
    static func captureDisplays(scales: [CGDirectDisplayID: CGFloat]) async throws -> [DisplayShot] {
        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
        // Leave our own windows (e.g. an open editor) out of the shot.
        let ownPID = ProcessInfo.processInfo.processIdentifier
        let ownApps = content.applications.filter { $0.processID == ownPID }

        var shots: [DisplayShot] = []
        for display in content.displays {
            guard let scale = scales[display.displayID] else { continue }
            let filter = SCContentFilter(display: display, excludingApplications: ownApps, exceptingWindows: [])
            let config = SCStreamConfiguration()
            config.width = Int((CGFloat(display.width) * scale).rounded())
            config.height = Int((CGFloat(display.height) * scale).rounded())
            config.showsCursor = false
            config.captureResolution = .best
            let image = try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: config)
            shots.append(DisplayShot(displayID: display.displayID, image: image))
        }
        return shots
    }
}

extension NSScreen {
    var displayID: CGDirectDisplayID? {
        (deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber)?.uint32Value
    }

    static var underMouse: NSScreen? {
        let mouse = NSEvent.mouseLocation
        return screens.first { NSMouseInRect(mouse, $0.frame, false) } ?? main
    }
}

/// Captures one rectangle of one display again and again (for scrolling capture).
final class RegionCapturer: @unchecked Sendable {
    private let filter: SCContentFilter
    private let config: SCStreamConfiguration

    private init(filter: SCContentFilter, config: SCStreamConfiguration) {
        self.filter = filter
        self.config = config
    }

    /// `rect` is in points, top-left origin, relative to the display.
    static func make(displayID: CGDirectDisplayID, rect: CGRect, scale: CGFloat) async throws -> RegionCapturer {
        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
        guard let display = content.displays.first(where: { $0.displayID == displayID }) else {
            throw CocoaError(.featureUnsupported)
        }
        let ownPID = ProcessInfo.processInfo.processIdentifier
        let ownApps = content.applications.filter { $0.processID == ownPID }
        let filter = SCContentFilter(display: display, excludingApplications: ownApps, exceptingWindows: [])
        let config = SCStreamConfiguration()
        config.sourceRect = rect
        config.width = Int((rect.width * scale).rounded())
        config.height = Int((rect.height * scale).rounded())
        config.showsCursor = false
        config.captureResolution = .best
        return RegionCapturer(filter: filter, config: config)
    }

    func capture() async throws -> SendableImage {
        SendableImage(cgImage: try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: config))
    }
}
