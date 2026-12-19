import AppKit
import Carbon.HIToolbox
import ServiceManagement

/// The capture commands that can have a global shortcut.
enum CommandID: String, CaseIterable, Codable {
    case area, fullScreen, text, scrolling, lastArea

    var title: String {
        switch self {
        case .area: "Capture Area"
        case .fullScreen: "Capture Full Screen"
        case .text: "Copy Text from Area"
        case .scrolling: "Scrolling Capture"
        case .lastArea: "Capture Last Area"
        }
    }

    var defaultShortcut: Shortcut {
        let ctrlShift = controlKey | shiftKey
        return switch self {
        case .fullScreen: Shortcut(keyCode: kVK_ANSI_1, carbonModifiers: ctrlShift)
        case .area: Shortcut(keyCode: kVK_ANSI_2, carbonModifiers: ctrlShift)
        case .text: Shortcut(keyCode: kVK_ANSI_3, carbonModifiers: ctrlShift)
        case .scrolling: Shortcut(keyCode: kVK_ANSI_4, carbonModifiers: ctrlShift)
        case .lastArea: Shortcut(keyCode: kVK_ANSI_5, carbonModifiers: ctrlShift)
        }
    }
}

/// A key plus modifiers, stored the way Carbon's hot key API wants them.
/// Only the physical key (keyCode) is stored; its name comes from the current keyboard
/// layout, so ⌘⇧4 reads "⌘⇧4" (not "⌘⇧$") and follows layout changes.
struct Shortcut: Codable, Equatable {
    var keyCode: Int
    var carbonModifiers: Int

    /// The unshifted key as a menu key equivalent ("4", "a"); empty for keys menus can't show.
    var key: String {
        guard Self.specialKeyNames[keyCode] == nil else { return "" }
        return KeyboardLayout.character(for: keyCode)?.lowercased() ?? ""
    }

    var display: String {
        var s = ""
        if carbonModifiers & controlKey != 0 { s += "⌃" }
        if carbonModifiers & optionKey != 0 { s += "⌥" }
        if carbonModifiers & shiftKey != 0 { s += "⇧" }
        if carbonModifiers & cmdKey != 0 { s += "⌘" }
        return s + (Self.specialKeyNames[keyCode] ?? key.uppercased())
    }

    var menuModifiers: NSEvent.ModifierFlags {
        var flags: NSEvent.ModifierFlags = []
        if carbonModifiers & controlKey != 0 { flags.insert(.control) }
        if carbonModifiers & optionKey != 0 { flags.insert(.option) }
        if carbonModifiers & shiftKey != 0 { flags.insert(.shift) }
        if carbonModifiers & cmdKey != 0 { flags.insert(.command) }
        return flags
    }

    /// From a key press in the shortcut recorder. Needs at least one of ⌃ ⌥ ⌘
    /// (shift alone would steal ordinary typing), except for function keys.
    init?(event: NSEvent) {
        let flags = event.modifierFlags.intersection([.command, .option, .control, .shift])
        let isFunctionKey = Self.functionKeys.contains(Int(event.keyCode))
        guard isFunctionKey || !flags.intersection([.command, .option, .control]).isEmpty else { return nil }
        var mods = 0
        if flags.contains(.command) { mods |= cmdKey }
        if flags.contains(.option) { mods |= optionKey }
        if flags.contains(.control) { mods |= controlKey }
        if flags.contains(.shift) { mods |= shiftKey }
        self.init(keyCode: Int(event.keyCode), carbonModifiers: mods)
    }

    init(keyCode: Int, carbonModifiers: Int) {
        self.keyCode = keyCode
        self.carbonModifiers = carbonModifiers
    }

    /// macOS's own screenshot shortcuts that this one collides with while they're switched on
    /// (System Settings → Keyboard → Keyboard Shortcuts → Screenshots). macOS gets those keys first.
    var clashingSystemScreenshotShortcut: String? {
        let cmdShift = cmdKey | shiftKey
        // Symbolic hot key IDs and names, as listed in System Settings.
        let entries: [Int: [(modifiers: Int, id: Int, name: String)]] = [
            kVK_ANSI_3: [(cmdShift, 28, "Save picture of screen as a file"),
                         (cmdShift | controlKey, 29, "Copy picture of screen to the clipboard")],
            kVK_ANSI_4: [(cmdShift, 30, "Save picture of selected area as a file"),
                         (cmdShift | controlKey, 31, "Copy picture of selected area to the clipboard")],
            kVK_ANSI_5: [(cmdShift, 184, "Screenshot and recording options")],
        ]
        guard let entry = entries[keyCode]?.first(where: { $0.modifiers == carbonModifiers }) else { return nil }
        let id = entry.id
        let hotkeys = UserDefaults(suiteName: "com.apple.symbolichotkeys")?
            .dictionary(forKey: "AppleSymbolicHotKeys")?["\(id)"] as? [String: Any]
        let enabled = hotkeys?["enabled"] as? Bool ?? true // never changed means on
        return enabled ? entry.name : nil
    }

    private static let functionKeys: Set<Int> = [kVK_F1, kVK_F2, kVK_F3, kVK_F4, kVK_F5, kVK_F6, kVK_F7, kVK_F8,
                                                 kVK_F9, kVK_F10, kVK_F11, kVK_F12, kVK_F13, kVK_F14, kVK_F15]
    private static let specialKeyNames: [Int: String] = [
        kVK_F1: "F1", kVK_F2: "F2", kVK_F3: "F3", kVK_F4: "F4", kVK_F5: "F5", kVK_F6: "F6",
        kVK_F7: "F7", kVK_F8: "F8", kVK_F9: "F9", kVK_F10: "F10", kVK_F11: "F11", kVK_F12: "F12",
        kVK_F13: "F13", kVK_F14: "F14", kVK_F15: "F15",
        kVK_Space: "Space", kVK_Return: "↩", kVK_Tab: "⇥", kVK_Delete: "⌫",
        kVK_LeftArrow: "←", kVK_RightArrow: "→", kVK_UpArrow: "↑", kVK_DownArrow: "↓",
    ]
}

/// What happens right after an area, full-screen or scrolling capture.
enum AfterCapture: String, CaseIterable, Identifiable {
    case editor, copy, save, copyAndSave, pin

    var id: String { rawValue }

    var title: String {
        switch self {
        case .editor: "Open in the editor"
        case .copy: "Copy to the clipboard"
        case .save: "Save to the folder below"
        case .copyAndSave: "Copy and save"
        case .pin: "Pin on screen"
        }
    }
}

/// Settings, kept in UserDefaults.
@MainActor
final class Preferences: ObservableObject {
    static let shared = Preferences()
    private let defaults = UserDefaults.standard

    @Published var afterCapture: AfterCapture {
        didSet { defaults.set(afterCapture.rawValue, forKey: "afterCapture") }
    }
    @Published var playSound: Bool {
        didSet { defaults.set(playSound, forKey: "playSound") }
    }
    @Published var closeEditorAfterCopy: Bool {
        didSet { defaults.set(closeEditorAfterCopy, forKey: "closeEditorAfterCopy") }
    }
    @Published var saveFolderPath: String {
        didSet { defaults.set(saveFolderPath, forKey: "saveFolder") }
    }
    /// A command with no entry has no shortcut.
    @Published var shortcuts: [CommandID: Shortcut] {
        didSet { saveShortcuts() }
    }
    /// True while the Settings window is listening for a new shortcut; global shortcuts pause meanwhile.
    @Published var isRecordingShortcut = false
    /// Shortcuts that couldn't be registered because another app already uses them.
    @Published var unavailableShortcuts: Set<CommandID> = []

    var saveFolder: URL { URL(fileURLWithPath: saveFolderPath, isDirectory: true) }

    private init() {
        afterCapture = AfterCapture(rawValue: defaults.string(forKey: "afterCapture") ?? "") ?? .editor
        playSound = defaults.object(forKey: "playSound") as? Bool ?? true
        closeEditorAfterCopy = defaults.bool(forKey: "closeEditorAfterCopy")
        let desktop = FileManager.default.urls(for: .desktopDirectory, in: .userDomainMask).first?.path ?? NSHomeDirectory()
        saveFolderPath = defaults.string(forKey: "saveFolder") ?? desktop

        if let data = defaults.data(forKey: "shortcuts"),
           let stored = try? JSONDecoder().decode([String: Shortcut].self, from: data) {
            var map: [CommandID: Shortcut] = [:]
            for (key, value) in stored { if let id = CommandID(rawValue: key) { map[id] = value } }
            shortcuts = map
        } else {
            shortcuts = Self.defaultShortcuts
        }
    }

    static var defaultShortcuts: [CommandID: Shortcut] {
        Dictionary(uniqueKeysWithValues: CommandID.allCases.map { ($0, $0.defaultShortcut) })
    }

    func restoreDefaultShortcuts() {
        shortcuts = Self.defaultShortcuts
    }

    private func saveShortcuts() {
        let stored = Dictionary(uniqueKeysWithValues: shortcuts.map { ($0.key.rawValue, $0.value) })
        if let data = try? JSONEncoder().encode(stored) { defaults.set(data, forKey: "shortcuts") }
    }

    // MARK: - Open at login

    var launchAtLogin: Bool {
        get { SMAppService.mainApp.status == .enabled }
        set {
            objectWillChange.send()
            do {
                if newValue { try SMAppService.mainApp.register() } else { try SMAppService.mainApp.unregister() }
            } catch {
                NSSound.beep()
            }
        }
    }

    /// macOS sometimes holds a login item for the user's approval in System Settings.
    var launchAtLoginNeedsApproval: Bool { SMAppService.mainApp.status == .requiresApproval }
}

/// Names keys the way the current keyboard layout prints them, without Shift or other modifiers.
enum KeyboardLayout {
    static func character(for keyCode: Int) -> String? {
        for source in [TISCopyCurrentKeyboardLayoutInputSource(), TISCopyCurrentASCIICapableKeyboardLayoutInputSource()] {
            guard let source = source?.takeRetainedValue(),
                  let raw = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData)
            else { continue }
            let layoutData = Unmanaged<CFData>.fromOpaque(raw).takeUnretainedValue() as Data
            var deadKeyState: UInt32 = 0
            var chars = [UniChar](repeating: 0, count: 4)
            var length = 0
            let status = layoutData.withUnsafeBytes { buffer -> OSStatus in
                guard let layout = buffer.baseAddress?.assumingMemoryBound(to: UCKeyboardLayout.self) else { return -1 }
                return UCKeyTranslate(layout, UInt16(keyCode), UInt16(kUCKeyActionDisplay), 0, UInt32(LMGetKbdType()),
                                      OptionBits(kUCKeyTranslateNoDeadKeysBit), &deadKeyState, chars.count, &length, &chars)
            }
            if status == noErr, length > 0 {
                let text = String(utf16CodeUnits: chars, count: length).trimmingCharacters(in: .whitespacesAndNewlines)
                if !text.isEmpty { return text }
            }
        }
        return nil
    }
}
