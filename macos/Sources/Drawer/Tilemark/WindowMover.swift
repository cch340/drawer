import AppKit
import ApplicationServices

/// A window Tilemark can move: another app's, through Accessibility, or one of Drawer's own.
@MainActor
enum TargetWindow {
    case other(window: AXUIElement, app: AXUIElement)
    case own(NSWindow)

    enum Problem: Error { case noWindow, fullScreen, notAnswering, cannotMove }

    /// An app that's stuck mustn't hold Drawer up for long.
    private static let timeout: Float = 1

    /// The window with the focus in the app in front.
    static func inFront() throws(Problem) -> TargetWindow {
        guard let app = NSWorkspace.shared.frontmostApplication else { throw .noWindow }
        if app.processIdentifier == ProcessInfo.processInfo.processIdentifier {
            guard let window = NSApp.keyWindow ?? NSApp.mainWindow, window.styleMask.contains(.titled) else { throw .noWindow }
            return .own(window)
        }
        return try of(pid: app.processIdentifier)
    }

    static func of(pid: pid_t) throws(Problem) -> TargetWindow {
        let app = AXUIElementCreateApplication(pid)
        AXUIElementSetMessagingTimeout(app, timeout)
        for name in [kAXFocusedWindowAttribute, kAXMainWindowAttribute] {
            var value: CFTypeRef?
            let error = AXUIElementCopyAttributeValue(app, name as CFString, &value)
            if error == .cannotComplete { throw .notAnswering }
            guard error == .success, let found = element(value) else { continue }
            return .other(window: window(holding: found), app: app)
        }
        guard let first = (attribute(app, kAXWindowsAttribute) as? [AXUIElement])?.first else { throw .noWindow }
        AXUIElementSetMessagingTimeout(first, timeout)
        return .other(window: first, app: app)
    }

    /// A sheet can have the focus: the window it hangs on is the one to move.
    private static func window(holding found: AXUIElement) -> AXUIElement {
        AXUIElementSetMessagingTimeout(found, timeout)
        guard attribute(found, kAXRoleAttribute) as? String == kAXSheetRole,
              let parent = element(attribute(found, kAXParentAttribute)) else { return found }
        AXUIElementSetMessagingTimeout(parent, timeout)
        return parent
    }

    func isSame(as other: TargetWindow) -> Bool {
        switch (self, other) {
        case let (.other(a, _), .other(b, _)): CFEqual(a, b)
        case let (.own(a), .own(b)): a === b
        default: false
        }
    }

    var isFullScreen: Bool {
        switch self {
        case let .other(window, _): Self.attribute(window, "AXFullScreen") as? Bool ?? false
        case let .own(window): window.styleMask.contains(.fullScreen)
        }
    }

    var isResizable: Bool {
        switch self {
        case let .other(window, _):
            var settable = DarwinBoolean(false)
            return AXUIElementIsAttributeSettable(window, kAXSizeAttribute as CFString, &settable) == .success && settable.boolValue
        case let .own(window): return window.styleMask.contains(.resizable)
        }
    }

    var frame: CGRect? {
        switch self {
        case let .other(window, _):
            var origin = CGPoint.zero, size = CGSize.zero
            guard let p = Self.value(Self.attribute(window, kAXPositionAttribute)), AXValueGetValue(p, .cgPoint, &origin),
                  let s = Self.value(Self.attribute(window, kAXSizeAttribute)), AXValueGetValue(s, .cgSize, &size) else { return nil }
            return CGRect(origin: origin, size: size)
        case let .own(window): return Self.flipped(window.frame)
        }
    }

    /// Moves it, and says where it ended up.
    func move(to asked: CGRect, in visible: CGRect) throws(Problem) -> CGRect {
        let resizable = isResizable
        switch self {
        case let .own(window):
            var frame = asked
            if resizable {
                frame.size.width = max(asked.width, window.minSize.width)
                frame.size.height = max(asked.height, window.minSize.height)
            } else {
                frame.size = window.frame.size
            }
            frame.origin = TileLayout.origin(frame.size, asked: asked, in: visible, resizable: resizable)
            window.setFrame(Self.flipped(frame), display: true)
        case let .other(window, app):
            // With this on (for VoiceOver, or by some apps themselves), moves are animated and
            // sizes come out wrong.
            let enhanced = "AXEnhancedUserInterface"
            let wasEnhanced = Self.attribute(app, enhanced) as? Bool ?? false
            if wasEnhanced { AXUIElementSetAttributeValue(app, enhanced as CFString, kCFBooleanFalse) }
            defer { if wasEnhanced { AXUIElementSetAttributeValue(app, enhanced as CFString, kCFBooleanTrue) } }

            guard let now = frame else { throw .notAnswering }
            // Size first, so there's room for the move, and again after it: macOS limits a
            // size to the display the window is on.
            if resizable { Self.set(window, asked.size) }
            let first = resizable ? asked.origin : TileLayout.origin(now.size, asked: asked, in: visible, resizable: false)
            guard Self.set(window, first) else { throw .cannotMove }
            if resizable { Self.set(window, asked.size) }
            keepOnScreen(asked: asked, in: visible, resizable: resizable)
        }
        return frame ?? asked
    }

    /// Puts it right if the app gave it another size than asked. Also called a moment later,
    /// for apps that take their time.
    func keepOnScreen(asked: CGRect, in visible: CGRect, resizable: Bool) {
        guard case let .other(window, _) = self, let got = frame else { return }
        let origin = TileLayout.origin(got.size, asked: asked, in: visible, resizable: resizable)
        if abs(origin.x - got.minX) > 1 || abs(origin.y - got.minY) > 1 { Self.set(window, origin) }
    }

    // MARK: - Displays

    static var displays: [TileLayout.Display] {
        NSScreen.screens.map { .init(frame: flipped($0.frame), visible: flipped($0.visibleFrame)) }
    }

    /// Between AppKit's coordinates (from the bottom left of the main display) and
    /// Accessibility's (from its top left). The same both ways.
    static func flipped(_ rect: CGRect) -> CGRect {
        let height = NSScreen.screens.first?.frame.maxY ?? 0
        return CGRect(x: rect.minX, y: height - rect.maxY, width: rect.width, height: rect.height)
    }

    // MARK: - Accessibility values

    private static func attribute(_ element: AXUIElement, _ name: String) -> CFTypeRef? {
        var value: CFTypeRef?
        return AXUIElementCopyAttributeValue(element, name as CFString, &value) == .success ? value : nil
    }

    private static func element(_ value: CFTypeRef?) -> AXUIElement? {
        guard let value, CFGetTypeID(value) == AXUIElementGetTypeID() else { return nil }
        return (value as! AXUIElement)
    }

    private static func value(_ value: CFTypeRef?) -> AXValue? {
        guard let value, CFGetTypeID(value) == AXValueGetTypeID() else { return nil }
        return (value as! AXValue)
    }

    @discardableResult
    private static func set(_ window: AXUIElement, _ size: CGSize) -> Bool {
        var size = size
        guard let value = AXValueCreate(.cgSize, &size) else { return false }
        return AXUIElementSetAttributeValue(window, kAXSizeAttribute as CFString, value) == .success
    }

    @discardableResult
    private static func set(_ window: AXUIElement, _ origin: CGPoint) -> Bool {
        var origin = origin
        guard let value = AXValueCreate(.cgPoint, &origin) else { return false }
        return AXUIElementSetAttributeValue(window, kAXPositionAttribute as CFString, value) == .success
    }
}
