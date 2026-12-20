import AppKit
import Combine

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate, NSMenuItemValidation {
    private var statusItem: NSStatusItem?
    private let capture = CaptureController()
    private let prefs = Preferences.shared
    private var commandItems: [CommandID: NSMenuItem] = [:]
    private var subscriptions: Set<AnyCancellable> = []

    /// Delayed captures (menu only): title, mode, seconds.
    private let delayed: [(String, CaptureController.Mode, Int)] = [
        ("Area in 3 Seconds", .area, 3),
        ("Area in 10 Seconds", .area, 10),
        ("Full Screen in 3 Seconds", .fullScreen, 3),
        ("Full Screen in 10 Seconds", .fullScreen, 10),
    ]

    func applicationDidFinishLaunching(_ notification: Notification) {
        // Not visible for a menu bar app, but it gives windows their ⌘Z / ⌘C / ⌘S / ⌘W / ⌘,
        // shortcuts and text-field editing commands.
        NSApp.mainMenu = MainMenu.make()

        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
        item.button?.image = Brand.menuBarImage()
        item.menu = makeMenu()
        statusItem = item

        NSApp.appearance = prefs.appearance.nsAppearance
        prefs.$appearance.dropFirst()
            .sink { choice in MainActor.assumeIsolated { NSApp.appearance = choice.nsAppearance } }
            .store(in: &subscriptions)

        registerShortcuts(prefs.shortcuts, paused: false)
        // @Published emits before the value changes, so use the emitted values.
        prefs.$shortcuts.dropFirst()
            .sink { [weak self] shortcuts in
                MainActor.assumeIsolated { self?.registerShortcuts(shortcuts, paused: false) }
            }
            .store(in: &subscriptions)
        prefs.$isRecordingShortcut.dropFirst()
            .sink { [weak self] recording in
                MainActor.assumeIsolated {
                    guard let self else { return }
                    self.registerShortcuts(self.prefs.shortcuts, paused: recording)
                }
            }
            .store(in: &subscriptions)
    }

    private func run(_ id: CommandID, fromMenu: Bool) {
        let delay: TimeInterval = fromMenu ? 0.2 : 0 // let the menu fade before grabbing the screen
        switch id {
        case .area: capture.start(.area, delay: delay)
        case .fullScreen: capture.start(.fullScreen, delay: delay)
        case .text: capture.start(.text, delay: delay)
        case .scrolling: capture.start(.scrolling, delay: delay)
        case .fullPage: capture.start(.fullPage, delay: delay)
        case .lastArea: capture.start(.lastArea, delay: delay)
        }
    }

    /// (Re)registers global shortcuts and shows them in the menu.
    private func registerShortcuts(_ shortcuts: [CommandID: Shortcut], paused: Bool) {
        HotKeyCenter.shared.unregisterAll()
        var unavailable: Set<CommandID> = []
        defer { if !paused { prefs.unavailableShortcuts = unavailable } }
        for id in CommandID.allCases {
            let item = commandItems[id]
            guard !paused, let shortcut = shortcuts[id] else {
                item?.keyEquivalent = ""
                continue
            }
            let ok = HotKeyCenter.shared.register(keyCode: shortcut.keyCode, modifiers: shortcut.carbonModifiers) { [weak self] in
                self?.run(id, fromMenu: false)
            }
            if !ok { unavailable.insert(id) }
            item?.keyEquivalent = ok ? shortcut.key : ""
            item?.keyEquivalentModifierMask = shortcut.menuModifiers
        }
    }

    private func makeMenu() -> NSMenu {
        let menu = NSMenu()
        for id in CommandID.allCases {
            let item = NSMenuItem(title: id.title, action: #selector(runCommand(_:)), keyEquivalent: "")
            item.target = self
            item.representedObject = id.rawValue
            menu.addItem(item)
            commandItems[id] = item
        }

        let delayMenu = NSMenu()
        for (index, entry) in delayed.enumerated() {
            let item = NSMenuItem(title: entry.0, action: #selector(runDelayed(_:)), keyEquivalent: "")
            item.target = self
            item.tag = index
            delayMenu.addItem(item)
        }
        let delayItem = NSMenuItem(title: "Delayed Capture", action: nil, keyEquivalent: "")
        delayItem.submenu = delayMenu
        menu.addItem(delayItem)

        menu.addItem(.separator())
        let closePins = NSMenuItem(title: "Close All Pins", action: #selector(closeAllPins), keyEquivalent: "")
        closePins.target = self
        menu.addItem(closePins)

        menu.addItem(.separator())
        let settings = NSMenuItem(title: "Settings…", action: #selector(openSettings), keyEquivalent: ",")
        settings.target = self
        menu.addItem(settings)
        let about = NSMenuItem(title: "About Cropmark", action: #selector(openAbout), keyEquivalent: "")
        about.target = self
        menu.addItem(about)
        menu.addItem(NSMenuItem(title: "Quit Cropmark", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q"))
        return menu
    }

    @objc private func runCommand(_ sender: NSMenuItem) {
        guard let raw = sender.representedObject as? String, let id = CommandID(rawValue: raw) else { return }
        run(id, fromMenu: true)
    }

    @objc private func runDelayed(_ sender: NSMenuItem) {
        let entry = delayed[sender.tag]
        capture.start(entry.1, delay: 0.2, countdown: entry.2)
    }

    @objc private func closeAllPins() {
        capture.closeAllPins()
    }

    @objc func openSettings() {
        SettingsWindowController.shared.show(.general)
    }

    @objc func openAbout() {
        SettingsWindowController.shared.show(.about)
    }

    /// Links that start captures, for Logi Options+, Raycast, Shortcuts or Terminal:
    ///   cropmark://area   cropmark://fullscreen   cropmark://text
    ///   cropmark://scrolling   cropmark://fullpage   cropmark://lastarea   cropmark://settings
    /// (Hyphens and capitals are ignored, so cropmark://last-area works too.)
    func application(_ application: NSApplication, open urls: [URL]) {
        for url in urls where url.scheme?.lowercased() == "cropmark" {
            let action = (url.host ?? url.path).lowercased()
                .replacingOccurrences(of: "-", with: "")
                .trimmingCharacters(in: CharacterSet(charactersIn: "/"))
            if action == "settings" {
                openSettings()
            } else if let id = CommandID.allCases.first(where: { $0.rawValue.lowercased() == action }) {
                run(id, fromMenu: false)
            } else {
                Toast.show("Unknown Cropmark link", detail: url.absoluteString, symbol: "questionmark.circle")
            }
        }
    }

    /// Clicking the Dock icon brings open editors forward.
    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        true
    }

    func validateMenuItem(_ menuItem: NSMenuItem) -> Bool {
        if menuItem.action == #selector(closeAllPins) { return capture.hasPins }
        return true
    }
}

/// The app's menu bar. It shows while Cropmark is in the Dock (an editor or Settings is open);
/// its shortcuts work in Cropmark's windows either way.
enum MainMenu {
    @MainActor
    static func make() -> NSMenu {
        let main = NSMenu()

        let app = NSMenu(title: "Cropmark")
        app.addItem(NSMenuItem(title: "About Cropmark", action: #selector(AppDelegate.openAbout), keyEquivalent: ""))
        app.addItem(.separator())
        app.addItem(NSMenuItem(title: "Settings…", action: #selector(AppDelegate.openSettings), keyEquivalent: ","))
        app.addItem(.separator())
        app.addItem(NSMenuItem(title: "Hide Cropmark", action: #selector(NSApplication.hide(_:)), keyEquivalent: "h"))
        let hideOthers = NSMenuItem(title: "Hide Others", action: #selector(NSApplication.hideOtherApplications(_:)), keyEquivalent: "h")
        hideOthers.keyEquivalentModifierMask = [.command, .option]
        app.addItem(hideOthers)
        app.addItem(NSMenuItem(title: "Show All", action: #selector(NSApplication.unhideAllApplications(_:)), keyEquivalent: ""))
        app.addItem(.separator())
        app.addItem(NSMenuItem(title: "Quit Cropmark", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q"))
        main.addItem(submenu: app, title: "Cropmark")

        let file = NSMenu(title: "File")
        file.addItem(NSMenuItem(title: "Save…", action: #selector(EditorWindowController.saveDocument(_:)), keyEquivalent: "s"))
        file.addItem(NSMenuItem(title: "Close", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w"))
        main.addItem(submenu: file, title: "File")

        let edit = NSMenu(title: "Edit")
        edit.addItem(NSMenuItem(title: "Undo", action: Selector(("undo:")), keyEquivalent: "z"))
        let redo = NSMenuItem(title: "Redo", action: Selector(("redo:")), keyEquivalent: "z")
        redo.keyEquivalentModifierMask = [.command, .shift]
        edit.addItem(redo)
        edit.addItem(.separator())
        edit.addItem(NSMenuItem(title: "Cut", action: #selector(NSText.cut(_:)), keyEquivalent: "x"))
        edit.addItem(NSMenuItem(title: "Copy", action: #selector(NSText.copy(_:)), keyEquivalent: "c"))
        edit.addItem(NSMenuItem(title: "Paste", action: #selector(NSText.paste(_:)), keyEquivalent: "v"))
        edit.addItem(NSMenuItem(title: "Select All", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a"))
        main.addItem(submenu: edit, title: "Edit")

        let view = NSMenu(title: "View")
        view.addItem(NSMenuItem(title: "Zoom In", action: #selector(EditorCanvasView.zoomIn(_:)), keyEquivalent: "+"))
        // ⌘= is the same key as ⌘+ without Shift; accept both.
        let zoomInAlt = NSMenuItem(title: "Zoom In", action: #selector(EditorCanvasView.zoomIn(_:)), keyEquivalent: "=")
        zoomInAlt.isHidden = true
        zoomInAlt.allowsKeyEquivalentWhenHidden = true
        view.addItem(zoomInAlt)
        view.addItem(NSMenuItem(title: "Zoom Out", action: #selector(EditorCanvasView.zoomOut(_:)), keyEquivalent: "-"))
        view.addItem(NSMenuItem(title: "Actual Size", action: #selector(EditorCanvasView.zoomToActualSize(_:)), keyEquivalent: "0"))
        view.addItem(NSMenuItem(title: "Zoom to Fit", action: #selector(EditorCanvasView.zoomToFit(_:)), keyEquivalent: "9"))
        main.addItem(submenu: view, title: "View")

        let window = NSMenu(title: "Window")
        window.addItem(NSMenuItem(title: "Minimize", action: #selector(NSWindow.performMiniaturize(_:)), keyEquivalent: "m"))
        window.addItem(NSMenuItem(title: "Zoom", action: #selector(NSWindow.performZoom(_:)), keyEquivalent: ""))
        window.addItem(.separator())
        window.addItem(NSMenuItem(title: "Bring All to Front", action: #selector(NSApplication.arrangeInFront(_:)), keyEquivalent: ""))
        main.addItem(submenu: window, title: "Window")
        NSApp.windowsMenu = window

        return main
    }
}

private extension NSMenu {
    func addItem(submenu: NSMenu, title: String) {
        let item = NSMenuItem(title: title, action: nil, keyEquivalent: "")
        item.submenu = submenu
        addItem(item)
    }
}
