import AppKit

/// Drawer lives in the menu bar, but while an editor or Settings window is open it
/// behaves like a normal app: Dock icon, a place in ⌘Tab, and its own menu bar.
/// When the last of those windows closes it goes back to menu-bar only.
@MainActor
enum DockPresence {
    private static var observers: [ObjectIdentifier: NSObjectProtocol] = [:]

    static func track(_ window: NSWindow) {
        let id = ObjectIdentifier(window)
        if observers[id] == nil {
            observers[id] = NotificationCenter.default.addObserver(
                forName: NSWindow.willCloseNotification, object: window, queue: .main
            ) { _ in
                MainActor.assumeIsolated { untrack(id) }
            }
        }
        if NSApp.activationPolicy() != .regular {
            NSApp.setActivationPolicy(.regular)
        }
    }

    private static func untrack(_ id: ObjectIdentifier) {
        if let observer = observers.removeValue(forKey: id) {
            NotificationCenter.default.removeObserver(observer)
        }
        guard observers.isEmpty else { return }
        // Wait for the closing window to finish going away, then leave the Dock.
        Task {
            try? await Task.sleep(for: .milliseconds(150))
            if observers.isEmpty, NSApp.activationPolicy() != .accessory {
                NSApp.setActivationPolicy(.accessory)
            }
        }
    }
}

extension NSApplication {
    /// Puts Drawer in front, for a window it's about to show. Use this, not `activate()`: since macOS 14
    /// that only asks, and macOS says no when what the person did wasn't a click on Drawer, such as
    /// Return in Drawer's panel, which leaves the app behind it in front. The window then opened
    /// behind that app, without the keyboard, as if nothing had happened.
    func comeForward() {
        activate(ignoringOtherApps: true)
    }
}
