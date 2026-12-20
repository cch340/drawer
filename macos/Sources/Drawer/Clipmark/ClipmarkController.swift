import AppKit
import Carbon.HIToolbox
import SwiftUI

/// Clipmark: watches the clipboard, keeps what's copied in the history, and opens the popup
/// that pastes it back. A port of the Windows app's `clipmark/src/app.rs`.
///
/// macOS has no clipboard-changed notification, so the clipboard's `changeCount` is checked a
/// few times a second (as Mac clipboard managers do). The popup is a non-activating panel: it
/// takes typing while the app the user was in stays frontmost, so a paste (⌘V, posted as an
/// event) goes straight back to that app.
@MainActor
final class ClipmarkController {
    let store: ClipStore
    private let settings = ClipmarkSettings.shared
    private let model = ClipmarkPopupModel()
    private var panel: ClipmarkPanel?
    private var keyMonitor: Any?
    private var watchTimer: Timer?
    private var lastChangeCount = NSPasteboard.general.changeCount
    /// False for the debug harness: no clipboard watching, no pasting into other apps.
    private let live: Bool
    private(set) var enabled = false
    /// The harness's `--show-in-captures`: lets a screenshot see the popup whatever the setting.
    static var showInCaptures = false
    private var sharingType: NSWindow.SharingType {
        settings.hideFromCapture && !Self.showInCaptures ? .none : .readOnly
    }

    /// How many clips the popup lists, at most (the history is pruned to the setting anyway).
    private let listLimit = 5000
    /// How often the clipboard is checked.
    private static let watchInterval: TimeInterval = 0.4

    init(store: ClipStore, live: Bool) {
        self.store = store
        self.live = live
        model.thumbLoader = { [weak store] id in store?.thumbPNG(id) }
        model.onAction = { [weak self] action in self?.handle(action) }
    }

    /// Clipmark with the real history (its key from the Keychain).
    static func open() throws -> ClipmarkController {
        let store = try ClipStore(url: ClipStore.defaultURL, key: try HistoryKey.load())
        return ClipmarkController(store: store, live: true)
    }

    /// Switches Clipmark on or off (Settings › General). Off, it doesn't watch the clipboard and
    /// the popup closes. The history is kept.
    func setEnabled(_ on: Bool) {
        enabled = on
        if on && live {
            lastChangeCount = NSPasteboard.general.changeCount // what was copied while off isn't kept
            watchTimer?.invalidate()
            watchTimer = Timer.scheduledTimer(withTimeInterval: Self.watchInterval, repeats: true) { [weak self] _ in
                MainActor.assumeIsolated { self?.checkClipboard() }
            }
            watchTimer?.tolerance = 0.1
        } else {
            watchTimer?.invalidate()
            watchTimer = nil
            hidePopup()
        }
    }

    // MARK: - Watching the clipboard

    private func checkClipboard() {
        let pasteboard = NSPasteboard.general
        guard pasteboard.changeCount != lastChangeCount else { return }
        lastChangeCount = pasteboard.changeCount
        guard !settings.paused else { return }
        let app = NSWorkspace.shared.frontmostApplication
        let ownApp = app?.processIdentifier == ProcessInfo.processInfo.processIdentifier
        // Copies made in Drawer's own windows come from Cropmark (the editor, Copy Text).
        let name = ownApp ? "Cropmark" : (app?.localizedName ?? "")
        let snapshot = ClipboardIO.read(pasteboard)
        guard case .keep(let clip) = ClipboardIO.decide(snapshot, appName: name, bundleID: app?.bundleIdentifier ?? "", settings: settings)
        else { return }
        do {
            try store.add(clip)
            store.prune(keep: settings.maxClips)
            if panel != nil { reload() }
        } catch {
            NSLog("Clipmark couldn't keep a clip: \(error.localizedDescription)")
        }
    }

    /// Reads the list again (after a change, or when the popup opens).
    func reload() {
        model.rowsAs = settings.rowsAs
        model.load(clips: store.list(limit: listLimit), collections: store.collections())
    }

    func clearHistory() {
        store.clearUnpinned()
        reload()
    }

    func applySettings() {
        store.prune(keep: settings.maxClips)
        panel?.sharingType = sharingType
        if panel != nil { reload() }
    }

    // MARK: - The popup

    var isPopupOpen: Bool { panel != nil }

    func togglePopup() {
        isPopupOpen ? hidePopup() : showPopup()
    }

    /// Opens the popup over the app in front, centered on the screen under the pointer (always
    /// the same place, like Cropmark's editor). `at` places it exactly (top-left, global points;
    /// the harness).
    func showPopup(at: CGPoint? = nil) {
        guard enabled, panel == nil else { return }
        model.reset()
        reload()
        let host = NSHostingView(rootView: ClipmarkPopupView(model: model))
        host.frame = NSRect(origin: .zero, size: clipmarkPopupSize)
        host.autoresizingMask = [.width, .height]
        // The blur behind it, always drawn as active: Drawer isn't the frontmost app while the
        // popup is open, and an inactive material turns flat gray.
        let background = NSVisualEffectView(frame: host.frame)
        background.material = .popover
        background.blendingMode = .behindWindow
        background.state = .active
        background.wantsLayer = true
        background.layer?.cornerRadius = 16
        background.layer?.cornerCurve = .continuous
        background.layer?.masksToBounds = true
        background.addSubview(host)
        let panel = ClipmarkPanel(contentRect: host.frame, styleMask: [.borderless, .nonactivatingPanel],
                                  backing: .buffered, defer: false)
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = true
        panel.level = .popUpMenu
        panel.isReleasedWhenClosed = false
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .transient]
        panel.hidesOnDeactivate = false
        panel.sharingType = sharingType
        panel.contentView = background
        panel.onResignKey = { [weak self] in self?.hidePopup() }

        let screen = NSScreen.underMouse ?? NSScreen.main
        if let at, let primary = NSScreen.screens.first {
            panel.setFrameTopLeftPoint(NSPoint(x: at.x, y: primary.frame.maxY - at.y))
        } else if let visible = screen?.visibleFrame {
            // A little above the middle, as Settings sits.
            let size = clipmarkPopupSize
            panel.setFrameOrigin(NSPoint(x: visible.midX - size.width / 2,
                                         y: max(visible.minY, visible.midY - size.height / 2 + visible.height * 0.05)))
        }
        self.panel = panel
        panel.makeKeyAndOrderFront(nil)

        keyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            let handled = MainActor.assumeIsolated {
                guard let self, event.window === self.panel else { return false }
                return self.model.key(event)
            }
            return handled ? nil : event
        }
    }

    func hidePopup() {
        guard let panel else { return }
        self.panel = nil
        if let keyMonitor { NSEvent.removeMonitor(keyMonitor) }
        keyMonitor = nil
        panel.onResignKey = nil
        panel.orderOut(nil)
    }

    private func handle(_ action: PopupAction) {
        switch action {
        case .close: hidePopup()
        case .paste(let id, let plain): paste(id, plain: plain)
        case .togglePin(let id):
            if let clip = store.get(id) { store.setPinned(id, !clip.pinned); reload() }
        case .delete(let id):
            store.delete(id)
            reload()
        case .move(let id, let by):
            if store.moveInCollection(id, by: by) {
                reload()
                model.move(Int(by))
            }
        case .pasteInOrder:
            break // stage 2: Split Rows
        }
    }

    /// Puts the clip on the clipboard, closes the popup, and types ⌘V into the app in front.
    private func paste(_ id: Int64, plain: Bool) {
        guard let clip = store.get(id) else { return }
        do {
            try ClipboardIO.write(clip, store: store, plain: plain, rowsAs: settings.rowsAs)
        } catch {
            Toast.show("Couldn't paste that", detail: error.localizedDescription, symbol: "exclamationmark.triangle.fill")
            return
        }
        lastChangeCount = NSPasteboard.general.changeCount // our own paste: not a new clip
        store.touch(id)
        hidePopup()
        guard live else { return }
        guard CGPreflightPostEventAccess() else {
            Toast.show("Copied: press ⌘V to paste", detail: "To paste for you, Drawer needs Accessibility permission.",
                       symbol: "doc.on.clipboard", duration: 3)
            Self.askForPostEventAccessOnce()
            return
        }
        // Let the panel finish going away so the keystroke lands in the app underneath.
        Task {
            try? await Task.sleep(for: .milliseconds(60))
            Self.typeCommandV()
        }
    }

    private static func askForPostEventAccessOnce() {
        let key = "askedForPostEventAccess"
        guard !UserDefaults.standard.bool(forKey: key) else { return }
        UserDefaults.standard.set(true, forKey: key)
        _ = CGRequestPostEventAccess()
    }

    private static func typeCommandV() {
        let source = CGEventSource(stateID: .combinedSessionState)
        for down in [true, false] {
            guard let event = CGEvent(keyboardEventSource: source, virtualKey: CGKeyCode(kVK_ANSI_V), keyDown: down) else { continue }
            event.flags = .maskCommand
            event.post(tap: .cghidEventTap)
        }
    }

    // MARK: - For the debug harness

    /// The popup over this store, with a search and a filter already chosen.
    func showPopupForTesting(at: CGPoint, query: String?, filter: String?) {
        setEnabled(true)
        showPopup(at: at)
        if let query { model.query = query }
        if let filter, let f = ClipFilter.fixed.first(where: { $0.title.lowercased() == filter.lowercased() }) { model.filter = f }
    }
}

/// The popup's window: borderless, takes key status without activating Drawer, and closes
/// when it loses it (a click elsewhere).
final class ClipmarkPanel: NSPanel {
    var onResignKey: (() -> Void)?
    override var canBecomeKey: Bool { true }
    override func resignKey() {
        super.resignKey()
        onResignKey?()
    }
}
