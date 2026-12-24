import AppKit
import ApplicationServices
import Carbon.HIToolbox

/// Text actions, the part that touches other apps: reading the selection, showing the panel over
/// it, and putting the result back. A port of the Windows app's `clipmark/src/app/selection.rs`.
///
/// - The selection is copied: ⌘C is pressed in the app, the copy read, and what was on the
///   clipboard put back at once. None of that joins the history. (Accessibility can be asked for
///   the selected text instead, but editors built on a web page give only part of it, or lose its
///   line breaks.)
/// - The keys of the shortcut must be let go first, or the app sees them held with the C.
/// - An action with a shortcut of its own runs without the panel. What it did is said in a toast
///   when it doesn't show in the text.
/// - In a terminal ⌘C is only Copy (on Windows, Ctrl+C stops the running program), so its
///   selection is read. A result is only copied there: pasted, it would land on the command line.
@MainActor
final class TextActionsController {
    /// An app that was asked to copy its selection. Some write a copy in two goes, or only after
    /// `copyWithin`; neither is a copy the person made.
    struct Asked {
        var app: pid_t
        /// What was selected, once it's been read.
        var text: String?
        var until: Date

        /// Whether a copy of `text` from `app` is only what was asked for.
        func explains(app: pid_t, _ text: String?, now: Date) -> Bool {
            now < until && app == self.app && (self.text == nil || self.text == text)
        }
    }

    /// What a single action, run without the panel, comes to.
    enum Doing: Equatable {
        case replace(String)
        /// Copy the text, then say this.
        case copy(String, title: String, detail: String)
        case search(String)
        /// There's nothing to do: why.
        case say(String)
    }

    private unowned let clipmark: ClipmarkController
    private var panel: FloatingPanel?
    /// The selection is being read, or a result put in: one at a time.
    private var work: Task<Void, Never>?
    /// ⌘C was pressed, and the clipboard's change isn't a copy to keep.
    private(set) var isReading = false
    private var asked: Asked?
    /// What was on the clipboard before a result was pasted, and the paste's change count.
    private var saved: (items: [[NSPasteboard.PasteboardType: Data]], change: Int)?
    private var restoreTask: Task<Void, Never>?

    private static let step: Duration = .milliseconds(15)
    /// How long the shortcut's keys may be held.
    private static let releaseWithin: TimeInterval = 3
    /// How long the app gets to copy. Past it, nothing was selected.
    private static let copyWithin: TimeInterval = 0.6
    /// How long after asking for a copy one may still be only that.
    private static let lateWithin: TimeInterval = 2
    /// How long the app in front gets to take the keys back from the panel.
    private static let refocus: Duration = .milliseconds(80)
    /// How long the app gets to read a pasted result before the clipboard is put back.
    private static let restoreAfter: Duration = .milliseconds(600)

    init(_ clipmark: ClipmarkController) { self.clipmark = clipmark }

    // MARK: - What to do

    /// What `action` comes to over `text`.
    static func doing(_ action: TextAction, _ source: TextSource, _ text: String, offset: TextAction.Offset = TextAction.localOffset) -> Doing {
        if action == .search {
            // Without a selection, the history opens as it always does.
            if case .selection = source { return .search(TextAction.searchTerm(text) ?? "") }
            return .search("")
        }
        let (source, text) = TextActionsModel.checked(source, text)
        if let why = source.why { return .say(why) }
        guard let outcome = action.apply(text, offset: offset) else { return .say(action.nothing) }
        if source.isReplaced(by: outcome) { return .replace(outcome.text) }
        if outcome.copyOnly { return .copy(outcome.text, title: outcome.text, detail: "Copied") }
        return .copy(outcome.text, title: "Copied", detail: source == .clipboard
            ? "Nothing was selected, so \(action.name) used the text you copied last"
            : "This text can't be changed here, so paste the result where you want it")
    }

    private static let terminals: Set<String> = [
        "com.apple.terminal", "com.googlecode.iterm2", "net.kovidgoyal.kitty", "com.github.wez.wezterm", "org.alacritty", "io.alacritty", "co.zeit.hyper",
        "dev.warp.warp-stable", "com.mitchellh.ghostty", "org.tabby", "com.raphaelamorim.rio", "com.termius-dmg.mac", "com.termius.mac",
    ]

    static func isTerminal(_ bundleID: String) -> Bool { terminals.contains(bundleID.lowercased()) }

    // MARK: - Starting

    /// The Text actions shortcut was pressed, or that of one action (`run`).
    func start(_ run: TextAction?) {
        if panel != nil { return closePanel() }
        guard work == nil else { return }
        if clipmark.isPopupOpen {
            // Its own shortcut closes the history again, as the history's does.
            if run == .search { clipmark.hidePopup() }
            return
        }
        guard AXIsProcessTrusted() else {
            RunLoop.main.perform { // once the click or key that needed it is dealt with
                MainActor.assumeIsolated {
                    Permission.askForAccessibility("Text actions read the text you selected by pressing ⌘C in the app you're in, and put the result back with ⌘V, which macOS allows only with this permission.")
                }
            }
            return
        }
        // A result still on its way to being replaced by what was on the clipboard before it.
        restoreClipboard()
        guard let app = NSWorkspace.shared.frontmostApplication else { return }
        work = Task { [weak self] in
            await self?.read(app, run)
            self?.work = nil
        }
    }

    /// Clipmark or Text actions was switched off, or Drawer quits.
    func stop() {
        closePanel()
        work?.cancel()
        restoreClipboard()
    }

    private static func isInFront(_ app: NSRunningApplication) -> Bool {
        NSWorkspace.shared.frontmostApplication?.processIdentifier == app.processIdentifier
    }

    /// Whether ⌘, ⌥, ⌃, ⇧ or the key of any of these shortcuts is down.
    private static func areKeysHeld(_ run: TextAction?) -> Bool {
        let state = CGEventSourceStateID.combinedSessionState
        if !CGEventSource.flagsState(state).isDisjoint(with: [.maskCommand, .maskAlternate, .maskControl, .maskShift]) { return true }
        guard let key = Preferences.shared.shortcuts[run?.command ?? .textActions]?.keyCode else { return false }
        return CGEventSource.keyState(state, key: CGKeyCode(key))
    }

    private func read(_ app: NSRunningApplication, _ run: TextAction?) async {
        let deadline = Date(timeIntervalSinceNow: Self.releaseWithin)
        while Self.areKeysHeld(run) {
            try? await Task.sleep(for: Self.step)
            guard Date() < deadline, !Task.isCancelled else { return }
        }
        guard Self.isInFront(app) else { return }

        let name = app.localizedName ?? "", bundleID = app.bundleIdentifier ?? ""
        let focus = FocusedElement(in: app.processIdentifier)
        if ClipmarkSettings.shared.ignores(appName: name, bundleID: bundleID) {
            return got(app, run, .nothing("\(name) is one of the apps Clipmark leaves alone (Settings › Clipmark)."), "")
        }
        if focus.isPassword || IsSecureEventInputEnabled() {
            return got(app, run, .nothing("A password field, or an app protecting what's typed in it, has the keyboard, so the text is left alone."), "")
        }
        let pasteboard = NSPasteboard.general
        let before = TypemarkController.copyToPutBack(pasteboard)
        // Nothing of a private copy is used.
        let lastCopied = before.isEmpty ? "" : pasteboard.string(forType: .string) ?? ""
        let change = pasteboard.changeCount
        isReading = true
        asked = Asked(app: app.processIdentifier, text: nil, until: Date(timeIntervalSinceNow: Self.lateWithin))
        Typist.press(KeyboardLayout.keyCode(forCommand: "c") ?? kVK_ANSI_C, flags: .maskCommand)

        let copyBy = Date(timeIntervalSinceNow: Self.copyWithin)
        // Changed, but maybe still being written: an emptied clipboard isn't the copy yet.
        while pasteboard.changeCount == change || pasteboard.types?.isEmpty != false, Date() < copyBy, !Task.isCancelled {
            try? await Task.sleep(for: Self.step)
        }
        let types = Set(pasteboard.types ?? [])
        let copied = pasteboard.changeCount != change && !types.isEmpty
        let text = copied ? pasteboard.string(forType: .string) ?? "" : lastCopied
        if pasteboard.changeCount != change { ClipboardIO.putBack(before, on: pasteboard) }
        clipmark.skipClipboardChange()
        isReading = false
        guard !Task.isCancelled else { return }
        guard copied else { return got(app, run, .clipboard, text) }
        asked?.text = text
        guard types.isDisjoint(with: ClipboardIO.privateMarkers) else {
            return got(app, run, .nothing("The app marked this text private, so it's left alone."), "")
        }
        got(app, run, .selection(editable: !focus.isWebPage && !Self.isTerminal(bundleID)), text)
    }

    /// Whether a copy just made is only the selection being read, late or twice.
    func explains(app: pid_t, _ text: String?) -> Bool {
        asked?.explains(app: app, text, now: Date()) ?? false
    }

    /// The text is known, or why there's none: open the panel over it, or run the one action.
    private func got(_ app: NSRunningApplication, _ run: TextAction?, _ source: TextSource, _ text: String) {
        guard clipmark.enabled else { return }
        guard let action = run else {
            return open(source, text) { [weak self] in self?.answered($0, app) }
        }
        switch Self.doing(action, source, text) {
        case .replace(let text): put(text, in: app)
        case .copy(let text, let title, let detail):
            copy(text)
            Toast.show(title, detail: detail, duration: 3)
        case .search(let text): clipmark.showPopup(search: text)
        case .say(let why): Toast.show(action.name, detail: why, symbol: "info.circle.fill", duration: 3)
        }
    }

    // MARK: - The panel

    private func open(_ source: TextSource, _ text: String, _ onAnswer: @escaping (TextActionsModel.Answer) -> Void) {
        closePanel()
        let model = TextActionsModel(source, text)
        model.onAnswer = { [weak self] answer in
            self?.closePanel()
            onAnswer(answer)
        }
        panel = FloatingPanel(TextActionsPanel(model: model), sharing: clipmark.sharingType, keys: model.key) { [weak self] in self?.closePanel() }
    }

    private func closePanel() {
        panel?.close()
        panel = nil
    }

    private func answered(_ answer: TextActionsModel.Answer, _ app: NSRunningApplication) {
        switch answer {
        case .replace(let text):
            work = Task { [weak self] in
                try? await Task.sleep(for: Self.refocus)
                self?.work = nil
                if !Task.isCancelled { self?.put(text, in: app) }
            }
        case .copy(let text): copy(text)
        case .search(let text): clipmark.showPopup(search: text)
        case .nothing: break
        }
    }

    // MARK: - The result

    /// Pastes the result over the selection, keeping what was on the clipboard to put back.
    private func put(_ text: String, in app: NSRunningApplication) {
        guard Self.isInFront(app), !IsSecureEventInputEnabled() else {
            copy(text)
            return Toast.show("Copied", detail: "\(app.localizedName ?? "The app") isn't in front any more, so paste the result yourself", duration: 3)
        }
        restoreClipboard()
        let pasteboard = NSPasteboard.general
        let before = TypemarkController.copyToPutBack(pasteboard)
        let item = NSPasteboardItem()
        item.setString(text, forType: .string)
        item.setData(Data(), forType: ClipboardIO.ownMarker)
        item.setData(Data(), forType: .init("org.nspasteboard.TransientType"))
        pasteboard.clearContents()
        guard pasteboard.writeObjects([item]) else {
            ClipboardIO.putBack(before, on: pasteboard)
            return Toast.show("Couldn't paste the result", symbol: "exclamationmark.triangle.fill")
        }
        saved = (before, pasteboard.changeCount)
        clipmark.skipClipboardChange()
        Typist.press(KeyboardLayout.keyCode(forCommand: "v") ?? kVK_ANSI_V, flags: .maskCommand)
        restoreTask = Task { [weak self] in
            try? await Task.sleep(for: Self.restoreAfter)
            if !Task.isCancelled { self?.restoreClipboard() }
        }
    }

    /// An ordinary copy, which joins the history like any other.
    private func copy(_ text: String) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        asked = nil // the same text as was selected is still a copy to keep
    }

    /// Puts back what was on the clipboard before a result was pasted, unless something was
    /// copied since.
    private func restoreClipboard() {
        restoreTask?.cancel()
        guard let saved else { return }
        self.saved = nil
        guard NSPasteboard.general.changeCount == saved.change else { return }
        ClipboardIO.putBack(saved.items, on: .general)
        clipmark.skipClipboardChange()
    }

    // MARK: - For the debug harness

    /// The panel over `text`. Choosing prints what it came to; nothing is copied or pasted.
    func showForTesting(_ source: TextSource, _ text: String, query: String?) {
        let model = TextActionsModel(source, text)
        model.onAnswer = { [weak self] answer in
            self?.closePanel()
            print("PICKED \(answer)")
        }
        if let query { model.query = query }
        panel = FloatingPanel(TextActionsPanel(model: model), sharing: clipmark.sharingType, keys: model.key) { [weak self] in self?.closePanel() }
    }
}

/// What Accessibility says about the thing with the focus in an app.
@MainActor
private struct FocusedElement {
    private var role = "", subrole = ""

    init(in app: pid_t) {
        let application = AXUIElementCreateApplication(app)
        // An app that's stuck mustn't hold Drawer up.
        AXUIElementSetMessagingTimeout(application, 0.25)
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(application, kAXFocusedUIElementAttribute as CFString, &value) == .success,
              let value, CFGetTypeID(value) == AXUIElementGetTypeID() else { return }
        let element = value as! AXUIElement
        AXUIElementSetMessagingTimeout(element, 0.25)
        func string(_ name: String) -> String {
            var value: CFTypeRef?
            return AXUIElementCopyAttributeValue(element, name as CFString, &value) == .success ? value as? String ?? "" : ""
        }
        role = string(kAXRoleAttribute)
        subrole = string(kAXSubroleAttribute)
    }

    var isPassword: Bool { subrole == kAXSecureTextFieldSubrole }

    /// A web page itself has the focus, not something in it to type in, so a paste would do nothing.
    var isWebPage: Bool { role == "AXWebArea" }
}
