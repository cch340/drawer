import AppKit
import SwiftUI

/// The Settings window: a standard macOS toolbar-tab window hosting SwiftUI forms.
@MainActor
final class SettingsWindowController: NSWindowController {
    static let shared = SettingsWindowController()

    enum Tab: Int { case general, appearance, cropmark, clipmark, typemark, tilemark, screenmark, shortcuts, sync, about }

    /// For the Clipmark tab's Clear History (nil when the history couldn't be opened).
    static var clipmark: ClipmarkController?
    /// What Drawer's panel remembers, for Forget.
    static var panelUse: PanelUse?
    /// For the Typemark tab: its status, and Edit Snippets.
    static var typemark: TypemarkController?

    /// For the Sync tab. (Without `AppDelegate`: one that can't sync.)
    static var sync = SyncController()

    private let tabs = NSTabViewController()

    private init() {
        tabs.tabStyle = .toolbar
        let window = NSWindow(contentViewController: tabs)
        super.init(window: window)

        add(GeneralSettings(), title: "General", symbol: "gearshape")
        add(AppearanceSettings(), title: "Appearance", symbol: "paintpalette")
        add(CropmarkSettingsView(), title: "Cropmark", symbol: DrawerTool.cropmark.symbol)
        add(ClipmarkSettingsView(), title: "Clipmark", symbol: DrawerTool.clipmark.symbol)
        if let typemark = Self.typemark {
            add(TypemarkSettingsView(controller: typemark, model: typemark.model), title: "Typemark", symbol: DrawerTool.typemark.symbol)
        }
        add(TilemarkSettingsView(), title: "Tilemark", symbol: DrawerTool.tilemark.symbol)
        add(ScreenmarkSettingsView(), title: "Screenmark", symbol: DrawerTool.screenmark.symbol)
        add(ShortcutSettings(), title: "Shortcuts", symbol: "command")
        add(SyncSettingsView(sync: Self.sync), title: "Sync", symbol: "arrow.triangle.2.circlepath")
        add(AboutSettings(), title: "About", symbol: "info.circle")

        window.styleMask = [.titled, .closable]
        window.toolbarStyle = .preference
        window.isReleasedWhenClosed = false
        CaptureVisibility.show(window)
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
        NSApp.comeForward()
        window?.makeKeyAndOrderFront(nil)
    }
}

// MARK: - Tabs

/// Wide enough for every tab in the toolbar. Any that don't fit go in a » menu, and while a menu is
/// open macOS holds back shortcuts, so Settings couldn't be captured then.
let formWidth: CGFloat = 700

/// Each permission, what it's for, and whether Drawer has it. Read again whenever Drawer or the
/// window comes to the front, such as on the way back from System Settings.
private struct PermissionsSection: View {
    @State private var granted: [Permission: Bool] = Self.read()

    private static func read() -> [Permission: Bool] {
        Dictionary(uniqueKeysWithValues: Permission.allCases.map { ($0, $0.granted) })
    }

    var body: some View {
        Section {
            ForEach(Permission.allCases, id: \.self) { permission in
                LabeledContent {
                    if granted[permission] == true {
                        Label("Allowed", systemImage: "checkmark.circle.fill").foregroundStyle(.green)
                    } else {
                        Button("Turn On…") { permission.openSystemSettings() }
                    }
                } label: {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(permission.title)
                        Text(permission.uses).font(.callout).foregroundStyle(.secondary)
                    }
                }
            }
        } header: {
            Text("Permissions")
        } footer: {
            if granted.values.contains(false) {
                Text("Turn on Drawer in the list that opens. Screen Recording may need Drawer to be quit and reopened. If Drawer is already on there, remove it (and any Cropmark) with the − button, then click Turn On… again.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .onAppear { granted = Self.read() }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in granted = Self.read() }
        .onReceive(NotificationCenter.default.publisher(for: NSWindow.didBecomeKeyNotification)) { _ in granted = Self.read() }
    }
}

/// Check for Updates, and whether Drawer looks once a day by itself.
private struct UpdatesSection: View {
    @ObservedObject private var updater = Updater.shared

    var body: some View {
        Section("Updates") {
            if updater.isOn {
                Toggle(isOn: $updater.checksDaily) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Check for updates once a day")
                        Text("Asks GitHub for the newest version and sends nothing about you. Drawer always asks before it installs one.")
                            .font(.callout).foregroundStyle(.secondary)
                    }
                }
                .tint(Brand.accent)
                LabeledContent {
                    Button(updater.available == nil ? "Check for Updates…" : "Update…") { updater.check() }
                        .disabled(!updater.canCheck)
                } label: {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(updater.available.map { "Drawer \($0) is available" } ?? "Drawer \(AboutSettings.shortVersion)")
                        if let date = updater.lastCheck {
                            Text("Last checked \(date.formatted(date: .abbreviated, time: .shortened))")
                                .font(.callout).foregroundStyle(.secondary)
                        }
                    }
                }
            } else {
                Text("This copy was built from source, so it doesn't update itself.")
                    .font(.callout).foregroundStyle(.secondary)
            }
        }
    }
}

/// What Drawer's panel does with what's typed, and remembers.
private struct PanelSection: View {
    @ObservedObject private var prefs = Preferences.shared
    @ObservedObject private var clips = ClipmarkSettings.shared
    @State private var remembers = SettingsWindowController.panelUse?.entries.isEmpty == false
    @State private var asked = FileAccess.asked
    /// The folders Drawer can't look in; nil until that's known.
    @State private var refused: [String]?

    /// Whether Drawer may look in Desktop, Documents and Downloads.
    @ViewBuilder
    private var folders: some View {
        LabeledContent {
            if !asked {
                Button("Allow…") {
                    Task {
                        refused = await FileAccess.ask().map(\.name)
                        asked = true
                    }
                }
            } else if let refused {
                if refused.isEmpty {
                    Label("Allowed", systemImage: "checkmark.circle.fill").foregroundStyle(.green)
                } else {
                    Button("Turn On…") { FileAccess.openSystemSettings() }
                }
            }
        } label: {
            VStack(alignment: .leading, spacing: 2) {
                Text("Files in \(FileAccess.folders.map(\.name).formatted())")
                Text(refused?.isEmpty == false ? "Not allowed: \(refused?.formatted() ?? ""). Turn them on for Drawer in the list that opens."
                     : "macOS asks about each folder. Until it's allowed, the panel finds nothing in it.")
                    .font(.callout).foregroundStyle(.secondary)
            }
        }
    }

    /// What the panel lists of a tool's: off, and not to be changed, while the tool is.
    private func ofTool(_ tool: DrawerTool, _ title: String, _ isOn: Binding<Bool>, _ about: String) -> some View {
        let works = prefs.isEnabled(tool)
        return Toggle(isOn: works ? isOn : .constant(false)) {
            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                Text(works ? about : "\(tool.title) is off. Turn it on under Tools first.").font(.callout).foregroundStyle(.secondary)
            }
        }
        .tint(Brand.accent)
        .disabled(!works)
    }

    private func readFolders() async {
        asked = FileAccess.asked
        if asked { refused = await FileAccess.refused().map(\.name) }
    }

    var body: some View {
        Section {
            Toggle(isOn: $prefs.panelFiles) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Find files and folders")
                    Text("By name, in your home folder. Not what programs keep for themselves.").font(.callout).foregroundStyle(.secondary)
                }
            }
            .tint(Brand.accent)
            if prefs.panelFiles { folders }
            ofTool(.typemark, "Find snippets", $prefs.panelSnippets, "Return puts one in the app you're in, as Find a Snippet does.")
            ofTool(.clipmark, "Find clips", $prefs.panelClips, clips.hideFromCapture
                ? "Return pastes one from the clipboard history. The panel then stays out of screenshots and screen sharing, as Clipmark's history does."
                : "Return pastes one from the clipboard history. People watching your screen can see them: Clipmark isn't set to hide its history.")
            Picker("Search the web with", selection: $prefs.webSearch) {
                ForEach(WebSearch.allCases) { Text($0.title).tag($0) }
            }
            LabeledContent {
                Button("Forget") {
                    SettingsWindowController.panelUse?.forget()
                    remembers = false
                }
                .disabled(!remembers)
            } label: {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Forget what I've used")
                    Text("What you open most from the panel comes first in it. That's kept on this Mac only, and never what you typed.")
                        .font(.callout).foregroundStyle(.secondary)
                }
            }
        } header: {
            Text("Drawer's panel")
        } footer: {
            Text("\(prefs.shortcuts[.openDrawer].map { "Press \($0.display)" } ?? "Choose Open Drawer in the menu") to open apps and files, work out sums, search the web, and start everything Drawer does. Nothing you type there is sent anywhere until you choose the web.")
                .font(.callout)
                .foregroundStyle(.secondary)
        }
        .onReceive(NotificationCenter.default.publisher(for: NSWindow.didBecomeKeyNotification)) { _ in
            remembers = SettingsWindowController.panelUse?.entries.isEmpty == false
            Task { await readFolders() }
        }
        .task { await readFolders() }
    }
}

private struct GeneralSettings: View {
    @ObservedObject private var prefs = Preferences.shared

    var body: some View {
        Form {
            PermissionsSection()
            Section {
                Toggle("Open Drawer when you log in", isOn: Binding(
                    get: { prefs.launchAtLogin },
                    set: { prefs.launchAtLogin = $0 }))
                    .tint(Brand.accent)
                if prefs.launchAtLoginNeedsApproval {
                    Text("Allow Drawer in System Settings → General → Login Items.")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
            }
            Section {
                ForEach(DrawerTool.allCases, id: \.self) { tool in
                    Toggle(isOn: Binding(
                        get: { prefs.isEnabled(tool) },
                        set: { prefs.setEnabled(tool, $0) })) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(tool.title)
                            Text(tool.summary).font(.callout).foregroundStyle(.secondary)
                        }
                    }
                    .tint(Brand.accent)
                }
            } header: {
                Text("Tools")
            } footer: {
                Text("A tool that's off has no shortcuts or menu items, Clipmark stops watching the clipboard and Typemark the keyboard, and a recording that's running is saved. Settings, history and snippets are kept.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
            PanelSection()
            TransferSection()
        }
        .formStyle(.grouped)
        .frame(width: formWidth, height: 680) // taller than some screens, so it scrolls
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

private struct CropmarkSettingsView: View {
    @ObservedObject private var prefs = Preferences.shared

    var body: some View {
        Form {
            Section {
                Toggle("Play the shutter sound", isOn: $prefs.playSound)
                    .tint(Brand.accent)
            }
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
                Picker(selection: $prefs.defaultTool) {
                    ForEach(Tool.starting, id: \.self) { Text($0.title).tag($0) }
                } label: {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Default tool")
                        Text("The tool the editor starts with").font(.callout).foregroundStyle(.secondary)
                    }
                }
            }
            Section("Split Rows") {
                Toggle(isOn: $prefs.rowsIntoCollection) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Keep rows together as a collection")
                        Text("On: the rows stay in table order and can be pasted in order. Off: each row goes into Clipmark's history as an ordinary clip.")
                            .font(.callout).foregroundStyle(.secondary)
                    }
                }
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

private struct ClipmarkSettingsView: View {
    @ObservedObject private var settings = ClipmarkSettings.shared
    @ObservedObject private var prefs = Preferences.shared
    @State private var ignored = ClipmarkSettings.shared.ignoredAppsText
    @State private var unpinned = SettingsWindowController.clipmark?.store.unpinnedCount ?? 0
    @State private var confirmClear = false
    @State private var collections = SettingsWindowController.clipmark?.collections() ?? []
    @State private var confirmDelete: ClipStore.Collection?

    private var textActionsNote: String {
        let keys = prefs.shortcuts[.textActions].map { "press \($0.display)" } ?? "use its shortcut (it has none: set one in Shortcuts)"
        return "Select text in any app and \(keys) to change its case, tidy it, convert it, add it up or search your clips for it."
    }

    var body: some View {
        Form {
            Section {
                Toggle("Keep clipboard history", isOn: Binding(get: { !settings.paused }, set: { settings.paused = !$0 }))
                    .tint(Brand.accent)
                Toggle(isOn: $settings.hideFromCapture) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Hide from screenshots and screen sharing")
                        Text("The history can show anything you've copied. People watching your screen see nothing where it is.")
                            .font(.callout).foregroundStyle(.secondary)
                    }
                }
                .tint(Brand.accent)
                Toggle(isOn: $settings.fuzzySearch) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Fuzzy search")
                        Text("Also find a word's letters in order: “gcm” finds “git commit -m”. Off, a search finds only the words as typed, which suits IDs, hashes and amounts.")
                            .font(.callout).foregroundStyle(.secondary)
                    }
                }
                .tint(Brand.accent)
                Toggle(isOn: $settings.textActions) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Text actions")
                        Text(textActionsNote).font(.callout).foregroundStyle(.secondary)
                    }
                }
                .tint(Brand.accent)
                Picker("Clips to keep", selection: $settings.maxClips) {
                    ForEach(ClipmarkSettings.maxClipsChoices, id: \.self) { Text("\($0)").tag($0) }
                }
                LabeledContent {
                    Button("Clear History…") { confirmClear = true }
                        .disabled(SettingsWindowController.clipmark == nil || unpinned == 0)
                } label: {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("\(unpinned) clips")
                        Text("Pinned clips are always kept.").font(.callout).foregroundStyle(.secondary)
                    }
                }
            }
            Section {
                Picker("Pasting a row puts", selection: $settings.rowsAs) {
                    ForEach(RowsAs.allCases) { Text($0.title).tag($0) }
                }
                .pickerStyle(.radioGroup)
            } header: {
                Text("Table rows from Cropmark")
            } footer: {
                Text("⇧↩ always pastes a row's text. A row's text is what Cropmark read in it, so a search finds it either way.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
            if !collections.isEmpty {
                Section {
                    ForEach(collections) { c in
                        LabeledContent {
                            Button("Delete…") { confirmDelete = c }
                        } label: {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(c.name)
                                Text("\(c.rows) row\(c.rows == 1 ? "" : "s"), \(clipAge(now: nowMs(), then: c.created))")
                                    .font(.callout).foregroundStyle(.secondary)
                            }
                        }
                    }
                } header: {
                    Text("Collections")
                } footer: {
                    Text("Rows split by Cropmark are kept until you delete them: Clips to keep and Clear History leave them alone.")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
            }
            Section {
                TextEditor(text: $ignored)
                    .font(.system(size: 12.5))
                    .frame(height: 96)
                    .onChange(of: ignored) { settings.ignoredAppsText = ignored }
                    .onChange(of: settings.ignoredApps) { _, apps in // changed by an import
                        if TypemarkSettings.apps(from: ignored) != apps { ignored = apps.joined(separator: "\n") }
                    }
            } header: {
                Text("Never keep copies from these apps")
            } footer: {
                Text("One app name per line, as it appears in the Dock (or its bundle ID). Copies that apps mark as private, as password managers do, are never kept either.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
            if SettingsWindowController.clipmark == nil {
                Section {
                    Text("The clipboard history couldn't be opened, so Clipmark isn't keeping anything. Quit Drawer and open it again to retry.")
                        .foregroundStyle(.orange)
                }
            }
        }
        .formStyle(.grouped)
        .frame(width: formWidth, height: 640) // taller than some screens, so it scrolls
        .onAppear {
            unpinned = SettingsWindowController.clipmark?.store.unpinnedCount ?? 0
            collections = SettingsWindowController.clipmark?.collections() ?? []
        }
        .confirmationDialog("Delete “\(confirmDelete?.name ?? "")”?", isPresented: Binding(
            get: { confirmDelete != nil }, set: { if !$0 { confirmDelete = nil } }
        ), presenting: confirmDelete) { c in
            Button("Delete \(c.rows) Row\(c.rows == 1 ? "" : "s")", role: .destructive) {
                SettingsWindowController.clipmark?.deleteCollection(c.id)
                collections = SettingsWindowController.clipmark?.collections() ?? []
            }
        } message: { _ in
            Text("The collection and its rows are deleted from Clipmark.")
        }
        .confirmationDialog("Clear the clipboard history?", isPresented: $confirmClear) {
            Button("Clear \(unpinned) Clips", role: .destructive) {
                SettingsWindowController.clipmark?.clearHistory()
                unpinned = SettingsWindowController.clipmark?.store.unpinnedCount ?? 0
            }
        } message: {
            Text("Pinned clips and table rows from Cropmark are kept.")
        }
    }
}

private struct TypemarkSettingsView: View {
    let controller: TypemarkController
    @ObservedObject var model: TypemarkModel
    @ObservedObject private var settings = TypemarkSettings.shared
    @ObservedObject private var prefs = Preferences.shared
    @State private var excluded = TypemarkSettings.shared.excludedApps.joined(separator: "\n")

    var body: some View {
        Form {
            Section {
                Toggle("Expand snippets", isOn: Binding(get: { !settings.paused }, set: { settings.paused = !$0 }))
                    .tint(Brand.accent)
                LabeledContent {
                    TypemarkStatusButton(status: model.status)
                } label: {
                    Text(model.status.message)
                        .font(.callout)
                        .foregroundStyle(model.status == .on || model.status == .off ? AnyShapeStyle(.secondary) : AnyShapeStyle(.orange))
                }
                LabeledContent {
                    Button("Edit Snippets…") { controller.showSnippets() }.disabled(!prefs.typemarkEnabled)
                } label: {
                    Text("\(model.library.all.count) snippets")
                }
            }
            Section {
                Picker("Expand", selection: $settings.expand) {
                    ForEach(ExpandWhen.allCases) { Text($0.title).tag($0) }
                }
                .pickerStyle(.radioGroup)
                .tint(Brand.accent)
            } footer: {
                Text("A snippet can have its own choice.").font(.callout).foregroundStyle(.secondary)
            }
            Section {
                TextEditor(text: $excluded)
                    .font(.system(size: 12.5))
                    .frame(height: 96)
                    .onChange(of: excluded) { settings.excludedApps = TypemarkSettings.apps(from: excluded) }
                    .onChange(of: settings.excludedApps) { _, apps in // changed by an import
                        if TypemarkSettings.apps(from: excluded) != apps { excluded = apps.joined(separator: "\n") }
                    }
            } header: {
                Text("Never expand in these apps")
            } footer: {
                Text("One app name per line, as it appears in the Dock (or its bundle ID). Nothing expands in password fields either: macOS keeps their keys from every app. What you type is never saved.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
        .frame(width: formWidth)
        .fixedSize(horizontal: false, vertical: true)
        .task { // the permission can be given (or taken) while this is open
            while !Task.isCancelled {
                controller.refreshStatus()
                try? await Task.sleep(for: .seconds(1))
            }
        }
    }
}

private struct TilemarkSettingsView: View {
    @ObservedObject private var prefs = Preferences.shared

    var body: some View {
        Form {
            Section {
                Toggle(isOn: $prefs.tilemarkCycles) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Press a half again to change its size")
                        Text("Half, then two thirds, then one third.").font(.callout).foregroundStyle(.secondary)
                    }
                }
                .tint(Brand.accent)
            }
            Section {
                ForEach(TileAction.groups, id: \.self) { group in
                    ForEach(group, id: \.self) { tile in
                        if let id = CommandID(rawValue: tile.rawValue) {
                            LabeledContent {
                                ShortcutRecorder(id: id)
                            } label: {
                                Label { ShortcutLabel(id: id) } icon: { Image(nsImage: TileIcon.image(tile)).foregroundStyle(.secondary) }
                            }
                        }
                    }
                }
            } header: {
                Text("Shortcuts")
            } footer: {
                Text(prefs.tilemarkEnabled
                     ? "If another window manager, such as Raycast, Rectangle or Magnet, has the same shortcuts, turn them off there. Otherwise both may move the window."
                     : "Tilemark is off, so these do nothing. Turn it on in General.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
        .frame(width: formWidth, height: 600) // the list scrolls
    }
}

private struct ScreenmarkSettingsView: View {
    @ObservedObject private var settings = ScreenmarkSettings.shared

    var body: some View {
        Form {
            Section {
                toggle("Computer sound", "What the Mac plays", $settings.computerSound)
                toggle("Microphone", "Your voice, or whatever it hears", $settings.microphone)
                toggle("Mouse pointer", "Shown in the video", $settings.pointer)
            } header: {
                Text("What to record")
            } footer: {
                note("The bar that shows before a recording has these too. Changing them there changes them here.")
            }
            Section("For whoever watches") {
                toggle("Rings around clicks", "Shows where the mouse is clicked", $settings.clicks)
                toggle("Shortcuts you press", "Like ⌘C, at the bottom of the video. What you type is never shown or kept.", $settings.keys)
                toggle("Camera", "In a round picture you can move and resize", $settings.camera)
                toggle("Zoom and polish afterwards", "The recording opens in the editor, which zooms in on clicks and draws the pointer. The video itself has no pointer.", $settings.polish)
            }
            Section("Video") {
                Picker(selection: $settings.fps) {
                    ForEach(ScreenmarkSettings.fpsChoices, id: \.self) { Text("\($0)").tag($0) }
                } label: {
                    label("Frames per second", "60 is smoother, 30 makes smaller files")
                }
                .pickerStyle(.segmented)
                Picker(selection: $settings.countdown) {
                    ForEach(ScreenmarkSettings.countdownChoices, id: \.self) { Text($0 == 0 ? "Off" : "\($0) s").tag($0) }
                } label: {
                    label("Countdown", "Time to get ready before it starts")
                }
                .pickerStyle(.segmented)
            }
            Section("Save recordings to") {
                HStack {
                    // It's made with the first recording.
                    Image(nsImage: FileManager.default.fileExists(atPath: settings.saveFolderPath)
                        ? NSWorkspace.shared.icon(forFile: settings.saveFolderPath) : NSWorkspace.shared.icon(for: .folder)).resizable().frame(width: 20, height: 20)
                    Text(settings.saveFolder.lastPathComponent).help(settings.saveFolderPath)
                    Spacer()
                    Button("Choose…", action: chooseFolder)
                }
            }
        }
        .formStyle(.grouped)
        .frame(width: formWidth)
        .fixedSize(horizontal: false, vertical: true)
    }

    private func label(_ title: String, _ detail: String) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title)
            Text(detail).font(.callout).foregroundStyle(.secondary)
        }
    }

    private func note(_ text: String) -> some View { Text(text).font(.callout).foregroundStyle(.secondary).frame(maxWidth: .infinity, alignment: .leading) }

    private func toggle(_ title: String, _ detail: String, _ on: Binding<Bool>) -> some View {
        Toggle(isOn: on) { label(title, detail) }.tint(Brand.accent)
    }

    private func chooseFolder() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.canCreateDirectories = true
        panel.directoryURL = settings.saveFolder
        panel.prompt = "Choose"
        if panel.runModal() == .OK, let url = panel.url { settings.saveFolderPath = url.path }
    }
}

private struct ShortcutSettings: View {
    @ObservedObject private var prefs = Preferences.shared

    private func row(_ id: CommandID) -> some View {
        LabeledContent {
            ShortcutRecorder(id: id)
        } label: {
            ShortcutLabel(id: id)
        }
    }

    var body: some View {
        Form {
            // Tilemark's are in its own tab: there are nineteen.
            Section("Drawer") {
                row(.openDrawer)
                SpaceGuideRow()
            }
            ForEach(DrawerTool.allCases.filter { $0 != .tilemark }, id: \.self) { tool in
                Section(tool.title) {
                    ForEach(CommandID.allCases.filter { $0.tool == tool && $0.textAction == nil }, id: \.self) { row($0) }
                }
                if tool == .clipmark {
                    Section {
                        ForEach(TextAction.allCases, id: \.self) { row($0.command) }
                    } header: {
                        Text("Clipmark: One Text Action")
                    } footer: {
                        Text("Runs the action on the selected text straight away, without the panel.").font(.callout).foregroundStyle(.secondary)
                    }
                }
            }
            Section {
            } footer: {
                Text("Click a shortcut, then press the new keys. Delete removes it, Esc keeps the old one. A combination given to one command is taken from any other. Tilemark's are in its own tab.")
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
                Button("Restore Default Shortcuts for Every Tool") { prefs.restoreDefaultShortcuts() }
            }
        }
        .formStyle(.grouped)
        .frame(width: formWidth, height: 640) // taller than some screens, so it scrolls
    }
}

/// A command's name, and why its shortcut won't reach Drawer, if it won't.
private struct ShortcutLabel: View {
    let id: CommandID
    @ObservedObject private var prefs = Preferences.shared

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(id.title)
            if let problem {
                Text(problem)
                    .font(.caption)
                    .foregroundStyle(.orange)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private var problem: String? {
        guard let shortcut = prefs.shortcuts[id] else { return nil }
        if let system = shortcut.clashingSystemScreenshotShortcut {
            return "macOS uses \(shortcut.display) for “\(system)”, so it won't reach Drawer until you turn that off."
        }
        if shortcut == .commandSpace, let holder = SpaceGuide.holder(in: Shortcut.systemHotKeys) {
            return "\(holder == .spotlight ? "Spotlight" : "macOS") uses \(shortcut.display), so it won't reach Drawer until you turn that off."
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
            prefs.give(shortcut, to: id)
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
    static var shortVersion: String {
        Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "dev"
    }

    private var version: String {
        let build = Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? "0"
        return "Version \(Self.shortVersion) (\(build))"
    }

    var body: some View {
        VStack(spacing: 10) {
            Image(nsImage: NSApp.applicationIconImage)
                .resizable()
                .frame(width: 96, height: 96)
            Text("Drawer")
                .font(.system(size: 22, weight: .semibold))
            Text(version)
                .foregroundStyle(.secondary)
                .monospacedDigit()
            VStack(spacing: 4) {
                ForEach(DrawerTool.allCases, id: \.self) { tool in
                    Text("**\(tool.title)**  \(tool.summary)")
                        .foregroundStyle(.secondary)
                }
            }
            .padding(.top, 4)
            Form { UpdatesSection() }
                .formStyle(.grouped)
                .scrollDisabled(true)
                .scrollContentBackground(.hidden)
                .fixedSize(horizontal: false, vertical: true)
        }
        .padding(.top, 28)
        .frame(width: formWidth)
    }
}
