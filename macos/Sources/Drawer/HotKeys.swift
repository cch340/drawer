import AppKit
import Carbon.HIToolbox

/// System-wide keyboard shortcuts via Carbon's RegisterEventHotKey.
/// Needs no extra permission (unlike event taps, which need Accessibility access).
@MainActor
final class HotKeyCenter {
    static let shared = HotKeyCenter()

    private var handlers: [UInt32: () -> Void] = [:]
    private var refs: [UInt32: EventHotKeyRef] = [:]
    private var nextID: UInt32 = 1
    private var handlerInstalled = false

    /// Returns false if the shortcut could not be registered (e.g. another app owns it).
    @discardableResult
    func register(keyCode: Int, modifiers: Int, handler: @escaping () -> Void) -> Bool {
        guard let (id, ref) = add(keyCode, modifiers, handler) else { return false }
        refs[id] = ref
        return true
    }

    /// One more shortcut, which `unregisterAll` leaves alone, until what this returns is called. nil if
    /// it couldn't be registered: Drawer has it already.
    func listen(to shortcut: Shortcut, handler: @escaping () -> Void) -> (() -> Void)? {
        guard let (id, ref) = add(shortcut.keyCode, shortcut.carbonModifiers, handler) else { return nil }
        return { [weak self] in
            UnregisterEventHotKey(ref)
            self?.handlers[id] = nil
        }
    }

    private func add(_ keyCode: Int, _ modifiers: Int, _ handler: @escaping () -> Void) -> (id: UInt32, ref: EventHotKeyRef)? {
        installHandlerIfNeeded()
        let id = nextID
        nextID += 1
        let hotKeyID = EventHotKeyID(signature: OSType(0x5343_524E), id: id) // 'SCRN'
        var ref: EventHotKeyRef?
        let status = RegisterEventHotKey(UInt32(keyCode), UInt32(modifiers), hotKeyID,
                                         GetApplicationEventTarget(), 0, &ref)
        guard status == noErr, let ref else { return nil }
        handlers[id] = handler
        return (id, ref)
    }

    func unregisterAll() {
        for (id, ref) in refs {
            UnregisterEventHotKey(ref)
            handlers[id] = nil
        }
        refs.removeAll()
    }

    fileprivate func fire(_ id: UInt32) {
        handlers[id]?()
    }

    private func installHandlerIfNeeded() {
        guard !handlerInstalled else { return }
        handlerInstalled = true
        var spec = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
        InstallEventHandler(GetApplicationEventTarget(), { _, event, _ in
            var hotKeyID = EventHotKeyID()
            GetEventParameter(event, EventParamName(kEventParamDirectObject), EventParamType(typeEventHotKeyID),
                              nil, MemoryLayout<EventHotKeyID>.size, nil, &hotKeyID)
            let id = hotKeyID.id
            // Carbon delivers hot key events on the main thread.
            MainActor.assumeIsolated { HotKeyCenter.shared.fire(id) }
            return noErr
        }, 1, &spec, nil, nil)
    }
}
