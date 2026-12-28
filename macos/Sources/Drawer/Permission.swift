import AppKit

/// What macOS lets Drawer do only once the person allows it in System Settings. Settings ›
/// General lists them, and the menu bar menu says when one is missing.
@MainActor
enum Permission: CaseIterable {
    /// Seeing the screen.
    case screenRecording
    /// Pressing keys, scrolling and noticing key presses in other apps.
    case accessibility

    /// For the harness: shows every permission as missing.
    static var pretendMissing = false

    var title: String {
        switch self {
        case .screenRecording: "Screen Recording"
        case .accessibility: "Accessibility"
        }
    }

    /// What doesn't work without it.
    var uses: String {
        switch self {
        case .screenRecording: "Needed for every screenshot, Copy Text, scrolling and full page capture, and screen recording."
        case .accessibility: "Needed for Clipmark to paste for you, paste in order, text actions, Typemark, Tilemark, full page capture, and showing the shortcuts you press in a recording."
        }
    }

    var granted: Bool {
        if Self.pretendMissing { return false }
        return switch self {
        case .screenRecording: ScreenCapturer.hasPermission
        case .accessibility: CGPreflightPostEventAccess()
        }
    }

    /// Whether a tool that's on uses it. (Cropmark's full page capture, Clipmark,
    /// Typemark and Tilemark all need Accessibility.)
    static func needed(cropmark: Bool, clipmark: Bool, typemark: Bool = false, tilemark: Bool = false, screenmark: Bool = false) -> [Permission] {
        (cropmark || screenmark ? [.screenRecording] : []) + (cropmark || clipmark || typemark || tilemark ? [.accessibility] : [])
    }

    static var anyMissing: Bool {
        needed(cropmark: Preferences.shared.cropmarkEnabled, clipmark: Preferences.shared.clipmarkEnabled,
               typemark: Preferences.shared.typemarkEnabled, tilemark: Preferences.shared.tilemarkEnabled, screenmark: Preferences.shared.screenmarkEnabled).contains { !$0.granted }
    }

    /// Opens its page in System Settings. Asking macOS first puts this build (its current
    /// signature) in the list there: a grant for an earlier one, such as the old Cropmark.app,
    /// doesn't cover it. (The first time, macOS shows a prompt of its own too.)
    func openSystemSettings() {
        let page: String
        switch self {
        case .screenRecording:
            _ = CGRequestScreenCaptureAccess()
            page = "Privacy_ScreenCapture"
        case .accessibility:
            _ = CGRequestPostEventAccess()
            page = "Privacy_Accessibility"
        }
        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?\(page)") {
            NSWorkspace.shared.open(url)
        }
    }

    private static var asking = false

    /// Explains what needs Accessibility and offers to open System Settings. The app in front
    /// gets the focus back unless System Settings opens.
    static func askForAccessibility(_ why: String) {
        guard !asking else { return }
        asking = true
        defer { asking = false }
        let previous = NSWorkspace.shared.frontmostApplication
        NSApp.comeForward()
        let alert = NSAlert()
        alert.messageText = "Accessibility permission needed"
        alert.informativeText = """
            \(why)

            Turn on Drawer in System Settings → Privacy & Security → Accessibility, then try again. If it's already on, remove Drawer (and any Cropmark) from that list with the − button, then try again.
            """
        alert.addButton(withTitle: "Open System Settings")
        alert.addButton(withTitle: "Not Now").keyEquivalent = "\u{1b}"
        if alert.runModal() == .alertFirstButtonReturn {
            Permission.accessibility.openSystemSettings()
        } else {
            previous?.activate()
        }
    }
}
