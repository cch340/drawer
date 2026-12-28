import AppKit
import Carbon.HIToolbox
import ServiceManagement

/// Drawer's tools. Each can be switched off in Settings › General.
enum DrawerTool: String, CaseIterable {
    case cropmark, clipmark, typemark, tilemark, screenmark

    var title: String {
        switch self {
        case .cropmark: "Cropmark"
        case .clipmark: "Clipmark"
        case .typemark: "Typemark"
        case .tilemark: "Tilemark"
        case .screenmark: "Screenmark"
        }
    }

    /// Its icon in Settings and the menu bar menu (an SF Symbol).
    var symbol: String {
        switch self {
        case .cropmark: "camera.viewfinder"
        case .clipmark: "list.clipboard"
        case .typemark: "text.cursor"
        case .tilemark: "rectangle.split.2x1"
        case .screenmark: "record.circle"
        }
    }

    var summary: String {
        switch self {
        case .cropmark: "Screenshots: capture, mark up, measure and read your screen"
        case .clipmark: "Clipboard history: keeps what you copy, pastes it back"
        case .typemark: "Snippets: type an abbreviation in any app, get its text"
        case .tilemark: "Windows: halves, thirds, maximize, next display, with a shortcut"
        case .screenmark: "Screen recording: an area, a window or the full screen, with sound"
        }
    }
}

/// The commands that can have a global shortcut: Drawer's own panel, Cropmark's captures,
/// Clipmark's history and text actions, Typemark's search and pause, Screenmark's recording, and
/// Tilemark's layouts.
enum CommandID: String, CaseIterable, Codable {
    /// The panel that starts everything. It belongs to no tool.
    case openDrawer
    case area, fullScreen, text, scrolling, fullPage, lastArea
    case clipboardHistory
    case textActions
    // One text action each: `TextAction` has the names, after "action".
    case actionSearch, actionUpper, actionLower, actionTitle, actionJoinLines, actionTrimSpaces, actionUniqueLines
    case actionTidyJson, actionTimestamp, actionCleanLinks, actionSum
    case searchSnippets, pauseSnippets
    case recordArea, recordScreen, pauseRecording
    // Tilemark's: `TileAction` has the same names, and their titles and shortcuts.
    case leftHalf, rightHalf, topHalf, bottomHalf
    case topLeft, topRight, bottomLeft, bottomRight
    case firstThird, centerThird, lastThird, firstTwoThirds, lastTwoThirds
    case maximize, almostMaximize, center, restore
    case nextDisplay, previousDisplay

    /// What it does with the window in front, for Tilemark's commands.
    var tile: TileAction? { TileAction(rawValue: rawValue) }

    /// What it does with the selected text, for a text action's own shortcut.
    var textAction: TextAction? { TextAction.allCases.first { $0.command == self } }

    /// The tool it belongs to; nil for Drawer's own.
    var tool: DrawerTool? {
        switch self {
        case .openDrawer: nil
        case .area, .fullScreen, .text, .scrolling, .fullPage, .lastArea: .cropmark
        case .clipboardHistory, .textActions, .actionSearch, .actionUpper, .actionLower, .actionTitle, .actionJoinLines, .actionTrimSpaces,
             .actionUniqueLines, .actionTidyJson, .actionTimestamp, .actionCleanLinks, .actionSum: .clipmark
        case .searchSnippets, .pauseSnippets: .typemark
        case .recordArea, .recordScreen, .pauseRecording: .screenmark
        default: .tilemark
        }
    }

    /// Cropmark's captures: the menu's first items, `cropmark://` links and the Logi actions.
    static var captures: [CommandID] { allCases.filter { $0.tool == .cropmark } }

    var title: String {
        switch self {
        case .openDrawer: "Open Drawer"
        case .area: "Capture Area"
        case .fullScreen: "Capture Full Screen"
        case .text: "Copy Text from Area"
        case .scrolling: "Scrolling Capture"
        case .fullPage: "Capture Full Page"
        case .clipboardHistory: "Show Clipboard History"
        case .textActions: "Text Actions"
        case .lastArea: "Capture Last Area"
        case .searchSnippets: "Search Snippets"
        case .pauseSnippets: "Pause Snippets"
        case .recordArea: "Record Area or Window, or Stop"
        case .recordScreen: "Record Full Screen, or Stop"
        case .pauseRecording: "Pause or Resume Recording"
        default: tile?.title ?? textAction?.name ?? rawValue
        }
    }

    /// nil: none until the person sets one.
    var defaultShortcut: Shortcut? {
        let ctrlShift = controlKey | shiftKey
        return switch self {
        case .fullScreen: Shortcut(keyCode: kVK_ANSI_1, carbonModifiers: ctrlShift)
        case .area: Shortcut(keyCode: kVK_ANSI_2, carbonModifiers: ctrlShift)
        case .text: Shortcut(keyCode: kVK_ANSI_3, carbonModifiers: ctrlShift)
        case .scrolling: Shortcut(keyCode: kVK_ANSI_4, carbonModifiers: ctrlShift)
        case .lastArea: Shortcut(keyCode: kVK_ANSI_5, carbonModifiers: ctrlShift)
        case .fullPage: Shortcut(keyCode: kVK_ANSI_6, carbonModifiers: ctrlShift)
        // ⌃⌥V, as Ctrl+Alt+V on Windows. ⇧⌘V and ⌥⌘V are left alone: apps use them for pasting.
        case .clipboardHistory: Shortcut(keyCode: kVK_ANSI_V, carbonModifiers: controlKey | optionKey)
        // Windows' Ctrl+Alt+T is Tilemark's Last Two Thirds here.
        case .textActions: Shortcut(keyCode: kVK_ANSI_A, carbonModifiers: controlKey | optionKey)
        // Windows' Ctrl+Shift+D. ⇧⌘D is Finder's Desktop, Mail's Send and Safari's Reading List.
        case .openDrawer: Shortcut(keyCode: kVK_ANSI_D, carbonModifiers: ctrlShift)
        case .searchSnippets, .pauseSnippets: nil
        case .recordArea: Shortcut(keyCode: kVK_ANSI_7, carbonModifiers: ctrlShift)
        case .recordScreen: Shortcut(keyCode: kVK_ANSI_8, carbonModifiers: ctrlShift)
        case .pauseRecording: Shortcut(keyCode: kVK_ANSI_9, carbonModifiers: ctrlShift)
        default: tile?.defaultShortcut
        }
    }
}

/// A key plus modifiers, stored the way Carbon's hot key API wants them.
/// Only the physical key (keyCode) is stored; its name comes from the current keyboard
/// layout, so ⌘⇧4 reads "⌘⇧4" (not "⌘⇧$") and follows layout changes.
struct Shortcut: Codable, Equatable {
    var keyCode: Int
    var carbonModifiers: Int

    /// The unshifted key as a menu key equivalent ("4", "a", or the character menus use for an
    /// arrow or Return); empty for keys menus can't show.
    var key: String {
        if let special = Self.menuKeys[keyCode] { return special }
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

    /// macOS's own shortcuts, by their numbers in System Settings: those that were changed. Read anew
    /// each time, so a change made while Drawer runs shows.
    static var systemHotKeys: [String: Any] {
        UserDefaults(suiteName: "com.apple.symbolichotkeys")?.dictionary(forKey: "AppleSymbolicHotKeys") ?? [:]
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
        let enabled = (Self.systemHotKeys["\(id)"] as? [String: Any])?["enabled"] as? Bool ?? true // never changed means on
        return enabled ? entry.name : nil
    }

    private static let functionKeys: Set<Int> = [kVK_F1, kVK_F2, kVK_F3, kVK_F4, kVK_F5, kVK_F6, kVK_F7, kVK_F8,
                                                 kVK_F9, kVK_F10, kVK_F11, kVK_F12, kVK_F13, kVK_F14, kVK_F15]
    private static let menuKeys: [Int: String] = [
        kVK_Return: "\r", kVK_Delete: "\u{8}", kVK_Tab: "\t", kVK_Space: " ",
        kVK_LeftArrow: "\u{F702}", kVK_RightArrow: "\u{F703}", kVK_UpArrow: "\u{F700}", kVK_DownArrow: "\u{F701}",
    ]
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

/// Light, dark, or whatever macOS is set to.
enum AppearanceChoice: String, CaseIterable, Identifiable {
    case system, light, dark

    var id: String { rawValue }

    var title: String {
        switch self {
        case .system: "Use the macOS setting"
        case .light: "Light"
        case .dark: "Dark"
        }
    }

    /// For `NSApp.appearance`; nil follows macOS.
    var nsAppearance: NSAppearance? {
        switch self {
        case .system: nil
        case .light: NSAppearance(named: .aqua)
        case .dark: NSAppearance(named: .darkAqua)
        }
    }
}

/// The one accent color for Cropmark's own controls and marks (the same choices as Drawer on
/// Windows). Annotation colors are content and don't follow it.
enum AccentChoice: String, CaseIterable, Identifiable {
    case system, magenta, red, orange, green, teal, cyan, blue, indigo, purple, graphite

    var id: String { rawValue }

    var title: String {
        switch self {
        case .system: "macOS accent color"
        default: rawValue.capitalized
        }
    }

    var color: NSColor {
        func rgb(_ r: Int, _ g: Int, _ b: Int) -> NSColor {
            NSColor(srgbRed: CGFloat(r) / 255, green: CGFloat(g) / 255, blue: CGFloat(b) / 255, alpha: 1)
        }
        return switch self {
        case .system: .controlAccentColor
        case .magenta: Brand.magenta
        case .red: rgb(0xD6, 0x33, 0x2F)
        case .orange: rgb(0xE0, 0x6C, 0x00)
        case .green: rgb(0x2E, 0x9E, 0x4F)
        case .teal: rgb(0x00, 0x96, 0x88)
        case .cyan: rgb(0x00, 0x98, 0xDA)
        case .blue: rgb(0x00, 0x67, 0xC0)
        case .indigo: rgb(0x4F, 0x5B, 0xD5)
        case .purple: rgb(0x88, 0x4D, 0xD8)
        case .graphite: rgb(0x6B, 0x6F, 0x78)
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
    /// The tool a new editor starts with (one of `Tool.starting`).
    @Published var defaultTool: Tool {
        didSet { defaults.set(defaultTool.storedName, forKey: "defaultTool") }
    }
    /// Split Rows keeps a table's rows together as a Clipmark collection. Off, each row goes
    /// into the clipboard history as an ordinary clip.
    @Published var rowsIntoCollection: Bool {
        didSet { defaults.set(rowsIntoCollection, forKey: "rowsIntoCollection") }
    }
    @Published var saveFolderPath: String {
        didSet { defaults.set(saveFolderPath, forKey: "saveFolder") }
    }
    @Published var appearance: AppearanceChoice {
        didSet { defaults.set(appearance.rawValue, forKey: "appearance") }
    }
    @Published var accent: AccentChoice {
        didSet { defaults.set(accent.rawValue, forKey: "accent") }
    }
    /// Which of Drawer's tools are on (Settings › General). A tool that's off has no shortcuts
    /// or menu items; its settings and data are kept.
    @Published var cropmarkEnabled: Bool {
        didSet { defaults.set(cropmarkEnabled, forKey: "cropmarkEnabled") }
    }
    @Published var clipmarkEnabled: Bool {
        didSet { defaults.set(clipmarkEnabled, forKey: "clipmarkEnabled") }
    }

    /// Off until it's switched on (the welcome window has every tool on): it watches the keyboard,
    /// and macOS has text replacement of its own.
    @Published var typemarkEnabled: Bool {
        didSet { defaults.set(typemarkEnabled, forKey: "typemarkEnabled") }
    }
    /// Off until it's switched on (the welcome window has every tool on): macOS tiles windows too,
    /// and another window manager may have the same shortcuts.
    @Published var tilemarkEnabled: Bool {
        didSet { defaults.set(tilemarkEnabled, forKey: "tilemarkEnabled") }
    }
    @Published var screenmarkEnabled: Bool {
        didSet { defaults.set(screenmarkEnabled, forKey: "screenmarkEnabled") }
    }
    /// Pressing a half again makes it two thirds, then one third.
    @Published var tilemarkCycles: Bool {
        didSet { defaults.set(tilemarkCycles, forKey: "tilemark.cycles") }
    }

    /// Whether a command has its shortcut now: its tool is on, and so are Text actions for theirs.
    func isEnabled(_ command: CommandID) -> Bool {
        guard let tool = command.tool else { return true }
        if command == .textActions || command.textAction != nil, !ClipmarkSettings.shared.textActions { return false }
        return isEnabled(tool)
    }

    func isEnabled(_ tool: DrawerTool) -> Bool {
        switch tool {
        case .cropmark: cropmarkEnabled
        case .clipmark: clipmarkEnabled
        case .typemark: typemarkEnabled
        case .tilemark: tilemarkEnabled
        case .screenmark: screenmarkEnabled
        }
    }

    func setEnabled(_ tool: DrawerTool, _ on: Bool) {
        switch tool {
        case .cropmark: cropmarkEnabled = on
        case .clipmark: clipmarkEnabled = on
        case .typemark: typemarkEnabled = on
        case .tilemark: tilemarkEnabled = on
        case .screenmark: screenmarkEnabled = on
        }
    }

    /// Where the welcome window is; nil once it's done, and for everyone who had Drawer before
    /// there was one. Until then Clipmark and Typemark don't start (`AppDelegate`).
    @Published var welcome: WelcomeStep? {
        didSet { defaults.set(welcome?.rawValue, forKey: "welcome") }
    }
    /// A command with no entry has no shortcut.
    @Published var shortcuts: [CommandID: Shortcut] {
        didSet { saveShortcuts() }
    }
    /// Drawer's panel finds files.
    @Published var panelFiles: Bool {
        didSet { defaults.set(panelFiles, forKey: "panelFiles") }
    }
    /// Drawer's panel lists snippets, while Typemark is on.
    @Published var panelSnippets: Bool {
        didSet { defaults.set(panelSnippets, forKey: "panelSnippets") }
    }
    /// Drawer's panel lists clips, while Clipmark is on.
    @Published var panelClips: Bool {
        didSet { defaults.set(panelClips, forKey: "panelClips") }
    }
    /// Where Drawer's panel searches the web.
    @Published var webSearch: WebSearch {
        didSet { defaults.set(webSearch.rawValue, forKey: "webSearch") }
    }
    /// What versions up to 1.5.1 kept of the panel's use (`PanelUse` does now).
    var oldRecentFeatures: [String] { defaults.stringArray(forKey: "recentFeatures") ?? [] }
    /// True while the Settings window is listening for a new shortcut; global shortcuts pause meanwhile.
    @Published var isRecordingShortcut = false
    /// Shortcuts that couldn't be registered because another app already uses them.
    @Published var unavailableShortcuts: Set<CommandID> = []

    var saveFolder: URL { URL(fileURLWithPath: saveFolderPath, isDirectory: true) }

    private init() {
        afterCapture = AfterCapture(rawValue: defaults.string(forKey: "afterCapture") ?? "") ?? .editor
        playSound = defaults.object(forKey: "playSound") as? Bool ?? true
        closeEditorAfterCopy = defaults.bool(forKey: "closeEditorAfterCopy")
        defaultTool = Tool.starting(named: defaults.string(forKey: "defaultTool")) ?? .box
        rowsIntoCollection = defaults.object(forKey: "rowsIntoCollection") as? Bool ?? true
        let desktop = FileManager.default.urls(for: .desktopDirectory, in: .userDomainMask).first?.path ?? NSHomeDirectory()
        saveFolderPath = defaults.string(forKey: "saveFolder") ?? desktop
        appearance = AppearanceChoice(rawValue: defaults.string(forKey: "appearance") ?? "") ?? .system
        accent = AccentChoice(rawValue: defaults.string(forKey: "accent") ?? "") ?? .magenta
        cropmarkEnabled = defaults.object(forKey: "cropmarkEnabled") as? Bool ?? true
        clipmarkEnabled = defaults.object(forKey: "clipmarkEnabled") as? Bool ?? true
        typemarkEnabled = defaults.bool(forKey: "typemarkEnabled")
        tilemarkEnabled = defaults.bool(forKey: "tilemarkEnabled")
        screenmarkEnabled = defaults.object(forKey: "screenmarkEnabled") as? Bool ?? true
        tilemarkCycles = defaults.object(forKey: "tilemark.cycles") as? Bool ?? true
        welcome = WelcomeStep(rawValue: defaults.string(forKey: "welcome") ?? "")
        panelFiles = defaults.object(forKey: "panelFiles") as? Bool ?? true
        panelSnippets = defaults.bool(forKey: "panelSnippets")
        panelClips = defaults.bool(forKey: "panelClips")
        webSearch = WebSearch(rawValue: defaults.string(forKey: "webSearch") ?? "") ?? .google

        if let data = defaults.data(forKey: "shortcuts"),
           let stored = try? JSONDecoder().decode([String: Shortcut].self, from: data) {
            var map: [CommandID: Shortcut] = [:]
            for (key, value) in stored { if let id = CommandID(rawValue: key) { map[id] = value } }
            // Commands added since the shortcuts were saved get their default, if it's free.
            // (Saves before this list existed knew the first five.)
            let known = Set(defaults.stringArray(forKey: "shortcutCommands")
                            ?? ["area", "fullScreen", "text", "scrolling", "lastArea"])
            for id in CommandID.allCases where !known.contains(id.rawValue) {
                if let shortcut = id.defaultShortcut, !map.values.contains(shortcut) { map[id] = shortcut }
            }
            shortcuts = map
        } else {
            shortcuts = Self.defaultShortcuts
        }
    }

    static var defaultShortcuts: [CommandID: Shortcut] {
        Dictionary(uniqueKeysWithValues: CommandID.allCases.compactMap { id in id.defaultShortcut.map { (id, $0) } })
    }

    /// One shortcut can only do one thing: it's taken off any other command.
    func give(_ shortcut: Shortcut, to id: CommandID) {
        var updated = shortcuts.filter { $0.key == id || $0.value != shortcut }
        updated[id] = shortcut
        shortcuts = updated
    }

    func restoreDefaultShortcuts() {
        shortcuts = Self.defaultShortcuts
    }

    private func saveShortcuts() {
        let stored = Dictionary(uniqueKeysWithValues: shortcuts.map { ($0.key.rawValue, $0.value) })
        if let data = try? JSONEncoder().encode(stored) { defaults.set(data, forKey: "shortcuts") }
        defaults.set(CommandID.allCases.map(\.rawValue), forKey: "shortcutCommands")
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
    /// The key that gives `character` while ⌘ is held: ⌘C isn't on the same key in every layout.
    static func keyCode(forCommand character: String) -> Int? {
        (0..<50).first { self.character(for: $0, modifiers: cmdKey) == character }
    }

    static func character(for keyCode: Int, modifiers: Int = 0) -> String? {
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
                return UCKeyTranslate(layout, UInt16(keyCode), UInt16(kUCKeyActionDisplay), UInt32(modifiers >> 8), UInt32(LMGetKbdType()),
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
