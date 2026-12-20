import AppKit
import SwiftUI

/// The Settings window: a standard macOS toolbar-tab window hosting SwiftUI forms.
@MainActor
final class SettingsWindowController: NSWindowController {
    static let shared = SettingsWindowController()

    enum Tab: Int { case general, appearance, capture, shortcuts, about }

    private let tabs = NSTabViewController()

    private init() {
        tabs.tabStyle = .toolbar
        let window = NSWindow(contentViewController: tabs)
        super.init(window: window)

        add(GeneralSettings(), title: "General", symbol: "gearshape")
        add(AppearanceSettings(), title: "Appearance", symbol: "paintpalette")
        add(CaptureSettings(), title: "Capture", symbol: "camera.viewfinder")
        add(ShortcutSettings(), title: "Shortcuts", symbol: "command")
        add(AboutSettings(), title: "About", symbol: "info.circle")

        window.styleMask = [.titled, .closable]
        window.toolbarStyle = .preference
        window.isReleasedWhenClosed = false
        window.center()
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    private func add<V: View>(_ view: V, title: String, symbol: String) {
        let host = NSHostingController(rootView: view)
        host.sizingOptions = [.preferredContentSize]
        host.title = title // shown as the window title
        let item = NSTabViewItem(viewController: host)
        item.label = title
        item.image = NSImage(systemSymbolName: symbol, accessibilityDescription: title)
        tabs.addTabViewItem(item)
    }

    func show(_ tab: Tab = .general) {
        tabs.selectedTabViewItemIndex = tab.rawValue
        if let window { DockPresence.track(window) } // in the Dock and ⌘Tab while open
        NSApp.activate()
        window?.makeKeyAndOrderFront(nil)
    }
}

// MARK: - Tabs

private let formWidth: CGFloat = 480

private struct GeneralSettings: View {
    @ObservedObject private var prefs = Preferences.shared

    var body: some View {
        Form {
            Section {
                Toggle("Open Cropmark when you log in", isOn: Binding(
                    get: { prefs.launchAtLogin },
                    set: { prefs.launchAtLogin = $0 }))
                    .tint(Brand.accent)
                if prefs.launchAtLoginNeedsApproval {
                    Text("Allow Cropmark in System Settings → General → Login Items.")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
                Toggle("Play the shutter sound", isOn: $prefs.playSound)
                    .tint(Brand.accent)
            }
        }
        .formStyle(.grouped)
        .frame(width: formWidth)
        .fixedSize(horizontal: false, vertical: true)
    }
}

private struct AppearanceSettings: View {
    @ObservedObject private var prefs = Preferences.shared

    var body: some View {
        Form {
            Section("Appearance") {
                Picker("Appearance", selection: $prefs.appearance) {
                    ForEach(AppearanceChoice.allCases) { choice in
                        Text(choice.title).tag(choice)
                    }
                }
                .pickerStyle(.radioGroup)
                .labelsHidden()
            }
            Section {
                LabeledContent("Accent color") {
                    HStack(spacing: 7) {
                        ForEach(AccentChoice.allCases) { choice in
                            AccentSwatch(choice: choice, selected: prefs.accent == choice) {
                                prefs.accent = choice
                            }
                        }
                    }
                }
                Text("\(prefs.accent.title). Used for selections, crop marks, switches and the Copy button. Annotation colors don't change.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .formStyle(.grouped)
        .tint(Brand.accent)
        .frame(width: formWidth)
        .fixedSize(horizontal: false, vertical: true)
    }
}

/// A round color button, ringed when chosen. The macOS accent swatch is split, as in System Settings.
private struct AccentSwatch: View {
    let choice: AccentChoice
    let selected: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            ZStack {
                if choice == .system {
                    Circle().fill(AngularGradient(colors: [.red, .orange, .yellow, .green, .blue, .purple, .pink, .red],
                                                  center: .center))
                    Circle().fill(Color(nsColor: choice.color)).padding(4)
                } else {
                    Circle().fill(Color(nsColor: choice.color))
                }
                if selected {
                    Circle().fill(.white).frame(width: 6, height: 6)
                }
            }
            .frame(width: 18, height: 18)
            .overlay(Circle().stroke(Color.primary.opacity(0.15), lineWidth: 0.5))
            .padding(2)
            .overlay(Circle().stroke(selected ? Color(nsColor: choice.color) : .clear, lineWidth: 1.5))
            .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .help(choice.title)
        .accessibilityLabel(choice.title)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}

private struct CaptureSettings: View {
    @ObservedObject private var prefs = Preferences.shared

    var body: some View {
        Form {
            Section("After capturing") {
                Picker("After capturing", selection: $prefs.afterCapture) {
                    ForEach(AfterCapture.allCases) { option in
                        Text(option.title).tag(option)
                    }
                }
                .pickerStyle(.radioGroup)
                .labelsHidden()
                .tint(Brand.accent)
                Text("Applies to area, full-screen, last-area, scrolling and full-page captures. Copy Text always copies text.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
            Section("Editor") {
                Toggle("Close the editor after copying", isOn: $prefs.closeEditorAfterCopy)
                    .tint(Brand.accent)
            }
            Section("Save screenshots to") {
                HStack {
                    Image(nsImage: NSWorkspace.shared.icon(forFile: prefs.saveFolderPath))
                        .resizable()
                        .frame(width: 20, height: 20)
                    Text(prefs.saveFolder.lastPathComponent)
                        .help(prefs.saveFolderPath)
                    Spacer()
                    Button("Choose…", action: chooseFolder)
                }
                Text("Also where Save… starts in the editor.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
        .frame(width: formWidth)
        .fixedSize(horizontal: false, vertical: true)
    }

    private func chooseFolder() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.canCreateDirectories = true
        panel.directoryURL = prefs.saveFolder
        panel.prompt = "Choose"
        if panel.runModal() == .OK, let url = panel.url {
            prefs.saveFolderPath = url.path
        }
    }
}

private struct ShortcutSettings: View {
    @ObservedObject private var prefs = Preferences.shared

    var body: some View {
        Form {
            Section {
                ForEach(CommandID.allCases, id: \.self) { id in
                    LabeledContent {
                        ShortcutRecorder(id: id)
                    } label: {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(id.title)
                            if let problem = problem(for: id) {
                                Text(problem)
                                    .font(.caption)
                                    .foregroundStyle(.orange)
                                    .fixedSize(horizontal: false, vertical: true)
                            }
                        }
                    }
                }
            } footer: {
                Text("Click a shortcut, then press the new keys. Delete removes it, Esc keeps the old one.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
            if CommandID.allCases.contains(where: { prefs.shortcuts[$0]?.clashingSystemScreenshotShortcut != nil }) {
                Section {
                    Button("Open Keyboard Shortcuts in System Settings") {
                        if let url = URL(string: "x-apple.systempreferences:com.apple.Keyboard-Settings.extension") {
                            NSWorkspace.shared.open(url)
                        }
                    }
                } footer: {
                    Text("There, choose Keyboard Shortcuts → Screenshots and turn off the one named above.")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
            }
            Section {
                Button("Restore Default Shortcuts") { prefs.restoreDefaultShortcuts() }
            }
        }
        .formStyle(.grouped)
        .frame(width: formWidth)
        .fixedSize(horizontal: false, vertical: true)
    }

    /// Why a shortcut won't reach Cropmark, if it won't.
    private func problem(for id: CommandID) -> String? {
        guard let shortcut = prefs.shortcuts[id] else { return nil }
        if let system = shortcut.clashingSystemScreenshotShortcut {
            return "macOS uses \(shortcut.display) for “\(system)”, so it won't reach Cropmark until you turn that off."
        }
        if prefs.unavailableShortcuts.contains(id) {
            return "Another app is already using \(shortcut.display). Pick a different one."
        }
        return nil
    }
}

/// Listens for a new shortcut. Only one shortcut row records at a time.
@MainActor
final class ShortcutRecording: ObservableObject {
    static let shared = ShortcutRecording()
    @Published private(set) var active: CommandID?
    private var monitor: Any?

    func toggle(_ id: CommandID) {
        active == id ? stop() : start(id)
    }

    private func start(_ id: CommandID) {
        stop()
        active = id
        Preferences.shared.isRecordingShortcut = true // pauses global shortcuts so they can be typed here
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            MainActor.assumeIsolated { self?.handle(event) }
            return nil // swallow the key while recording
        }
    }

    func stop() {
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
        guard active != nil else { return }
        active = nil
        Preferences.shared.isRecordingShortcut = false
    }

    private func handle(_ event: NSEvent) {
        guard let id = active else { return }
        let prefs = Preferences.shared
        switch Int(event.keyCode) {
        case 53: // Esc: keep the old shortcut
            stop()
        case 51, 117: // Delete: remove it
            prefs.shortcuts[id] = nil
            stop()
        default:
            guard let shortcut = Shortcut(event: event) else {
                NSSound.beep() // needs ⌃, ⌥ or ⌘
                return
            }
            // One shortcut can only do one thing: take it off any other command.
            var updated = prefs.shortcuts
            for other in CommandID.allCases where other != id && updated[other] == shortcut {
                updated[other] = nil
            }
            updated[id] = shortcut
            prefs.shortcuts = updated
            stop()
        }
    }
}

/// Click, then press a key combination to set it.
private struct ShortcutRecorder: View {
    let id: CommandID
    @ObservedObject private var prefs = Preferences.shared
    @ObservedObject private var recording = ShortcutRecording.shared

    private var isRecording: Bool { recording.active == id }

    var body: some View {
        Button { recording.toggle(id) } label: {
            Text(isRecording ? "Press keys…" : (prefs.shortcuts[id]?.display ?? "None"))
                .monospacedDigit()
                .foregroundStyle(isRecording ? Brand.accent : (prefs.shortcuts[id] == nil ? .secondary : .primary))
                .frame(minWidth: 120)
        }
        .onDisappear {
            if isRecording { recording.stop() }
        }
    }
}

private struct AboutSettings: View {
    private var version: String {
        let info = Bundle.main.infoDictionary
        let short = info?["CFBundleShortVersionString"] as? String ?? "dev"
        let build = info?["CFBundleVersion"] as? String ?? "0"
        return "Version \(short) (\(build))"
    }

    var body: some View {
        VStack(spacing: 10) {
            Image(nsImage: NSApp.applicationIconImage)
                .resizable()
                .frame(width: 96, height: 96)
            Text("Cropmark")
                .font(.system(size: 22, weight: .semibold))
            Text(version)
                .foregroundStyle(.secondary)
                .monospacedDigit()
            Text("Capture, mark up and measure anything on your screen.")
                .padding(.top, 4)
        }
        .padding(.vertical, 28)
        .frame(width: formWidth)
    }
}
