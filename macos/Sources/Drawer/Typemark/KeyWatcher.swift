import AppKit
import Carbon.HIToolbox

/// An abbreviation found by the watcher, and the key it held back.
struct PendingExpansion: Sendable {
    var match: SnippetMatch
    /// The key that finished the abbreviation, which the app hasn't received.
    var heldKey: CGKeyCode
    var heldFlags: CGEventFlags
    /// The app it was typed in.
    var pid: pid_t
}

/// Watches the keyboard with an event tap, and holds back the key that finishes an
/// abbreviation (so a Return doesn't send the message before the text is in). Needs
/// Accessibility permission.
///
/// The tap runs on a thread of its own: every key in every app waits for it, so it must never
/// wait for the main thread. What was typed is kept in memory, 64 characters at most, and never
/// written anywhere. While a password field has the focus macOS shows no tap any keys.
final class KeyWatcher: @unchecked Sendable {
    /// Guards `rules`, `state` and `tap`: they're used on the tap's thread and the main one.
    private let lock = NSLock()
    private var rules = TypingState.Rules()
    private var state = TypingState()
    private var tap: CFMachPort?
    private var runLoop: CFRunLoop?
    private let onMatch: @MainActor (PendingExpansion) -> Void

    init(onMatch: @escaping @MainActor (PendingExpansion) -> Void) {
        self.onMatch = onMatch
    }

    func update(_ change: (inout TypingState.Rules) -> Void) {
        lock.withLock { change(&rules) }
    }

    /// Whether macOS still has the tap on.
    var isWorking: Bool {
        lock.withLock { tap.map { CGEvent.tapIsEnabled(tap: $0) } ?? false }
    }

    /// False if macOS refused (no Accessibility permission).
    func start() -> Bool {
        let types: [CGEventType] = [.keyDown, .leftMouseDown, .rightMouseDown, .otherMouseDown]
        let mask = types.reduce(CGEventMask(0)) { $0 | (1 << CGEventMask($1.rawValue)) }
        let callback: CGEventTapCallBack = { _, type, event, info in
            guard let info else { return Unmanaged.passUnretained(event) }
            let hold = Unmanaged<KeyWatcher>.fromOpaque(info).takeUnretainedValue().handle(type, event)
            return hold ? nil : Unmanaged.passUnretained(event)
        }
        // The tap holds the watcher until `stop` ends its thread.
        let me = Unmanaged.passRetained(self)
        guard let tap = CGEvent.tapCreate(tap: .cgSessionEventTap, place: .headInsertEventTap, options: .defaultTap,
                                          eventsOfInterest: mask, callback: callback, userInfo: me.toOpaque()) else {
            me.release()
            return false
        }
        lock.withLock { self.tap = tap }
        let ready = DispatchSemaphore(value: 0)
        let thread = Thread { [self] in
            let source = CFMachPortCreateRunLoopSource(kCFAllocatorDefault, currentTap(), 0)
            let loop = CFRunLoopGetCurrent()
            lock.withLock { runLoop = loop }
            CFRunLoopAddSource(loop, source, .commonModes)
            ready.signal()
            CFRunLoopRun()
            CFRunLoopRemoveSource(loop, source, .commonModes)
            Unmanaged.passUnretained(self).release()
        }
        thread.name = "Typemark keyboard"
        thread.qualityOfService = .userInteractive
        thread.start()
        ready.wait()
        return true
    }

    func stop() {
        let (tap, loop) = lock.withLock { () -> (CFMachPort?, CFRunLoop?) in
            defer { self.tap = nil; runLoop = nil }
            return (self.tap, runLoop)
        }
        guard let tap else { return }
        CGEvent.tapEnable(tap: tap, enable: false)
        CFMachPortInvalidate(tap)
        if let loop { CFRunLoopStop(loop) }
    }

    private func currentTap() -> CFMachPort? { lock.withLock { tap } }

    /// On the tap's thread. True holds the key back.
    private func handle(_ type: CGEventType, _ event: CGEvent) -> Bool {
        if type == .tapDisabledByTimeout || type == .tapDisabledByUserInput {
            // Not without the permission: a tap that insists can stall the keyboard. The
            // controller stops this one when it notices.
            if AXIsProcessTrusted(), let tap = currentTap() { CGEvent.tapEnable(tap: tap, enable: true) }
            return false
        }
        // Drawer's own typing (a snippet, Clipmark's ⌘V) isn't the person's.
        if event.getIntegerValueField(.eventSourceUserData) == ClipmarkController.ownEventMark { return false }
        let key = type == .keyDown ? Self.key(event) : .reset
        guard let key else { return false }
        let found = lock.withLock { () -> PendingExpansion? in
            guard tap != nil, let match = state.key(key, rules: rules) else { return nil }
            return PendingExpansion(match: match, heldKey: CGKeyCode(event.getIntegerValueField(.keyboardEventKeycode)),
                                    heldFlags: event.flags, pid: rules.app.pid)
        }
        guard let found else { return false }
        let onMatch = onMatch
        DispatchQueue.main.async { MainActor.assumeIsolated { onMatch(found) } }
        return true
    }

    /// What a key press is to the matcher; nil for one that changes nothing yet (a dead key,
    /// whose accent comes with the next key).
    static func key(_ event: CGEvent) -> TypingState.Key? {
        let flags = event.flags
        if !flags.isDisjoint(with: [.maskCommand, .maskControl]) { return .reset }
        switch Int(event.getIntegerValueField(.keyboardEventKeycode)) {
        case kVK_Delete: return flags.contains(.maskAlternate) ? .reset : .backspace
        case kVK_Return, kVK_ANSI_KeypadEnter: return .characters("\n")
        case kVK_Tab: return flags.contains(.maskShift) ? .reset : .characters("\t")
        default: break
        }
        var length = 0
        var chars = [UniChar](repeating: 0, count: 8)
        event.keyboardGetUnicodeString(maxStringLength: chars.count, actualStringLength: &length, unicodeString: &chars)
        guard length > 0 else { return nil }
        let text = String(utf16CodeUnits: chars, count: length)
        // Arrows, F-keys, Home and the like come as private characters or control codes.
        let typed = text.unicodeScalars.allSatisfy { !(0xF700...0xF8FF).contains($0.value) && $0.properties.generalCategory != .control }
        return typed ? .characters(text) : .reset
    }
}

/// Types for the person: every event carries Drawer's mark, so neither the watcher nor
/// Clipmark's paste in order takes it for their typing.
enum Typist {
    /// The app reads at most this much of one event's text.
    private static let chunk = 20

    static func press(_ key: Int, times: Int = 1, flags: CGEventFlags = []) {
        for _ in 0..<max(times, 0) { post(CGKeyCode(key), flags: flags) }
    }

    /// Types `text` as characters, whatever the keyboard layout.
    static func type(_ text: String) {
        var units: [UniChar] = []
        func flush() {
            if !units.isEmpty { post(0, flags: [], text: units) }
            units = []
        }
        for ch in text { // whole characters, so an emoji isn't cut in two
            let next = Array(String(ch).utf16)
            if units.count + next.count > chunk { flush() }
            units += next
        }
        flush()
    }

    static func post(_ key: CGKeyCode, flags: CGEventFlags, text: [UniChar]? = nil) {
        let source = CGEventSource(stateID: .privateState)
        for down in [true, false] {
            guard let event = CGEvent(keyboardEventSource: source, virtualKey: key, keyDown: down) else { continue }
            // Only what the key itself brings (arrows carry some): a Shift still held from
            // typing `:` mustn't select text with the arrows.
            event.flags = event.flags.intersection([.maskNumericPad, .maskSecondaryFn]).union(flags)
            if let text { event.keyboardSetUnicodeString(stringLength: text.count, unicodeString: text) }
            event.setIntegerValueField(.eventSourceUserData, value: ClipmarkController.ownEventMark)
            event.post(tap: .cghidEventTap)
        }
    }
}
