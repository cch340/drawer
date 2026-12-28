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
    var sharingType: NSWindow.SharingType {
        settings.hideFromCapture && !Self.showInCaptures ? .none : .readOnly
    }

    /// Opens an image clip in Cropmark's editor (`AppDelegate` sets it): the clip, its picture and
    /// its pixels per point. The edited picture comes back through `replaceImage`.
    var onEditImage: (Int64, CGImage, CGFloat) -> Void = { _, _, _ in }
    /// Makes a Typemark snippet of a clip's text (`AppDelegate` sets it), offered while Typemark is on.
    var onSaveSnippet: (String) -> Void = { _ in }
    var canSaveSnippet = false { didSet { model.canSaveSnippet = canSaveSnippet } }

    /// How many clips the popup lists, at most (the history is pruned to the setting anyway).
    private let listLimit = 5000
    /// How often the clipboard is checked.
    private static let watchInterval: TimeInterval = 0.4

    /// Paste in order, while it runs: the collection's rows and which is on the clipboard.
    private struct Queue {
        var ids: [Int64]
        var index: Int
        var name: String
        var collection: Int64
    }
    private var queue: Queue?
    /// Goes up with each paste in order, so a step scheduled for an earlier one does nothing.
    private var queueGeneration = 0
    private var queueMonitor: Any?
    private var queuePanel: NSPanel?
    let queueStatus = PasteInOrderStatus()
    /// After a ⌘V, how long until the next row goes on the clipboard (the app reads it first).
    private static let queueSettle: Duration = .milliseconds(250)
    /// Marks the ⌘V Clipmark posts, so paste in order doesn't count it as the person's.
    nonisolated static let ownEventMark: Int64 = 0x434C_4D4B // "CLMK"

    /// Text actions over the text selected in any app.
    private(set) lazy var textActions = TextActionsController(self)

    init(store: ClipStore, live: Bool) {
        self.store = store
        self.live = live
        model.thumbLoader = { [weak store] id in store?.thumbPNG(id) }
        model.imageLoader = { [weak store] id in store?.imagePNG(id) }
        model.onEditingEnded = { [weak self] in self?.focusSearchSoon() }
        model.onAction = { [weak self] action in self?.handle(action) }
    }

    /// Clipmark with the real history (its key from the Keychain).
    static func open() throws -> ClipmarkController {
        let store = try ClipStore(url: ClipStore.defaultURL, key: try HistoryKey().load())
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
            stopQueue()
            textActions.stop()
        }
    }

    /// What's on the clipboard now isn't a copy to keep.
    func skipClipboardChange() {
        lastChangeCount = NSPasteboard.general.changeCount
    }

    // MARK: - Watching the clipboard

    private func checkClipboard() {
        let pasteboard = NSPasteboard.general
        guard pasteboard.changeCount != lastChangeCount, !textActions.isReading else { return }
        lastChangeCount = pasteboard.changeCount
        guard !settings.paused else { return }
        let app = NSWorkspace.shared.frontmostApplication
        let ownApp = app?.processIdentifier == ProcessInfo.processInfo.processIdentifier
        // Copies made in Drawer's own windows come from Cropmark (the editor, Copy Text).
        let name = ownApp ? "Cropmark" : (app?.localizedName ?? "")
        let snapshot = ClipboardIO.read(pasteboard)
        guard case .keep(let clip) = ClipboardIO.decide(snapshot, appName: name, bundleID: app?.bundleIdentifier ?? "", settings: settings),
              !textActions.explains(app: app?.processIdentifier ?? 0, clip.text)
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
        model.fuzzySearch = settings.fuzzySearch
        model.load(clips: clips, collections: store.collections())
    }

    /// The history, pinned clips first and then the newest, and after it the collections' rows.
    var clips: [Clip] { store.list(limit: listLimit) }

    func clearHistory() {
        store.clearUnpinned()
        reload()
    }

    func applySettings() {
        store.prune(keep: settings.maxClips)
        panel?.sharingType = sharingType
        if panel != nil { reload() }
        if !settings.textActions { textActions.stop() }
    }

    // MARK: - The popup

    var isPopupOpen: Bool { panel != nil }

    func togglePopup() {
        isPopupOpen ? hidePopup() : showPopup()
    }

    /// Opens the popup over the app in front, centered on the screen under the pointer (always
    /// the same place, like Cropmark's editor). `at` places it exactly (top-left, global points;
    /// the harness). `search` starts with a search for that text, none of it taken as a filter.
    func showPopup(at: CGPoint? = nil, search: String = "") {
        guard enabled, panel == nil else { return }
        // In this order: the selection starts on the newest clip of the list as it is now.
        reload()
        model.reset()
        if !search.isEmpty { model.searchFor(search) }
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
        CaptureVisibility.show(panel)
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
        // The search box takes the typing at once. SwiftUI's focus doesn't reach a panel that
        // isn't key yet, so the field is made first responder here, once the panel is, and
        // again a moment later: SwiftUI only makes the field's view during its first layout.
        focusSearch(in: panel)
        focusSearchSoon()

        keyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            let handled = MainActor.assumeIsolated {
                guard let self, event.window === self.panel else { return false }
                // Keys that belong to an input method (Return and Esc while writing Chinese, say).
                if (self.panel?.firstResponder as? NSTextView)?.hasMarkedText() == true { return false }
                return self.model.key(event)
            }
            return handled ? nil : event
        }
    }

    /// The search box takes the typing again in a moment, once SwiftUI has laid the popup out
    /// (unless a clip is being edited by then).
    private func focusSearchSoon() {
        guard let panel else { return }
        Task { [weak self, weak panel] in
            try? await Task.sleep(for: .milliseconds(50))
            guard let self, let panel, panel === self.panel, self.model.editing == nil else { return }
            self.focusSearch(in: panel)
        }
    }

    private func focusSearch(in panel: NSPanel) {
        func field(in view: NSView) -> NSTextField? {
            if let f = view as? NSTextField, f.isEditable { return f }
            for sub in view.subviews { if let f = field(in: sub) { return f } }
            return nil
        }
        panel.contentView?.layoutSubtreeIfNeeded() // SwiftUI makes the field's view in layout
        if let view = panel.contentView, let search = field(in: view) {
            panel.makeFirstResponder(search)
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
        case .pasteInOrder(let from):
            startQueue(from: from)
        case .editText(let id, let text):
            do {
                try store.updateText(id, text)
            } catch {
                Toast.show("Couldn't change the clip", detail: error.localizedDescription, symbol: "exclamationmark.triangle.fill", duration: 3)
            }
            reload()
        case .editImage(let id):
            guard let png = store.imagePNG(id), let (image, scale) = ClipboardIO.picture(png: png) else {
                Toast.show("Couldn't open that image", symbol: "exclamationmark.triangle.fill")
                return
            }
            hidePopup()
            onEditImage(id, image, scale)
        case .deleteCollection(let id):
            deleteCollection(id)
        case .rereadCollection(let id):
            rereadCollection(id)
        case .saveSnippet(let id):
            guard let clip = store.get(id) else { return }
            hidePopup()
            onSaveSnippet(clip.text)
        }
    }

    /// Puts a picture edited in Cropmark back in clip `id`, at `scale` pixels per point.
    func replaceImage(_ id: Int64, with image: CGImage, scale: CGFloat) throws {
        guard let clip = ClipboardIO.imageClip(image, png: scale == 1 ? nil : ImageExport.pngData(image, scale: scale), source: "") else {
            throw ClipStoreError.message("The picture couldn't be saved.")
        }
        try store.updateImage(id, clip)
        model.forgetImage(id)
        if panel != nil { reload() }
    }

    /// What a paste does once the clip is on the clipboard.
    enum PasteStep { case typeCommandV, askForPermission, leaveOnClipboard }

    /// Without the permission, a dialog explains it once each time Drawer runs. After that the
    /// clip is just left on the clipboard: Settings › General and the menu still say what's missing.
    static func pasteStep(allowed: Bool, asked: Bool) -> PasteStep {
        allowed ? .typeCommandV : asked ? .leaveOnClipboard : .askForPermission
    }

    private var askedToPaste = false

    /// Puts the clip on the clipboard, closes the popup, and types ⌘V into the app in front.
    func paste(_ id: Int64, plain: Bool = false) {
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
        switch Self.pasteStep(allowed: Permission.accessibility.granted, asked: askedToPaste) {
        case .typeCommandV:
            // Let the panel finish going away so the keystroke lands in the app underneath.
            Task {
                try? await Task.sleep(for: .milliseconds(60))
                Self.typeCommandV()
            }
        case .askForPermission:
            askedToPaste = true
            askForPermission("The clip is copied, so you can paste it with ⌘V. To paste it for you, Drawer has to press ⌘V in the app you're in, which macOS allows only with this permission.")
        case .leaveOnClipboard:
            Toast.show("Copied: press ⌘V to paste", symbol: "doc.on.clipboard")
        }
    }

    /// The dialog for a missing Accessibility permission. In a moment, so the key or click that
    /// asked for the paste is dealt with first.
    private func askForPermission(_ why: String) {
        RunLoop.main.perform {
            MainActor.assumeIsolated { Permission.askForAccessibility(why) }
        }
    }

    private static func typeCommandV() {
        let source = CGEventSource(stateID: .combinedSessionState)
        for down in [true, false] {
            guard let event = CGEvent(keyboardEventSource: source, virtualKey: CGKeyCode(kVK_ANSI_V), keyDown: down) else { continue }
            event.flags = .maskCommand
            event.setIntegerValueField(.eventSourceUserData, value: ownEventMark)
            event.post(tap: .cghidEventTap)
        }
    }

    // MARK: - Collections (rows from Cropmark's Split Rows)

    func collections() -> [ClipStore.Collection] {
        store.collections()
    }

    /// Keeps the rows Cropmark split from a table as a new collection named `name`. Each row is
    /// an image with the row's text (searchable, and pasted as Settings › Table rows says).
    /// Returns how many were kept.
    func addCollection(name: String, rows: [(image: CGImage, text: String)]) throws -> Int {
        let clips = Self.rowClips(rows)
        _ = try store.addCollection(name: name, rows: clips)
        if panel != nil { reload() }
        return clips.count
    }

    /// Keeps the rows Cropmark split from a table as ordinary clips at the top of the history,
    /// row 1 first. Returns how many were sent.
    func addRowsToHistory(_ rows: [(image: CGImage, text: String)]) throws -> Int {
        let clips = Self.rowClips(rows)
        try store.addRows(clips)
        store.prune(keep: settings.maxClips)
        if panel != nil { reload() }
        return clips.count
    }

    /// Adds rows to the end of collection `id` (the next page of a table); returns how many
    /// rows it holds now.
    func appendToCollection(_ id: Int64, rows: [(image: CGImage, text: String)]) throws -> Int {
        let total = try store.appendToCollection(id, rows: Self.rowClips(rows))
        if panel != nil { reload() }
        return total
    }

    func deleteCollection(_ id: Int64) {
        if queue?.collection == id { stopQueue() }
        store.deleteCollection(id)
        if panel != nil { reload() }
    }

    /// Collections being read again, so choosing it twice doesn't do the work twice.
    private var rereading: Set<Int64> = []

    /// Reads the text of a collection's pictures again and corrects what was misread when the
    /// rows were split (`RowReread`).
    private func rereadCollection(_ id: Int64) {
        guard let name = store.collections().first(where: { $0.id == id })?.name, !rereading.contains(id) else { return }
        let rows = store.list(limit: 0).filter { $0.collection == id }.compactMap { clip in
            store.imagePNG(clip.id).map { RowReread.Row(id: clip.id, png: $0, text: clip.text) }
        }
        guard !rows.isEmpty else { return Toast.show("“\(name)” has no pictures to read", symbol: "info.circle.fill") }
        rereading.insert(id)
        Toast.show("Reading \(rows.count) row\(rows.count == 1 ? "" : "s") again…", symbol: "text.viewfinder", duration: 3)
        Task { [weak self] in
            let changed = await Task.detached(priority: .userInitiated) { RowReread.run(rows, read: TextRecognizer.words(in:)) }.value
            guard let self else { return }
            self.rereading.remove(id)
            do {
                let count = try self.store.correctRows(changed.map { ($0.id, $0.old, $0.new) })
                if self.panel != nil { self.reload() }
                Toast.show("Read “\(name)” again", detail: count == 0 ? "Nothing to correct" : "Corrected the text of \(count) row\(count == 1 ? "" : "s")",
                           symbol: "checkmark.circle.fill")
            } catch {
                Toast.show("Couldn't correct the rows", detail: error.localizedDescription, symbol: "exclamationmark.triangle.fill", duration: 3)
            }
        }
    }

    private static func rowClips(_ rows: [(image: CGImage, text: String)]) -> [NewClip] {
        rows.compactMap { row in
            var clip = ClipboardIO.imageClip(row.image, source: "Cropmark")
            clip?.text = row.text
            return clip
        }
    }

    // MARK: - Paste in order

    /// Paste in order from row `from`: it's pasted now, then each ⌘V the person presses in any
    /// app pastes the next row of its collection, until the last one or Esc. ⌘V and Esc are
    /// watched with a global key monitor, which (like posting ⌘V) needs Accessibility; it only
    /// listens, so the keys still reach the app.
    func startQueue(from id: Int64) {
        guard let clip = store.get(id), let collection = clip.collection else { return }
        let rows = store.list(limit: listLimit).filter { $0.collection == collection }.sorted { $0.position < $1.position }
        let ids = rows.map(\.id)
        guard let start = ids.firstIndex(of: id) else { return }
        if live, !AXIsProcessTrusted() {
            hidePopup()
            askForPermission("Paste in order notices each ⌘V you press, to get the next row ready, which macOS allows only with this permission.")
            return
        }
        stopQueue()
        queueGeneration += 1
        let name = store.collections().first { $0.id == collection }?.name ?? "Rows"
        queue = Queue(ids: ids, index: start, name: name, collection: collection)
        updateQueueStatus()
        showQueuePanel()
        // The harness stops here: it never touches the clipboard or watches keys.
        guard live else { return hidePopup() }
        paste(id, plain: false)
        queueMonitor = NSEvent.addGlobalMonitorForEvents(matching: .keyDown) { [weak self] event in
            let own = event.cgEvent?.getIntegerValueField(.eventSourceUserData) == ClipmarkController.ownEventMark
            let flags = event.modifierFlags.intersection([.command, .control, .option])
            let isPaste = flags == .command && (event.keyCode == UInt16(kVK_ANSI_V) || event.charactersIgnoringModifiers?.lowercased() == "v")
            let isEscape = event.keyCode == UInt16(kVK_Escape)
            guard !own, isPaste || isEscape else { return }
            MainActor.assumeIsolated { isPaste ? self?.queuePasted() : self?.stopQueue() }
        }
        // The next row goes on once Clipmark's own ⌘V has been read.
        scheduleQueueNext(after: .milliseconds(60) + Self.queueSettle * 2)
    }

    private func queuePasted() {
        guard queue != nil else { return }
        scheduleQueueNext(after: Self.queueSettle)
    }

    private func scheduleQueueNext(after delay: Duration) {
        let generation = queueGeneration
        Task { [weak self] in
            try? await Task.sleep(for: delay)
            guard let self, self.queueGeneration == generation else { return }
            self.queueNext()
        }
    }

    /// The next row onto the clipboard; past the last one, paste in order ends.
    private func queueNext() {
        guard var q = queue else { return }
        q.index += 1
        guard q.index < q.ids.count else { return stopQueue() }
        queue = q
        if let clip = store.get(q.ids[q.index]) {
            do {
                try ClipboardIO.write(clip, store: store, plain: false, rowsAs: settings.rowsAs)
                lastChangeCount = NSPasteboard.general.changeCount
            } catch {
                NSLog("Clipmark couldn't put the next row on the clipboard: \(error.localizedDescription)")
            }
        }
        updateQueueStatus()
    }

    func stopQueue() {
        queue = nil
        if let queueMonitor { NSEvent.removeMonitor(queueMonitor) }
        queueMonitor = nil
        queuePanel?.orderOut(nil)
        queuePanel = nil
        updateQueueStatus()
    }

    var isPastingInOrder: Bool { queue != nil }

    private func updateQueueStatus() {
        if let queue {
            queueStatus.collection = queue.name
            queueStatus.row = queue.index + 1
            queueStatus.total = queue.ids.count
        } else {
            queueStatus.total = 0
        }
    }

    /// The panel at the bottom of the screen under the pointer, without taking the focus.
    private func showQueuePanel() {
        guard queuePanel == nil else { return }
        let host = NSHostingView(rootView: PasteInOrderPanel(status: queueStatus, onStop: { [weak self] in self?.stopQueue() }))
        host.frame = NSRect(origin: .zero, size: PasteInOrderPanel.size)
        let panel = NSPanel(contentRect: host.frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = true
        panel.level = .statusBar
        panel.isReleasedWhenClosed = false
        panel.becomesKeyOnlyIfNeeded = true
        panel.hidesOnDeactivate = false
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .transient]
        panel.sharingType = sharingType
        CaptureVisibility.show(panel)
        panel.contentView = host
        if let visible = (NSScreen.underMouse ?? NSScreen.main)?.visibleFrame {
            panel.setFrameOrigin(NSPoint(x: visible.midX - host.frame.width / 2, y: visible.minY + 24))
        }
        panel.orderFrontRegardless()
        queuePanel = panel
    }

    // MARK: - For the debug harness

    /// The paste-in-order panel over sample rows, without pasting or watching keys.
    func showQueueForTesting(from id: Int64) {
        setEnabled(true)
        startQueue(from: id)
    }

    /// The popup over this store, with a search and a filter already chosen, and the selected
    /// clip being edited if asked.
    func showPopupForTesting(at: CGPoint, query: String?, filter: String?, edit: Bool = false) {
        setEnabled(true)
        showPopup(at: at)
        if let query { model.query = query }
        if let filter, let f = ClipFilter.fixed.first(where: { $0.title.lowercased() == filter.lowercased() }) {
            model.filter = f
        } else if let filter, let c = store.collections().first(where: { $0.name.lowercased().hasPrefix(filter.lowercased()) }) {
            model.filter = .collection(c.id) // --filter invoices: a collection, by the start of its name
        }
        if edit { model.startEdit() }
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
