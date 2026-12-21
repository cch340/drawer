import AppKit
import Carbon.HIToolbox
import Combine
import SwiftUI

/// The snippets as the Snippets window and Settings see them.
@MainActor
final class TypemarkModel: ObservableObject {
    @Published var library = SnippetLibrary()
    @Published var status = TypemarkController.Status.off
    /// What the Snippets window shows on the right.
    @Published var pane: SnippetsPane?
    /// Put the focus in the abbreviation box (a new snippet).
    @Published var focusAbbreviation = false
    /// What the last import or export did.
    @Published var notice: String?
}

/// Typemark: type an abbreviation in any app, and it becomes its text. A port of the Windows
/// app's `typemark/src/app.rs`, for what macOS's own text replacement doesn't do: every app,
/// dates and other variables, blanks to fill in, formatting, patterns, and a search.
///
/// `KeyWatcher` finds the abbreviation and holds back the key that finished it. This deletes
/// the abbreviation, types (or pastes) the text, and then sends that key after all.
@MainActor
final class TypemarkController {
    enum Status: Equatable {
        case off, paused, needsPermission, on
        /// macOS is keeping keys from every app but the one in front.
        case secureInput
        /// The snippets couldn't be read.
        case failed(String)

        var message: String {
            switch self {
            case .off: "Typemark is off (turn it on in General)"
            case .paused: "Paused: the keyboard isn't watched"
            case .needsPermission: "Needs Accessibility permission to see and type abbreviations"
            case .on: "On: watching the keyboard for abbreviations"
            case .secureInput: "Waiting: macOS is protecting a password field, or an app has Secure Keyboard Entry on"
            case .failed(let why): "The snippets couldn't be opened: \(why)"
            }
        }
    }

    let model = TypemarkModel()
    private let settings = TypemarkSettings.shared
    private let url: URL
    /// False for the debug harness: no keyboard watching, typing or saving.
    private let live: Bool
    private(set) var enabled = false
    private var loadProblem: String?
    private var watcher: KeyWatcher?
    private var permissionTimer: Timer?
    private var subscriptions: Set<AnyCancellable> = []
    private var saveTask: Task<Void, Never>?
    private var unsaved = false
    private var composing = false
    private var snippetsWindow: NSWindow?
    private var panel: ClipmarkPanel?
    private var panelKeys: Any?
    /// What was on the clipboard before a snippet was pasted, and the paste's change count.
    private var savedClipboard: (items: [[NSPasteboard.PasteboardType: Data]], text: String?, change: Int)?
    private var restoreTask: Task<Void, Never>?

    /// Text with more characters than this is pasted rather than typed.
    private static let typeAtMost = 200
    /// How long the app gets to read a pasted snippet before the clipboard is put back.
    private static let restoreAfter: Duration = .milliseconds(600)
    /// After a paste, how long until the keys that follow it: web-based apps take ⌘V from the
    /// menu, so a Return right behind it could be read first.
    private static let afterPaste: Duration = .milliseconds(150)
    /// How long the app in front gets to take the keys back from a panel that closed.
    private static let refocus: Duration = .milliseconds(80)

    init(url: URL = SnippetLibrary.defaultURL, library: SnippetLibrary? = nil, live: Bool = true) {
        self.url = url
        self.live = live
        if let library {
            model.library = library
        } else {
            do { model.library = try SnippetLibrary.load(url) } catch { loadProblem = error.localizedDescription }
        }
        // @Published emits before the value changes, so the sinks run after it.
        model.$library.dropFirst().removeDuplicates()
            .sink { [weak self] _ in Task { @MainActor in self?.libraryChanged() } }
            .store(in: &subscriptions)
        settings.objectWillChange
            .sink { [weak self] _ in Task { @MainActor in self?.apply() } }
            .store(in: &subscriptions)
        guard live else { return }
        Preferences.shared.$isRecordingShortcut.dropFirst()
            .sink { [weak self] _ in Task { @MainActor in self?.updateSuspended() } }
            .store(in: &subscriptions)
        NSWorkspace.shared.notificationCenter.publisher(for: NSWorkspace.didActivateApplicationNotification)
            .sink { [weak self] _ in MainActor.assumeIsolated { self?.updateApp() } }
            .store(in: &subscriptions)
        DistributedNotificationCenter.default().publisher(for: Notification.Name(kTISNotifySelectedKeyboardInputSourceChanged as String))
            .receive(on: DispatchQueue.main)
            .sink { [weak self] _ in MainActor.assumeIsolated { self?.updateInputMethod() } }
            .store(in: &subscriptions)
    }

    /// Switches Typemark on or off (Settings › General). Off, the keyboard isn't watched. The
    /// snippets are kept. `ask` explains the permission if it's missing (the person just
    /// switched it on).
    func setEnabled(_ on: Bool, ask: Bool = false) {
        enabled = on
        if !on {
            closePanel()
            snippetsWindow?.close()
        } else if ask, live, !AXIsProcessTrusted() {
            requestPermission()
        }
        apply()
    }

    /// The dialog for the missing permission, once the click or key that needed it is dealt with.
    private func requestPermission() {
        RunLoop.main.perform {
            MainActor.assumeIsolated {
                Permission.askForAccessibility("Typemark watches for abbreviations as you type and types their text for you, which macOS allows only with this permission. What you type is never saved.")
            }
        }
    }

    /// Before Drawer quits: what was typed into the Snippets window last, and the clipboard.
    func finish() {
        save()
        restoreClipboard()
        watcher?.stop()
    }

    // MARK: - Watching

    /// Watches the keyboard, or stops, as the settings, the permission and the switch say.
    private func apply() {
        guard live else { model.status = enabled ? (settings.paused ? .paused : .on) : .off; return }
        let wanted = enabled && !settings.paused && loadProblem == nil
        let allowed = AXIsProcessTrusted()
        if wanted, allowed, watcher == nil {
            let w = KeyWatcher { [weak self] in self?.found($0) }
            if w.start() { watcher = w }
        } else if !(wanted && allowed), let w = watcher {
            w.stop()
            watcher = nil
        }
        updateRules()
        updateApp()
        updateInputMethod()
        // The permission arrives, and goes, without a notification.
        if wanted, permissionTimer == nil {
            permissionTimer = Timer.scheduledTimer(withTimeInterval: 2, repeats: true) { [weak self] _ in
                MainActor.assumeIsolated {
                    guard let self, AXIsProcessTrusted() != (self.watcher != nil) else { return }
                    self.apply()
                }
            }
            permissionTimer?.tolerance = 0.5
        } else if !wanted {
            permissionTimer?.invalidate()
            permissionTimer = nil
        }
        refreshStatus()
    }

    /// What Settings says; asked again while it's open (the permission and protected password
    /// fields come and go).
    func refreshStatus() {
        guard live else { return }
        let status: Status = if let loadProblem {
            .failed(loadProblem)
        } else if !enabled {
            .off
        } else if settings.paused {
            .paused
        } else if watcher?.isWorking != true || !AXIsProcessTrusted() {
            .needsPermission
        } else if IsSecureEventInputEnabled() {
            .secureInput
        } else {
            .on
        }
        if model.status != status { model.status = status }
    }

    private func updateRules() {
        let entries = SnippetMatcher.entries(model.library, expand: settings.expand)
        let excluded = settings.excludedApps.map { $0.lowercased() }
        watcher?.update { $0.entries = entries; $0.excluded = excluded }
    }

    private func updateApp() {
        guard let app = NSWorkspace.shared.frontmostApplication else { return }
        let typing = TypingApp(name: app.localizedName ?? "", bundleID: app.bundleIdentifier ?? "", pid: app.processIdentifier)
        watcher?.update { $0.app = typing }
    }

    /// With an input method (Pinyin, Kotoeri), the keys aren't the text they make.
    private func updateInputMethod() {
        guard let source = TISCopyCurrentKeyboardInputSource()?.takeRetainedValue(),
              let raw = TISGetInputSourceProperty(source, kTISPropertyInputSourceType) else { return }
        composing = Unmanaged<CFString>.fromOpaque(raw).takeUnretainedValue() != kTISTypeKeyboardLayout
        updateSuspended()
    }

    private func updateSuspended() {
        // In the Snippets window an abbreviation is typed to be named, not used (Try It is there).
        let suspended = composing || panel != nil || snippetsWindow?.isKeyWindow == true || Preferences.shared.isRecordingShortcut
        watcher?.update { $0.suspended = suspended }
    }

    // MARK: - The snippets

    private func libraryChanged() {
        updateRules()
        guard live, loadProblem == nil else { return }
        unsaved = true
        saveTask?.cancel()
        saveTask = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(600))
            guard !Task.isCancelled else { return }
            self?.save()
        }
    }

    private func save() {
        saveTask?.cancel()
        guard live, unsaved else { return }
        do {
            try model.library.save(url)
            unsaved = false
        } catch {
            Toast.show("Couldn't save the snippets", detail: error.localizedDescription, symbol: "exclamationmark.triangle.fill", duration: 4)
        }
    }

    /// Makes a snippet of `text` (Clipmark's Save as Snippet), and opens it to give it an
    /// abbreviation. It types exactly what was copied.
    func newSnippet(from text: String) {
        let group = model.library.group(named: "From Clipmark")
        let id = model.library.addSnippet(to: group)
        model.library.updateSnippet(id) { $0.text = SnippetRenderer.escaped(text) }
        showSnippets(.snippet(id))
        model.focusAbbreviation = true
    }

    /// False when the snippets here couldn't be read: they can't be exported or added to.
    var hasLibrary: Bool { loadProblem == nil }

    /// What an import adds to: the snippets here, or none if they're only the untouched examples.
    var libraryToImportInto: SnippetLibrary { model.library == .starter() ? SnippetLibrary() : model.library }

    /// Adds another Drawer's snippets (Settings › General › Import). The examples a new Drawer
    /// starts with make way for them, unless they've been changed.
    func importLibrary(_ library: SnippetLibrary) -> (added: Int, skipped: Int)? {
        guard hasLibrary else { return nil }
        var merged = libraryToImportInto
        let result = merged.add(SnippetImport.found(in: library), source: "Imported")
        if result.added > 0 { model.library = merged }
        return result
    }

    // MARK: - Expanding

    private func found(_ pending: PendingExpansion) {
        // Another app has the focus by now: the held key has nowhere to go.
        guard NSWorkspace.shared.frontmostApplication?.processIdentifier == pending.pid else { return }
        guard enabled, !settings.paused, !IsSecureEventInputEnabled(), panel == nil,
              let snippet = model.library.snippet(pending.match.snippet) else { return giveBack(pending) }
        use(snippet, pending.match, pending)
    }

    /// Puts `snippet` in, after the fill-in form if it has blanks. `pending` is nil when it was
    /// chosen in the search.
    private func use(_ snippet: Snippet, _ match: SnippetMatch, _ pending: PendingExpansion?) {
        let text = model.library.fullText(snippet)
        let fields = SnippetRenderer.fields(text)
        guard !fields.isEmpty else { return insert(text, snippet, match, pending, values: [:]) }
        let form = FillFormModel(abbreviation: snippet.abbreviation, template: text, formatted: snippet.formatted, fields: fields, captured: match.captureValues)
        form.onAnswer = { [weak self] values in
            guard let self else { return }
            self.closePanel()
            guard self.live else { return print("FORM \(snippet.abbreviation) \(values.map { "\($0.sorted { $0.key < $1.key })" } ?? "cancelled")") }
            self.afterPanel(pending?.pid) {
                if let values { self.insert(text, snippet, match, pending, values: values) } else if let pending { self.giveBack(pending) }
            }
        }
        // Leaving for another window cancels, and types nothing there.
        openPanel(FillForm(model: form), keys: form.key) { [weak self] in self?.closePanel() }
    }

    /// Runs `then` once the app in front has the keys again, if it's still `pid`.
    private func afterPanel(_ pid: pid_t?, _ then: @escaping @MainActor () -> Void) {
        let pid = pid ?? NSWorkspace.shared.frontmostApplication?.processIdentifier
        Task {
            try? await Task.sleep(for: Self.refocus)
            guard NSWorkspace.shared.frontmostApplication?.processIdentifier == pid, !IsSecureEventInputEnabled() else { return }
            then()
        }
    }

    private func giveBack(_ pending: PendingExpansion) {
        Typist.post(pending.heldKey, flags: pending.heldFlags)
    }

    /// Deletes the abbreviation and types (or pastes) the snippet's text.
    private func insert(_ template: String, _ snippet: Snippet, _ match: SnippetMatch, _ pending: PendingExpansion?, values: [String: String]) {
        let rendered = SnippetRenderer.render(template, clipboard: { [savedClipboard] in
            // While a snippet is on the clipboard, what was there before it.
            savedClipboard.map(\.text) ?? NSPasteboard.general.string(forType: .string)
        }, values: values.merging(match.captureValues) { a, _ in a })
        // Right away, the held key was the abbreviation's last character: it never arrived.
        Typist.press(kVK_Delete, times: match.chars - (match.separator == nil && pending != nil ? 1 : 0))
        var back = rendered.cursorBack
        var pasted = false
        if snippet.formatted {
            let formatted = FormattedSnippet(rendered, letterCase: match.letterCase)
            back = formatted.cursorBack
            let item = NSPasteboardItem()
            item.setString(formatted.plain, forType: .string)
            item.setString(formatted.html, forType: .html)
            if let rtf = formatted.rtf { item.setData(rtf, forType: .rtf) }
            pasted = paste(item)
            if !pasted { Typist.type(formatted.plain) }
        } else {
            let text = match.letterCase.apply(rendered.text)
            // Typed, a Return would send a chat message and a Tab would leave the field.
            if text.count > Self.typeAtMost || text.contains(where: { $0.isNewline || $0 == "\t" }) {
                let item = NSPasteboardItem()
                item.setString(text, forType: .string)
                pasted = paste(item)
            }
            if !pasted { Typist.type(text) }
        }
        // Then the space or punctuation that ended the abbreviation, and back to {cursor}.
        let separator = match.separator != nil ? pending : nil
        let finish = {
            if let separator { self.giveBack(separator) }
            if back > 0 { Typist.press(kVK_LeftArrow, times: back + (separator == nil ? 0 : 1)) }
        }
        guard pasted, separator != nil || back > 0 else { return finish() }
        let pid = NSWorkspace.shared.frontmostApplication?.processIdentifier
        Task {
            try? await Task.sleep(for: Self.afterPaste)
            if NSWorkspace.shared.frontmostApplication?.processIdentifier == pid { finish() }
        }
    }

    /// Pastes `item`, marked so that Clipmark and other clipboard managers don't keep it, and
    /// puts back what was on the clipboard a moment later. False if the clipboard refused.
    private func paste(_ item: NSPasteboardItem) -> Bool {
        let pasteboard = NSPasteboard.general
        // A second snippet before the first was put back keeps the first one's copy.
        let before = savedClipboard?.items ?? Self.copyToPutBack(pasteboard)
        let text = savedClipboard.map(\.text) ?? pasteboard.string(forType: .string)
        item.setData(Data(), forType: ClipboardIO.ownMarker)
        item.setData(Data(), forType: .init("org.nspasteboard.TransientType"))
        pasteboard.clearContents()
        let ok = pasteboard.writeObjects([item])
        savedClipboard = (before, text, pasteboard.changeCount)
        restoreTask?.cancel()
        guard ok else { restoreClipboard(); return false }
        Typist.press(kVK_ANSI_V, flags: .maskCommand)
        restoreTask = Task { [weak self] in
            try? await Task.sleep(for: Self.restoreAfter)
            guard !Task.isCancelled else { return }
            self?.restoreClipboard()
        }
        return true
    }

    /// What's on `pasteboard`, in every type, to put back after a paste. Nothing when an app
    /// marked it private: a password manager wipes what it copied after a while, but only if the
    /// clipboard hasn't changed since, so a password put back would stay there for good.
    static func copyToPutBack(_ pasteboard: NSPasteboard) -> [[NSPasteboard.PasteboardType: Data]] {
        let items = pasteboard.pasteboardItems ?? []
        let types = Set((pasteboard.types ?? []) + items.flatMap(\.types))
        guard types.isDisjoint(with: ClipboardIO.privateMarkers) else { return [] }
        return items.map { item in
            Dictionary(item.types.compactMap { type in item.data(forType: type).map { (type, $0) } }, uniquingKeysWith: { a, _ in a })
        }
    }

    private func restoreClipboard() {
        guard let saved = savedClipboard else { return }
        savedClipboard = nil
        let pasteboard = NSPasteboard.general
        guard pasteboard.changeCount == saved.change else { return } // something new was copied since
        pasteboard.clearContents()
        let items = saved.items.filter { !$0.isEmpty }.map { types in
            let item = NSPasteboardItem()
            for (type, data) in types { item.setData(data, forType: type) }
            item.setData(Data(), forType: ClipboardIO.ownMarker) // Clipmark has it already
            return item
        }
        if !items.isEmpty { pasteboard.writeObjects(items) }
    }

    /// `text` as it would read once typed: each abbreviation expanded, blanks at their first
    /// value. For the Try It box and the harness; types nothing.
    static func simulate(_ text: String, library: SnippetLibrary, expand: ExpandWhen, onExpand: (Snippet, SnippetMatch) -> Void = { _, _ in }) -> String {
        var state = TypingState(), out = ""
        let rules = TypingState.Rules(entries: SnippetMatcher.entries(library, expand: expand))
        for ch in text {
            out.append(ch)
            guard let match = state.key(.characters(String(ch)), rules: rules), let snippet = library.snippet(match.snippet) else { continue }
            onExpand(snippet, match)
            out.removeLast(match.chars + (match.separator == nil ? 0 : 1))
            out += preview(snippet, in: library, match: match) + (match.separator.map(String.init) ?? "")
        }
        return out
    }

    /// What a snippet types now, an empty blank showing its name.
    static func preview(_ snippet: Snippet, in library: SnippetLibrary, match: SnippetMatch? = nil) -> String {
        let text = library.fullText(snippet)
        let blanks = SnippetRenderer.fields(text).map { ($0.id, $0.initial.isEmpty ? "‹\($0.name)›" : $0.initial) }
        let values = Dictionary(blanks, uniquingKeysWith: { a, _ in a }).merging(match?.captureValues ?? [:]) { a, _ in a }
        let rendered = SnippetRenderer.render(text, clipboard: { "‹clipboard›" }, values: values)
        let letterCase = match?.letterCase ?? .asIs
        return snippet.formatted ? FormattedSnippet(rendered, letterCase: letterCase).plain : letterCase.apply(rendered.text)
    }

    // MARK: - Windows

    func showSnippets(_ pane: SnippetsPane? = nil) {
        guard enabled else { return }
        closePanel()
        if let pane { model.pane = pane } else if model.pane == nil { model.pane = model.library.all.first.map { .snippet($0.snippet.id) } }
        if snippetsWindow == nil {
            let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 900, height: 640),
                                  styleMask: [.titled, .closable, .miniaturizable, .resizable], backing: .buffered, defer: false)
            window.title = "Snippets"
            window.isReleasedWhenClosed = false
            window.contentMinSize = NSSize(width: 760, height: 500)
            window.contentView = NSHostingView(rootView: SnippetsView(model: model, controller: self))
            window.center()
            for name in [NSWindow.didBecomeKeyNotification, NSWindow.didResignKeyNotification, NSWindow.willCloseNotification] {
                NotificationCenter.default.publisher(for: name, object: window)
                    .sink { [weak self] note in
                        let closing = note.name == NSWindow.willCloseNotification
                        Task { @MainActor in
                            self?.updateSuspended()
                            if closing { self?.save() }
                        }
                    }
                    .store(in: &subscriptions)
            }
            snippetsWindow = window
        }
        guard let window = snippetsWindow else { return }
        DockPresence.track(window)
        NSApp.activate()
        window.makeKeyAndOrderFront(nil)
    }

    /// The search over every snippet that's on: the one chosen goes into the app in front.
    func toggleSearch() {
        if panel != nil { return closePanel() }
        guard enabled else { return }
        let front = NSWorkspace.shared.frontmostApplication?.processIdentifier
        let search = SnippetSearchModel(library: model.library)
        search.onPick = { [weak self] snippet in
            guard let self else { return }
            self.closePanel()
            guard self.live else { return print("PICKED \(snippet?.abbreviation ?? "nothing")") }
            guard let snippet else { return }
            guard AXIsProcessTrusted() else { return self.requestPermission() }
            self.afterPanel(front) { self.use(snippet, SnippetMatch(snippet: snippet.id, chars: 0), nil) }
        }
        openPanel(SnippetSearch(model: search), keys: search.key) { [weak self] in self?.closePanel() }
    }

    /// Opens a panel that takes the keys while the app in front stays in front (as Clipmark's
    /// history does), above the middle of the screen the pointer is on.
    private func openPanel(_ view: some View, keys: @escaping (NSEvent) -> Bool, onLeave: @escaping () -> Void) {
        closePanel()
        let host = NSHostingView(rootView: view)
        host.frame = NSRect(origin: .zero, size: host.fittingSize)
        host.autoresizingMask = [.width, .height]
        let background = NSVisualEffectView(frame: host.frame)
        background.material = .popover
        background.blendingMode = .behindWindow
        background.state = .active
        background.wantsLayer = true
        background.layer?.cornerRadius = 14
        background.layer?.cornerCurve = .continuous
        background.layer?.masksToBounds = true
        background.addSubview(host)
        let panel = ClipmarkPanel(contentRect: host.frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = true
        panel.level = .popUpMenu
        panel.isReleasedWhenClosed = false
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .transient]
        panel.hidesOnDeactivate = false
        panel.contentView = background
        panel.onResignKey = onLeave
        if let visible = (NSScreen.underMouse ?? NSScreen.main)?.visibleFrame {
            panel.setFrameOrigin(NSPoint(x: visible.midX - host.frame.width / 2,
                                         y: max(visible.minY, visible.midY - host.frame.height / 2 + visible.height * 0.08)))
        }
        self.panel = panel
        updateSuspended()
        panel.makeKeyAndOrderFront(nil)
        focusFirstField(panel)
        Task { [weak self, weak panel] in // SwiftUI makes the field in its first layout
            try? await Task.sleep(for: .milliseconds(50))
            if let self, let panel, panel === self.panel, !(panel.firstResponder is NSTextView) { self.focusFirstField(panel) }
        }
        panelKeys = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            let handled = MainActor.assumeIsolated {
                guard let self, let panel = self.panel, event.window === panel else { return false }
                // Return and Esc belong to an input method while it's writing.
                if (panel.firstResponder as? NSTextView)?.hasMarkedText() == true { return false }
                return keys(event)
            }
            return handled ? nil : event
        }
    }

    private func focusFirstField(_ panel: NSPanel) {
        func field(in view: NSView) -> NSTextField? {
            if let f = view as? NSTextField, f.isEditable { return f }
            for sub in view.subviews { if let f = field(in: sub) { return f } }
            return nil
        }
        panel.contentView?.layoutSubtreeIfNeeded()
        if let view = panel.contentView, let first = field(in: view) { panel.makeFirstResponder(first) }
    }

    private func closePanel() {
        guard let panel else { return }
        self.panel = nil
        if let panelKeys { NSEvent.removeMonitor(panelKeys) }
        panelKeys = nil
        panel.onResignKey = nil
        panel.orderOut(nil)
        updateSuspended()
    }

    // MARK: - For the debug harness

    func showFormForTesting(_ abbreviation: String) -> Bool {
        guard let snippet = model.library.snippet(abbreviation: abbreviation) else { return false }
        use(snippet, SnippetMatch(snippet: snippet.id, chars: abbreviation.count, separator: " "), nil)
        return panel != nil
    }
}
