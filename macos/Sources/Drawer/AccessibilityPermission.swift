import AppKit

/// macOS lets an app press keys, or scroll, in other apps only with Accessibility permission.
@MainActor
enum AccessibilityPermission {
    static var granted: Bool { CGPreflightPostEventAccess() }

    private static var asking = false

    /// Explains what needs the permission and offers to open System Settings. Shown each time
    /// it's missing: macOS's own prompt comes only once, and is easy to miss.
    ///
    /// `turnOff` is a button that switches the feature off instead. The app in front gets the
    /// focus back unless System Settings opens.
    static func ask(_ why: String, turnOff: (title: String, action: @MainActor () -> Void)? = nil) {
        guard !asking else { return }
        asking = true
        defer { asking = false }
        let previous = NSWorkspace.shared.frontmostApplication
        NSApp.activate()
        let alert = NSAlert()
        alert.messageText = "Accessibility permission needed"
        alert.informativeText = """
            \(why)

            Turn on Drawer in System Settings → Privacy & Security → Accessibility, then try again. If it's already on, remove Drawer (and any Cropmark) from that list with the − button, then try again.
            """
        alert.addButton(withTitle: "Open System Settings")
        alert.addButton(withTitle: "Not Now").keyEquivalent = "\u{1b}"
        if let turnOff { alert.addButton(withTitle: turnOff.title) }
        switch alert.runModal() {
        case .alertFirstButtonReturn:
            // Puts this build (its current signature) in the list: a grant for an earlier one,
            // such as the old Cropmark.app, doesn't cover it.
            _ = CGRequestPostEventAccess()
            if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility") {
                NSWorkspace.shared.open(url)
            }
            return
        case .alertThirdButtonReturn: turnOff?.action()
        default: break
        }
        previous?.activate()
    }
}
