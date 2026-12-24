import AppKit

/// Which of Drawer's own windows captures and recordings show. A window is left out unless it's
/// marked with `show`: pins, toasts, the selection, bars and the editors would only be in the way
/// of what's being captured. Settings, the Snippets window and the panels opened over other apps
/// are marked, because someone may want a picture of them (the same ones as on Windows).
@MainActor
enum CaptureVisibility {
    private static let shown = NSHashTable<NSWindow>.weakObjects()

    static func show(_ window: NSWindow) { shown.add(window) }

    /// Whether `window` (or the one it's a sheet or popover of) is marked, and not hidden from
    /// captures by a setting, such as Clipmark's.
    static func shows(_ window: NSWindow) -> Bool {
        var next: NSWindow? = window
        while let window = next {
            if window.sharingType == .none { return false }
            if shown.contains(window) { return true }
            next = window.sheetParent ?? window.parent
        }
        return false
    }

    /// Those on the screen now.
    static var windows: [CGWindowID] {
        NSApp.windows.filter { $0.isVisible && $0.windowNumber > 0 && shows($0) }.map { CGWindowID($0.windowNumber) }
    }
}
