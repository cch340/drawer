import AppKit
import SwiftUI

/// The steps of the window a new install starts with. Kept in `Preferences.welcome` until it's
/// done: allowing Screen Recording reopens Drawer, which then comes back to the same step.
enum WelcomeStep: String, CaseIterable {
    case welcome, tools, permissions, ready

    /// The ones there are: no permissions when nothing that's on needs one.
    static func shown(permissions: Bool) -> [WelcomeStep] {
        allCases.filter { $0 != .permissions || permissions }
    }

    /// The step before or after this one. (This one may be gone from `shown`: Settings can switch
    /// tools off meanwhile.)
    func beside(forward: Bool, in shown: [WelcomeStep]) -> WelcomeStep? {
        forward ? shown.first { $0.place > place } : shown.last { $0.place < place }
    }

    /// Its number, from 1.
    func number(in shown: [WelcomeStep]) -> Int { shown.filter { $0.place <= place }.count }

    private var place: Int { Self.allCases.firstIndex(of: self)! }
}

/// The welcome window's decisions, without UI.
///
/// It's only for a new install: people updating have chosen already. It has choices, each with a
/// line about it; it isn't a tutorial. Import comes before the tools, because a file says which
/// of them are on.
@MainActor
enum Welcome {
    /// Whether Drawer (or Cropmark.app before it) has never run here: it has no data and no
    /// settings of its own. macOS may have put some of its own in an app's defaults.
    static func isNew(settings: [String], hasData: Bool) -> Bool {
        !hasData && settings.allSatisfy { key in ["NS", "Apple", "com.apple."].contains { key.hasPrefix($0) } }
    }

    /// Asked before anything is opened or saved.
    static var isNewHere: Bool {
        let domain = Bundle.main.bundleIdentifier ?? ProcessInfo.processInfo.processName
        let settings = UserDefaults.standard.persistentDomain(forName: domain).map { Array($0.keys) } ?? []
        let data = ClipStore.defaultURL.deletingLastPathComponent().deletingLastPathComponent() // Application Support/Drawer
        return isNew(settings: settings, hasData: FileManager.default.fileExists(atPath: data.path))
    }

    /// On a new install: every tool on, and the window waiting.
    static func beginIfNew(_ prefs: Preferences) {
        guard prefs.welcome == nil, isNewHere else { return }
        prefs.welcome = .welcome
        for tool in DrawerTool.allCases { prefs.setEnabled(tool, true) }
    }

    /// What the tools that are on use a permission for. Empty when none needs it.
    static func uses(_ permission: Permission, _ tools: Set<DrawerTool>) -> String {
        let all: [(DrawerTool, String)] = switch permission {
        case .screenRecording: [(.cropmark, "screenshots"), (.screenmark, "recordings")]
        case .accessibility: [(.clipmark, "pasting"), (.typemark, "abbreviations"), (.tilemark, "moving windows"), (.cropmark, "full page capture")]
        }
        let used = all.filter { tools.contains($0.0) }.map(\.1)
        return used.isEmpty ? "" : "For " + used.formatted(.list(type: .and).locale(Locale(identifier: "en_US"))) + "."
    }

    static func needed(_ tools: Set<DrawerTool>) -> [Permission] {
        Permission.allCases.filter { !uses($0, tools).isEmpty }
    }

    /// The tool in a few words: `DrawerTool.summary` is Settings'.
    static func line(_ tool: DrawerTool) -> String {
        switch tool {
        case .cropmark: "Take screenshots and mark them up."
        case .clipmark: "Keeps what you copy, so you can paste it again. Encrypted, and only on this Mac."
        case .typemark: "Type a short abbreviation, get the full text. What you type isn't saved."
        case .tilemark: "Move and resize windows from the keyboard."
        case .screenmark: "Record the screen, then trim it or make a GIF."
        }
    }
}

@MainActor
final class WelcomeModel: ObservableObject {
    @Published private(set) var step: WelcomeStep { didSet { if live { prefs.welcome = step } } }
    /// "Import from a PC or Mac" is chosen.
    @Published var imports = false
    /// The file that's being imported.
    @Published var file: ImportFile?
    /// What an import did, or why the file can't be used.
    @Published var notice: (text: String, failed: Bool)?
    /// The last step's switches.
    @Published var login = true
    @Published var daily = true

    struct ImportFile: Identifiable {
        let id = UUID()
        let data: Data
    }

    var onFinish: () -> Void = {}
    /// Closes the window.
    var onDone: () -> Void = {}
    /// False for the harness: nothing is saved or switched on.
    private let live: Bool
    private let prefs = Preferences.shared

    init(step: WelcomeStep, live: Bool) {
        self.step = step
        self.live = live
    }

    var tools: Set<DrawerTool> { Set(DrawerTool.allCases.filter(prefs.isEnabled)) }
    var steps: [WelcomeStep] { WelcomeStep.shown(permissions: !Welcome.needed(tools).isEmpty) }

    func goOn() {
        if step == .welcome, imports { return chooseFile() }
        if let next = step.beside(forward: true, in: steps) { return go(next) }
        finish()
        onDone()
    }

    func goBack() {
        if let previous = step.beside(forward: false, in: steps) { go(previous) }
    }

    private func go(_ to: WelcomeStep) {
        notice = nil
        step = to
    }

    private func chooseFile() {
        notice = nil
        do {
            if let data = try TransferSection.chooseFile() { file = ImportFile(data: data) }
        } catch {
            notice = (error.localizedDescription, true)
        }
    }

    func imported(_ message: String) {
        imports = false // Back, then Continue, doesn't ask for the file again
        go(.tools)
        notice = (message, false)
    }

    /// Done, or closed before that: what was chosen so far stays. The last step's switches count
    /// only once they were seen.
    func finish() {
        guard live else { return }
        if step == .ready {
            Updater.shared.choose(daily: daily)
            if prefs.launchAtLogin != login { prefs.launchAtLogin = login }
            if login, !prefs.launchAtLogin {
                Toast.show("Drawer won't open at login yet", detail: "Allow it in System Settings → General → Login Items.",
                           symbol: "info.circle.fill", duration: 5)
            }
        }
        prefs.welcome = nil
        onFinish()
    }
}

@MainActor
final class WelcomeWindowController: NSWindowController, NSWindowDelegate {
    let model: WelcomeModel

    init(step: WelcomeStep, live: Bool = true) {
        model = WelcomeModel(step: step, live: live)
        let window = NSWindow(contentViewController: NSHostingController(rootView: WelcomeView(model: model)))
        super.init(window: window)
        window.title = "Welcome to Drawer"
        window.titleVisibility = .hidden
        window.titlebarAppearsTransparent = true
        window.styleMask = [.titled, .closable, .miniaturizable]
        window.isReleasedWhenClosed = false
        window.delegate = self
        CaptureVisibility.show(window)
        window.center()
        model.onDone = { [weak self] in self?.close() }
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    func show() {
        guard let window else { return }
        DockPresence.track(window) // in the Dock and ⌘Tab while open
        NSApp.activate()
        window.makeKeyAndOrderFront(nil)
    }

    /// The close button and ⌘W. Not when Drawer quits or reopens: then the step is kept.
    func windowShouldClose(_ sender: NSWindow) -> Bool {
        model.finish()
        return true
    }
}

// MARK: - The pages

private struct WelcomeView: View {
    @ObservedObject var model: WelcomeModel

    var body: some View {
        VStack(spacing: 0) {
            VStack(alignment: .leading, spacing: 0) {
                switch model.step {
                case .welcome: StartPage(model: model)
                case .tools: ToolsPage(model: model)
                case .permissions: PermissionsPage(tools: model.tools)
                case .ready: ReadyPage(model: model)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            Divider()
            HStack(spacing: 8) {
                Text("\(model.step.number(in: model.steps)) of \(model.steps.count)").font(.callout).foregroundStyle(.secondary)
                Spacer()
                if model.step != .welcome {
                    Button(action: model.goBack) { Text("Back").frame(minWidth: 72) }
                }
                Button(action: model.goOn) { Text(model.step == .ready ? "Done" : "Continue").frame(minWidth: 72) }
                    .buttonStyle(.borderedProminent)
                    .tint(Brand.accent)
                    .keyboardShortcut(.defaultAction)
            }
            .controlSize(.large)
            .padding(.horizontal, 28)
            .frame(height: 64)
        }
        .frame(width: 560, height: 500)
        // One background for the whole window, also behind the forms.
        .scrollContentBackground(.hidden)
        .background(Color(nsColor: .windowBackgroundColor))
        .sheet(item: $model.file) { file in
            ImportSheet(data: file.data) { model.imported($0) }
        }
    }
}

private struct PageTitle: View {
    let title: String
    let line: String

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(title).font(.system(size: 26, weight: .semibold))
            Text(line).font(.system(size: 13.5)).foregroundStyle(.secondary)
        }
        .fixedSize(horizontal: false, vertical: true)
        .padding(.horizontal, 28)
        .padding(.top, 12)
    }
}

private struct Note: View {
    let text: String
    var warning = false

    var body: some View {
        Text(text)
            .font(.callout)
            .foregroundStyle(warning ? AnyShapeStyle(.orange) : AnyShapeStyle(.secondary))
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
    }
}

private struct StartPage: View {
    @ObservedObject var model: WelcomeModel

    var body: some View {
        VStack(alignment: .leading, spacing: 24) {
            HStack(spacing: 0) {
                Image(nsImage: NSApp.applicationIconImage).resizable().frame(width: 64, height: 64)
                    .padding(.leading, 28).padding(.trailing, -14)
                    .accessibilityHidden(true)
                PageTitle(title: "Welcome to Drawer", line: "Screenshots, clipboard, snippets and recording in one app.")
            }
            VStack(alignment: .leading, spacing: 14) {
                HStack(spacing: 12) {
                    choice("Set up as new", "Start with every tool on. It takes a minute.", symbol: "plus", imports: false)
                    choice("Import from a PC or Mac", "Bring your settings, snippets and clips in one file.", symbol: "square.and.arrow.down", imports: true)
                }
                Note(text: "To make the file, open Drawer on the other device, go to Settings › General and choose Export.")
                if let notice = model.notice { Note(text: notice.text, warning: notice.failed) }
            }
            .padding(.horizontal, 28)
        }
        .padding(.top, 12)
    }

    /// One of the two ways to start: a card to click, outlined in the accent when chosen.
    private func choice(_ title: String, _ line: String, symbol: String, imports: Bool) -> some View {
        let chosen = model.imports == imports
        let shape = RoundedRectangle(cornerRadius: 10, style: .continuous)
        return Button { model.imports = imports } label: {
            VStack(alignment: .leading, spacing: 6) {
                HStack(alignment: .top) {
                    Image(systemName: symbol).font(.system(size: 22)).frame(height: 28)
                    Spacer()
                    Image(systemName: chosen ? "largecircle.fill.circle" : "circle").font(.system(size: 16))
                        .foregroundStyle(chosen ? AnyShapeStyle(Brand.accent) : AnyShapeStyle(.tertiary))
                }
                Spacer()
                Text(title).font(.system(size: 15, weight: .semibold))
                Text(line).font(.callout).foregroundStyle(.secondary).multilineTextAlignment(.leading)
                    .frame(height: 34, alignment: .topLeading)
            }
            .padding(16)
            .frame(maxWidth: .infinity, alignment: .leading)
            .frame(height: 156)
            .background(shape.fill(Color.primary.opacity(0.04)))
            .overlay(shape.strokeBorder(chosen ? AnyShapeStyle(Brand.accent) : AnyShapeStyle(Color.primary.opacity(0.15)), lineWidth: chosen ? 2 : 1))
            .contentShape(shape)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(chosen ? .isSelected : [])
    }
}

/// A row's icon, name and line.
private struct RowLabel: View {
    var symbol: String?
    let title: String
    let line: String

    var body: some View {
        HStack(spacing: 12) {
            if let symbol { Image(systemName: symbol).font(.system(size: 17)).frame(width: 24).accessibilityHidden(true) }
            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                Text(line).font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
        }
    }
}

private struct ToolsPage: View {
    @ObservedObject var model: WelcomeModel
    @ObservedObject private var prefs = Preferences.shared

    var body: some View {
        PageTitle(title: "Choose your tools", line: "Turn off any you don't want. You can change this later.")
        Form {
            Section {
                ForEach(DrawerTool.allCases, id: \.self) { tool in
                    Toggle(isOn: Binding(get: { prefs.isEnabled(tool) }, set: { prefs.setEnabled(tool, $0) })) {
                        HStack(spacing: 8) {
                            RowLabel(symbol: tool.symbol, title: tool.title, line: Welcome.line(tool))
                            Spacer(minLength: 0)
                            if let keys = keys(tool) { Keycap(label: keys).fixedSize() }
                        }
                    }
                    .tint(Brand.accent)
                }
            } footer: {
                if let notice = model.notice { Note(text: notice.text, warning: notice.failed) }
            }
        }
        .formStyle(.grouped)
    }

    /// The shortcut each tool is used with most, or an abbreviation from the examples (which an
    /// import may have replaced).
    private func keys(_ tool: DrawerTool) -> String? {
        switch tool {
        case .cropmark: prefs.shortcuts[.area]?.display
        case .clipmark: prefs.shortcuts[.clipboardHistory]?.display
        case .typemark: SettingsWindowController.typemark?.model.library.snippet(abbreviation: ";date")?.abbreviation
        case .tilemark: prefs.shortcuts[.leftHalf]?.display
        case .screenmark: prefs.shortcuts[.recordArea]?.display
        }
    }
}

private struct PermissionsPage: View {
    let tools: Set<DrawerTool>
    @State private var granted: Set<Permission> = Self.read()

    private static func read() -> Set<Permission> { Set(Permission.allCases.filter(\.granted)) }

    var body: some View {
        let needed = Welcome.needed(tools)
        PageTitle(title: "Let Drawer do its work", line: "macOS asks you to allow \(needed.count == 1 ? "one thing" : "two things") for the tools you chose.")
        Form {
            Section {
                ForEach(needed, id: \.self) { permission in
                    LabeledContent {
                        if granted.contains(permission) {
                            Label("Allowed", systemImage: "checkmark.circle.fill").foregroundStyle(.green)
                        } else {
                            Button("Turn On…") { permission.openSystemSettings() }
                        }
                    } label: {
                        RowLabel(symbol: permission == .screenRecording ? "rectangle.inset.filled.badge.record" : "accessibility",
                                 title: permission.title, line: Welcome.uses(permission, tools))
                    }
                }
            } footer: {
                Note(text: needed.allSatisfy(granted.contains)
                    ? "You can see these any time in Settings › General."
                    : "Each button opens System Settings: turn on Drawer in the list there. macOS may ask to reopen Drawer, and you'll come back to this page. You can also do this later, in Settings › General.")
            }
        }
        .formStyle(.grouped)
        // Permissions arrive without a notification.
        .task {
            while !Task.isCancelled {
                let now = Self.read()
                if now != granted { granted = now }
                try? await Task.sleep(for: .seconds(1))
            }
        }
    }
}

private struct ReadyPage: View {
    @ObservedObject var model: WelcomeModel
    @ObservedObject private var prefs = Preferences.shared
    @ObservedObject private var updater = Updater.shared

    var body: some View {
        PageTitle(title: "Ready to go", line: "You can change all of this later in Settings.")
        Form {
            Section {
                Toggle(isOn: $model.login) {
                    RowLabel(symbol: "power", title: "Open at login", line: "Start Drawer when you log in to this Mac.")
                }
                // A copy built from source doesn't update itself.
                if updater.isOn {
                    Toggle(isOn: $model.daily) {
                        RowLabel(symbol: "arrow.triangle.2.circlepath", title: "Look for updates once a day",
                                 line: "Asks GitHub for the newest version. You decide when to install.")
                    }
                }
            }
            .tint(Brand.accent)
            Section {
                menuBar
                let keys = prefs.shortcuts[.openDrawer]?.display
                LabeledContent {
                    if let keys { Keycap(label: keys).fixedSize() }
                } label: {
                    RowLabel(title: "Drawer lives in the menu bar",
                             line: keys == nil ? "Click its icon for the menu, which has everything it does."
                                 : "Click its icon for the menu, or press the shortcut to find everything it does.")
                }
            }
        }
        .formStyle(.grouped)
    }

    /// The end of the menu bar, with Drawer's icon ringed.
    private var menuBar: some View {
        HStack(spacing: 14) {
            Spacer()
            Image(nsImage: Brand.menuBarImage()).renderingMode(.template)
                .padding(.horizontal, 7).padding(.vertical, 4)
                .overlay(RoundedRectangle(cornerRadius: 6, style: .continuous).strokeBorder(Brand.accent, lineWidth: 2))
            Image(systemName: "wifi")
            Image(systemName: "battery.75percent")
            Text(Date(), style: .time).monospacedDigit()
        }
        .font(.system(size: 13))
        .accessibilityHidden(true)
    }
}
