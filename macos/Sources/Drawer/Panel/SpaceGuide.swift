import AppKit
import Carbon.HIToolbox
import SwiftUI

extension Shortcut {
    static let commandSpace = Shortcut(keyCode: kVK_Space, carbonModifiers: cmdKey)
}

/// Puts Drawer's panel on ⌘Space, in place of Spotlight, one step at a time: macOS lets go of it, it's
/// seen to reach Drawer, and only then does the shortcut change. A guide rather than a switch, because
/// macOS doesn't say who has a shortcut: it lets any number of apps ask for the same one, and gives its
/// own to none of them.
@MainActor
final class SpaceGuide: ObservableObject {
    /// What macOS itself does with ⌘Space.
    enum Holder { case spotlight, other }

    /// What the guide looks at and changes. The harness and the checks have a pretend one.
    @MainActor struct Mac {
        var holder: () -> Holder? = { SpaceGuide.holder(in: Shortcut.systemHotKeys) }
        /// Another launcher that's running, by name.
        var launcher: () -> String? = {
            Self.launchers.first { !NSRunningApplication.runningApplications(withBundleIdentifier: $0.id).isEmpty }?.name
        }
        var shortcuts: () -> [CommandID: Shortcut] = { Preferences.shared.shortcuts }
        var use: (Shortcut) -> Void = { Preferences.shared.give($0, to: .openDrawer) }
        /// Listens for ⌘Space, and returns what stops that.
        var listen: (@escaping () -> Void) -> (() -> Void)? = { HotKeyCenter.shared.listen(to: .commandSpace, handler: $0) }

        private static let launchers: [(id: String, name: String)] = [("com.raycast.macos", name: "Raycast"), ("com.runningwithcrayons.Alfred", "Alfred"), ("at.obdev.LaunchBar", "LaunchBar")]
    }

    @Published private(set) var holder: Holder?
    @Published private(set) var launcher: String?
    /// ⌘Space reached Drawer while the guide was open.
    @Published private(set) var arrived = false
    /// Drawer's panel opens with it.
    @Published private(set) var isOn = false
    /// It did, until Back was chosen here.
    @Published private(set) var wentBack = false
    /// Another of Drawer's commands has it, which then gets it instead of the guide.
    @Published private(set) var command: CommandID?
    /// What opened the panel before.
    private var before: Shortcut?
    private let mac: Mac
    private var stopListening: (() -> Void)?

    init(_ mac: Mac = Mac()) {
        self.mac = mac
        look()
    }

    /// Looks again: once a second while the guide is open.
    func look() {
        let shortcuts = mac.shortcuts()
        func set<T: Equatable>(_ path: ReferenceWritableKeyPath<SpaceGuide, T>, _ value: T) { if self[keyPath: path] != value { self[keyPath: path] = value } }
        set(\.holder, mac.holder())
        set(\.launcher, mac.launcher())
        set(\.isOn, shortcuts[.openDrawer] == .commandSpace)
        set(\.command, CommandID.allCases.first { $0 != .openDrawer && shortcuts[$0] == .commandSpace })
        if isOn || command != nil { stop() } else if stopListening == nil { stopListening = mac.listen { [weak self] in self?.arrived = true } }
    }

    func stop() {
        stopListening?()
        stopListening = nil
    }

    /// The shortcut Back goes to: the one before, or Drawer's own.
    var back: Shortcut { before ?? CommandID.openDrawer.defaultShortcut ?? .commandSpace }

    /// What opens the panel now.
    var current: Shortcut? { mac.shortcuts()[.openDrawer] }

    var canUse: Bool { !isOn && holder == nil && (arrived || command != nil) }

    func use() {
        guard canUse else { return }
        before = current
        stop() // or Drawer would have it twice, which macOS refuses
        mac.use(.commandSpace)
        wentBack = false
        look()
    }

    func goBack() {
        guard isOn else { return }
        mac.use(back)
        (arrived, wentBack) = (false, true)
        look()
    }

    /// Which of macOS's own shortcuts is on ⌘Space, in its list of them (`Shortcut.systemHotKeys`).
    /// Spotlight's (64) is there only once it was changed: missing, it's on, and so is one without keys.
    nonisolated static func holder(in hotKeys: [String: Any]) -> Holder? {
        func isOnSpace(_ entry: Any?, unknown: Bool) -> Bool {
            guard let entry = entry as? [String: Any] else { return unknown }
            guard entry["enabled"] as? Bool ?? true else { return false }
            // A character, a key code and the modifiers.
            guard let keys = (entry["value"] as? [String: Any])?["parameters"] as? [Int], keys.count == 3 else { return unknown }
            let modifiers = NSEvent.ModifierFlags(rawValue: UInt(bitPattern: keys[2])).intersection([.command, .option, .control, .shift])
            return keys[1] == kVK_Space && modifiers == .command
        }
        if isOnSpace(hotKeys["64"], unknown: true) { return .spotlight }
        return hotKeys.contains { $0.key != "64" && isOnSpace($0.value, unknown: false) } ? .other : nil
    }

    static func openSystemSettings() {
        if let url = URL(string: "x-apple.systempreferences:com.apple.Keyboard-Settings.extension") { NSWorkspace.shared.open(url) }
    }
}

/// Settings › Shortcuts: opens the guide.
struct SpaceGuideRow: View {
    /// The harness's: the guide opens with this, by itself.
    static var pretend: SpaceGuide.Mac?

    @ObservedObject private var prefs = Preferences.shared
    @State private var isOpen = false

    var body: some View {
        let isOn = prefs.shortcuts[.openDrawer] == .commandSpace
        LabeledContent {
            Button(isOn ? "Change Back…" : "Use ⌘Space…") { isOpen = true }
        } label: {
            VStack(alignment: .leading, spacing: 2) {
                Text("In place of Spotlight")
                Text(isOn ? "Drawer opens with ⌘Space." : "Open Drawer with ⌘Space. macOS has to let go of it first.").font(.callout).foregroundStyle(.secondary)
            }
        }
        .sheet(isPresented: $isOpen) { SpaceGuideSheet(guide: SpaceGuide(Self.pretend ?? .init())) }
        .onAppear { if Self.pretend != nil { isOpen = true } }
    }
}

struct SpaceGuideSheet: View {
    @StateObject private var guide: SpaceGuide
    @Environment(\.dismiss) private var dismiss

    init(guide: @autoclosure @escaping () -> SpaceGuide) { _guide = StateObject(wrappedValue: guide()) }

    var body: some View {
        VStack(spacing: 0) {
            Form {
                Section {
                    step(1, "Free it from Spotlight", free, done: guide.holder == nil) {
                        if guide.holder != nil { Button("Open System Settings", action: SpaceGuide.openSystemSettings) }
                    }
                    step(2, "Try it", tried, done: guide.isOn || guide.arrived) { EmptyView() }
                    step(3, "Use it", used, done: guide.isOn) {
                        if guide.isOn {
                            Button("Back to \(guide.back.display)") { guide.goBack() }
                        } else {
                            Button("Use ⌘Space") { guide.use() }.disabled(!guide.canUse)
                        }
                    }
                } header: {
                    Text("Open Drawer with ⌘Space")
                } footer: {
                    if guide.isOn || guide.wentBack {
                        Text("\(guide.isOn ? "To have Spotlight back, go back to \(guide.back.display) here" : "Drawer opens with \(guide.back.display) again. To have Spotlight back"), \(guide.isOn ? "then " : "")turn on \(Self.path) again.")
                            .font(.callout).foregroundStyle(.secondary).multilineTextAlignment(.leading)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
            }
            .formStyle(.grouped)
            HStack {
                Spacer()
                Button("Done") { dismiss() }.keyboardShortcut(.defaultAction)
            }
            .padding([.horizontal, .bottom], 20)
        }
        .frame(width: 500)
        .fixedSize(horizontal: false, vertical: true)
        .task {
            while !Task.isCancelled {
                guide.look()
                try? await Task.sleep(for: .seconds(1))
            }
        }
        .onDisappear { guide.stop() }
    }

    /// What macOS calls it: `DefaultShortcutsTable.xml` in its Keyboard settings.
    private static let path = "Show Spotlight search in System Settings › Keyboard › Keyboard Shortcuts… › Spotlight"

    private var free: String {
        switch guide.holder {
        case nil: "macOS doesn't use ⌘Space itself."
        case .spotlight: "There, click Keyboard Shortcuts…, then Spotlight, and turn off Show Spotlight search. This page notices."
        case .other: "Another of macOS's own shortcuts is on ⌘Space. There, click Keyboard Shortcuts…, find it and turn it off. This page notices."
        }
    }

    private var tried: String {
        if guide.isOn { return "⌘Space reaches Drawer." }
        if let command = guide.command { return "Drawer has ⌘Space for \(command.title) now. The panel takes it over." }
        guard guide.arrived else { return guide.holder == nil ? "Press ⌘Space now." : "Then press ⌘Space here." }
        // macOS lets both have it, and doesn't tell either.
        return "It reached Drawer. " + (guide.launcher.map { "\($0) is running too: if it opened as well, take ⌘Space away from it in its settings, or both will open." }
            ?? "If something else opened as well, take ⌘Space away from it first, or both will open.")
    }

    private var used: String {
        if guide.isOn { return "Drawer opens with ⌘Space." }
        return "Drawer then opens with ⌘Space\(guide.current.map { " instead of \($0.display)" } ?? "")."
    }

    private func step(_ number: Int, _ title: String, _ text: String, done: Bool, @ViewBuilder button: () -> some View) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Image(systemName: done ? "checkmark.circle.fill" : "\(number).circle")
                .font(.system(size: 16))
                .foregroundStyle(done ? AnyShapeStyle(.green) : AnyShapeStyle(.secondary))
            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                Text(text).font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 12)
            button()
        }
        .accessibilityElement(children: .contain)
    }
}
