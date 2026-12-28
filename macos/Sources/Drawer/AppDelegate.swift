import AppKit
import Combine

/// Drawer: one menu bar app that runs Cropmark (screenshots), Clipmark (clipboard history),
/// Typemark (snippets), Tilemark (window layouts) and Screenmark (screen recording), with one menu,
/// one Settings window and one login item. Each tool can be switched off.
@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate, NSMenuItemValidation, NSMenuDelegate {
    private var statusItem: NSStatusItem?
    private let capture = CaptureController()
    /// nil when the history couldn't be opened (`clipmarkProblem` says why).
    private var clipmark: ClipmarkController?
    private var clipmarkProblem: String?
    private let typemark = TypemarkController()
    private let tilemark = TilemarkController()
    private let screenmark = ScreenmarkController()
    private let launcher = LauncherController(use: PanelUse(file: PanelUse.defaultFile, before: Preferences.shared.oldRecentFeatures))
    private let apps = AppList()
    private let files = FileList()
    /// The window a new install starts with, while it's open.
    private var welcome: WelcomeWindowController?
    private let typeSettings = TypemarkSettings.shared
    private let prefs = Preferences.shared
    private let clipSettings = ClipmarkSettings.shared
    private var commandItems: [CommandID: NSMenuItem] = [:]
    /// "Permissions Needed…" and the line under it, hidden while nothing is missing.
    private var permissionItems: [NSMenuItem] = []
    /// "Update to 1.3.0…" and the line under it, hidden until a check finds one.
    private var updateItems: [NSMenuItem] = []
    private var subscriptions: Set<AnyCancellable> = []

    /// Delayed captures (menu only): title, mode, seconds.
    private let delayed: [(String, CaptureController.Mode, Int)] = [
        ("Area in 3 Seconds", .area, 3),
        ("Area in 10 Seconds", .area, 10),
        ("Full Screen in 3 Seconds", .fullScreen, 3),
        ("Full Screen in 10 Seconds", .fullScreen, 10),
    ]

    func applicationDidFinishLaunching(_ notification: Notification) {
        guard takeOverAsOnlyCopy() else { return }
        Welcome.beginIfNew(prefs) // before anything is saved, which would make this an old install

        // Not visible for a menu bar app, but it gives windows their ⌘Z / ⌘C / ⌘S / ⌘W / ⌘,
        // shortcuts and text-field editing commands.
        NSApp.mainMenu = MainMenu.make()

        NSApp.appearance = prefs.appearance.nsAppearance
        prefs.$appearance.dropFirst()
            .sink { choice in MainActor.assumeIsolated { NSApp.appearance = choice.nsAppearance } }
            .store(in: &subscriptions)

        do {
            clipmark = try ClipmarkController.open()
        } catch {
            clipmarkProblem = error.localizedDescription
        }
        SettingsWindowController.clipmark = clipmark
        SettingsWindowController.typemark = typemark
        SettingsWindowController.sync = SyncController.live(typemark: typemark, clipmark: clipmark)
        startWatching()
        clipmark?.canSaveSnippet = prefs.typemarkEnabled
        clipmark?.onSaveSnippet = { [weak self] text in self?.typemark.newSnippet(from: text) }
        SplitRowsBridge.collections = { [weak self] in
            guard let self, self.prefs.clipmarkEnabled, let clipmark = self.clipmark else { return nil }
            return clipmark.collections()
        }
        SplitRowsBridge.deliver = { [weak self] batch in self?.handOverRows(batch) }
        clipmark?.onEditImage = { [weak self] id, image, scale in
            guard let self, let clipmark = self.clipmark else { return }
            guard self.prefs.cropmarkEnabled else {
                Toast.show("Cropmark is off", detail: "Turn it on in Drawer's Settings › General to edit images.", symbol: "info.circle.fill", duration: 3)
                return
            }
            Self.editClip(id, image: image, scale: scale, from: clipmark, in: self.capture)
        }

        // Its menu says Stop and Pause while it records.
        screenmark.onChange = { [weak self] in self?.toolsChanged() }
        if prefs.screenmarkEnabled { screenmark.rescue() }

        launcher.entries = { [weak self] in self?.features() ?? [] }
        launcher.isRecording = { [weak self] in self?.screenmark.isRecording ?? false }
        launcher.start = { [weak self] in self?.start($0) }
        launcher.clipmark = { [weak self] in self?.prefs.clipmarkEnabled == true ? self?.clipmark : nil }
        launcher.typemark = { [weak self] in self?.prefs.typemarkEnabled == true ? self?.typemark : nil }
        launcher.onOpen = { [weak self] in self?.typemark.isPanelOpen = $0 }
        launcher.apps = apps
        apps.refresh()
        launcher.files = files
        if prefs.panelFiles { files.refresh() }
        SettingsWindowController.panelUse = launcher.use

        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
        item.button?.image = Brand.menuBarImage()
        statusItem = item
        rebuildMenu()

        // @Published emits before the value changes, so sinks use the emitted values.
        prefs.$shortcuts.dropFirst()
            .sink { [weak self] shortcuts in
                MainActor.assumeIsolated { self?.registerShortcuts(shortcuts, paused: false) }
            }
            .store(in: &subscriptions)
        prefs.$isRecordingShortcut.dropFirst()
            .sink { [weak self] recording in
                MainActor.assumeIsolated {
                    guard let self else { return }
                    self.registerShortcuts(self.prefs.shortcuts, paused: recording)
                }
            }
            .store(in: &subscriptions)
        prefs.$cropmarkEnabled.dropFirst()
            .sink { [weak self] _ in MainActor.assumeIsolated { self?.toolsChanged() } }
            .store(in: &subscriptions)
        prefs.$clipmarkEnabled.dropFirst()
            .sink { [weak self] on in
                MainActor.assumeIsolated {
                    guard let self else { return }
                    self.clipmark?.setEnabled(on && !self.isWelcoming)
                    self.toolsChanged()
                }
            }
            .store(in: &subscriptions)
        prefs.$typemarkEnabled.dropFirst()
            .sink { [weak self] on in
                MainActor.assumeIsolated {
                    guard let self else { return }
                    self.typemark.setEnabled(on && !self.isWelcoming, ask: true)
                    self.clipmark?.canSaveSnippet = on
                    self.toolsChanged()
                }
            }
            .store(in: &subscriptions)
        prefs.$tilemarkEnabled.dropFirst()
            .sink { [weak self] on in
                MainActor.assumeIsolated {
                    guard let self else { return }
                    if on, !self.isWelcoming, !AXIsProcessTrusted() { TilemarkController.askForPermission() }
                    self.toolsChanged()
                }
            }
            .store(in: &subscriptions)
        prefs.$screenmarkEnabled.dropFirst()
            .sink { [weak self] on in
                MainActor.assumeIsolated {
                    self?.screenmark.setEnabled(on)
                    self?.toolsChanged()
                }
            }
            .store(in: &subscriptions)
        clipSettings.$textActions.dropFirst()
            .sink { [weak self] _ in MainActor.assumeIsolated { self?.toolsChanged() } }
            .store(in: &subscriptions)
        // Clipmark's settings take effect at once (a smaller limit prunes, the capture setting applies).
        clipSettings.objectWillChange
            .sink { [weak self] _ in
                Task { @MainActor in self?.clipmark?.applySettings() }
            }
            .store(in: &subscriptions)

        Updater.shared.start()
        if isWelcoming { showWelcome() }
    }

    // MARK: - The welcome window

    /// A new install that isn't set up yet. Nothing copied or typed is watched until it is, and
    /// switching a tool on asks for no permission: the window has a step for those.
    private var isWelcoming: Bool { prefs.welcome != nil }

    /// Clipmark and Typemark, as their switches say. Start them only through here and the switches' sinks.
    private func startWatching() {
        clipmark?.setEnabled(prefs.clipmarkEnabled && !isWelcoming)
        typemark.setEnabled(prefs.typemarkEnabled && !isWelcoming)
    }

    private func showWelcome() {
        guard let step = prefs.welcome else { return }
        if welcome == nil {
            let window = WelcomeWindowController(step: step)
            window.model.onFinish = { [weak self] in
                self?.startWatching()
                Task { @MainActor in self?.welcome = nil } // once it has closed
            }
            welcome = window
        }
        welcome?.show()
    }

    /// The menu and shortcuts again, after a tool was switched on or off or a recording started or
    /// ended. (Runs after the
    /// change: `@Published` emits before it.)
    private func toolsChanged() {
        Task { @MainActor in
            rebuildMenu()
        }
    }

    /// Only one Drawer runs. The app before it became Drawer (Cropmark.app, the same bundle ID)
    /// is asked to quit, so Drawer gets the shortcuts; another Drawer is brought forward and
    /// this one quits. Returns false if this one is quitting.
    private func takeOverAsOnlyCopy() -> Bool {
        guard let bundleID = Bundle.main.bundleIdentifier else { return true } // the unbundled harness
        let mine = ProcessInfo.processInfo.processIdentifier
        for other in NSRunningApplication.runningApplications(withBundleIdentifier: bundleID) where other.processIdentifier != mine {
            if other.executableURL?.lastPathComponent == "Cropmark" {
                other.terminate()
                // Wait a moment for it to let go of its shortcuts.
                let deadline = Date().addingTimeInterval(3)
                while !other.isTerminated, Date() < deadline {
                    RunLoop.current.run(until: Date().addingTimeInterval(0.05))
                }
            } else {
                other.activate()
                NSApp.terminate(nil)
                return false
            }
        }
        return true
    }

    private func run(_ id: CommandID, fromMenu: Bool) {
        // The panel, and the tools that haven't started, come after the welcome window.
        if isWelcoming, [nil, .clipmark, .typemark].contains(id.tool) { return showWelcome() }
        let delay: TimeInterval = fromMenu ? 0.2 : 0 // let the menu fade before grabbing the screen
        switch id {
        case .area: capture.start(.area, delay: delay)
        case .fullScreen: capture.start(.fullScreen, delay: delay)
        case .text: capture.start(.text, delay: delay)
        case .scrolling: capture.start(.scrolling, delay: delay)
        case .fullPage: capture.start(.fullPage, delay: delay)
        case .lastArea: capture.start(.lastArea, delay: delay)
        case .clipboardHistory: showClipboardHistory()
        case .searchSnippets: typemark.toggleSearch()
        case .pauseSnippets: typeSettings.paused.toggle()
        case .recordArea: screenmark.startOrStop(fullScreen: false, delay: delay)
        case .recordScreen: screenmark.startOrStop(fullScreen: true)
        case .pauseRecording: screenmark.togglePause()
        case .textActions: clipmark?.textActions.start(nil)
        case .openDrawer: fromMenu ? launcher.open() : launcher.toggle()
        default:
            if let tile = id.tile { tilemark.run(tile) } else if let action = id.textAction { clipmark?.textActions.start(action) }
        }
    }

    /// What Drawer's panel offers now.
    private func features() -> [Launcher.Entry] {
        Launcher.entries(tools: Set(DrawerTool.allCases.filter(prefs.isEnabled)), textActions: clipSettings.textActions,
                         shortcuts: prefs.shortcuts.filter { !prefs.unavailableShortcuts.contains($0.key) },
                         recording: screenmark.isRecording ? screenmark.isPaused : nil)
    }

    /// Something was chosen in Drawer's panel.
    private func start(_ feature: Feature) {
        switch feature {
        case .command(let id): run(id, fromMenu: false)
        case .editSnippets: typemark.showSnippets()
        // It may have ended by itself while the panel was open: don't start another.
        case .stopRecording: if screenmark.isRecording { screenmark.startOrStop(fullScreen: false) }
        case .editRecording: screenmark.chooseFile()
        case .compressVideo: screenmark.chooseToCompress()
        case .recordingsFolder: screenmark.openFolder()
        case .settings: openSettings()
        }
    }

    /// Rows Cropmark split from a table go to Clipmark as a collection (or onto the end of the
    /// one chosen), or into its history when Settings › Cropmark › Split Rows says not to make
    /// one. A toast says where to find them.
    private func handOverRows(_ batch: RowBatch) {
        Self.handOverRows(batch, to: prefs.clipmarkEnabled ? clipmark : nil,
                          shortcut: prefs.shortcuts[.clipboardHistory]?.display)
    }

    static func handOverRows(_ batch: RowBatch, to clipmark: ClipmarkController?, shortcut: String?) {
        guard let clipmark else {
            Toast.show("Clipmark is off", detail: "Turn it on in Drawer's Settings › General to keep table rows.", symbol: "info.circle.fill", duration: 3)
            return
        }
        let open = shortcut ?? "the menu bar"
        let plural = { (n: Int) in n == 1 ? "" : "s" }
        let sent = batch.rows.count
        let into = batch.into.flatMap { id in clipmark.collections().first { $0.id == id } }
        do {
            if !batch.collection {
                let n = try clipmark.addRowsToHistory(batch.rows)
                Toast.show("Sent \(n) row\(plural(n)) to Clipmark",
                           detail: "They're at the top of the history (\(open))",
                           symbol: "list.bullet.rectangle", duration: 4)
            } else if let into {
                let total = try clipmark.appendToCollection(into.id, rows: batch.rows)
                Toast.show("Added \(sent) row\(plural(sent)) to “\(into.name)”",
                           detail: "It has \(total) row\(plural(total)) now · open the history (\(open))",
                           symbol: "list.bullet.rectangle", duration: 4)
            } else {
                let n = try clipmark.addCollection(name: batch.name, rows: batch.rows)
                Toast.show("Sent \(n) row\(plural(n)) to Clipmark",
                           detail: "Open the history (\(open)) and choose “\(batch.name)”",
                           symbol: "list.bullet.rectangle", duration: 4)
            }
        } catch {
            Toast.show("Couldn't keep the rows", detail: error.localizedDescription, symbol: "exclamationmark.triangle.fill", duration: 4)
        }
    }

    /// Clipmark's Edit on an image opens it in Cropmark's editor, whose Update Clip puts the
    /// finished picture back in the clip.
    static func editClip(_ id: Int64, image: CGImage, scale: CGFloat, from clipmark: ClipmarkController, in capture: CaptureController) {
        capture.openEditor(image: image, scale: scale, clip: .init(id: id) { [weak clipmark] edited in
            guard let clipmark else { return false }
            do {
                try clipmark.replaceImage(id, with: edited, scale: scale)
                Toast.show("Updated the clip", detail: "The edited picture is in Clipmark", duration: 3)
                return true
            } catch {
                Toast.show("Couldn't update the clip", detail: error.localizedDescription, symbol: "exclamationmark.triangle.fill", duration: 4)
                return false
            }
        })
    }

    private func showClipboardHistory() {
        guard let clipmark else {
            Toast.show("The clipboard history can't open", detail: clipmarkProblem, symbol: "exclamationmark.triangle.fill", duration: 4)
            return
        }
        clipmark.togglePopup()
    }

    /// (Re)registers global shortcuts and shows them in the menu. A tool that's off has none.
    private func registerShortcuts(_ shortcuts: [CommandID: Shortcut], paused: Bool) {
        HotKeyCenter.shared.unregisterAll()
        var unavailable: Set<CommandID> = []
        defer { if !paused { prefs.unavailableShortcuts = unavailable } }
        for id in CommandID.allCases {
            let item = commandItems[id]
            guard !paused, prefs.isEnabled(id), let shortcut = shortcuts[id] else {
                item?.keyEquivalent = ""
                continue
            }
            let ok = HotKeyCenter.shared.register(keyCode: shortcut.keyCode, modifiers: shortcut.carbonModifiers) { [weak self] in
                self?.run(id, fromMenu: false)
            }
            if !ok { unavailable.insert(id) }
            item?.keyEquivalent = ok ? shortcut.key : ""
            item?.keyEquivalentModifierMask = shortcut.menuModifiers
        }
    }

    private func rebuildMenu() {
        statusItem?.menu = makeMenu()
        registerShortcuts(prefs.shortcuts, paused: prefs.isRecordingShortcut)
    }

    /// A submenu for each tool that's on, then Drawer's own items.
    private func makeMenu(_ tools: [DrawerTool]? = nil) -> NSMenu {
        let menu = NSMenu()
        menu.delegate = self
        let permissions = item("Permissions Needed…", #selector(openPermissions), symbol: "exclamationmark.triangle.fill")
        permissionItems = [permissions, .separator()]
        permissionItems.forEach(menu.addItem)
        let update = item("", #selector(checkForUpdates), symbol: "arrow.down.circle.fill")
        updateItems = [update, .separator()]
        updateItems.forEach(menu.addItem)
        menuNeedsUpdate(menu)
        commandItems = [:]

        let open = item("Open Drawer", #selector(runCommand(_:)), symbol: "square.grid.2x2")
        open.representedObject = CommandID.openDrawer.rawValue
        commandItems[.openDrawer] = open
        menu.addItem(open)
        menu.addItem(.separator())

        let tools = tools ?? DrawerTool.allCases.filter(prefs.isEnabled)
        for tool in tools {
            let toolItem = NSMenuItem(title: tool.title, action: nil, keyEquivalent: "")
            toolItem.image = NSImage(systemSymbolName: tool.symbol, accessibilityDescription: nil)
            toolItem.submenu = makeMenu(for: tool)
            menu.addItem(toolItem)
        }
        if !tools.isEmpty { menu.addItem(.separator()) }

        menu.addItem(item("Settings…", #selector(openSettings), key: ",", symbol: "gearshape"))
        if Updater.shared.isOn || Updater.isConfigured {
            menu.addItem(item("Check for Updates…", #selector(checkForUpdates), symbol: "arrow.triangle.2.circlepath"))
        }
        menu.addItem(item("About Drawer", #selector(openAbout), symbol: "info.circle"))
        let quit = NSMenuItem(title: "Quit Drawer", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        quit.image = NSImage(systemSymbolName: "power", accessibilityDescription: nil)
        menu.addItem(quit)
        return menu
    }

    /// One tool's items. Its commands go in `commandItems`, for their shortcuts.
    private func makeMenu(for tool: DrawerTool) -> NSMenu {
        let menu = NSMenu()
        func addCommand(_ id: CommandID, title: String? = nil) {
            let item = NSMenuItem(title: title ?? id.title, action: #selector(runCommand(_:)), keyEquivalent: "")
            item.target = self
            item.representedObject = id.rawValue
            menu.addItem(item)
            commandItems[id] = item
        }

        switch tool {
        case .cropmark:
            for id in CommandID.captures { addCommand(id) }
            let delayMenu = NSMenu()
            for (index, entry) in delayed.enumerated() {
                let item = NSMenuItem(title: entry.0, action: #selector(runDelayed(_:)), keyEquivalent: "")
                item.target = self
                item.tag = index
                delayMenu.addItem(item)
            }
            let delayItem = NSMenuItem(title: "Delayed Capture", action: nil, keyEquivalent: "")
            delayItem.submenu = delayMenu
            menu.addItem(delayItem)
            menu.addItem(.separator())
            menu.addItem(item("Close All Pins", #selector(closeAllPins)))
        case .clipmark:
            addCommand(.clipboardHistory)
            if clipSettings.textActions { addCommand(.textActions, title: "Text Actions…") }
            menu.addItem(item("Pause Clipboard History", #selector(togglePause)))
            menu.addItem(item("Clear Clipboard History…", #selector(clearHistory)))
        case .typemark:
            addCommand(.searchSnippets, title: "Search Snippets…")
            menu.addItem(item("Edit Snippets…", #selector(editSnippets)))
            addCommand(.pauseSnippets)
        case .screenmark:
            if screenmark.isRecording {
                addCommand(.recordArea, title: "Stop Recording")
                addCommand(.pauseRecording, title: screenmark.isPaused ? "Resume Recording" : "Pause Recording")
            } else {
                addCommand(.recordArea, title: "Record Area or Window…")
                addCommand(.recordScreen, title: "Record Full Screen…")
            }
            menu.addItem(.separator())
            menu.addItem(item("Edit a Recording…", #selector(editRecording)))
            menu.addItem(item("Compress a Video…", #selector(compressVideo)))
            menu.addItem(item("Open Recordings Folder", #selector(openRecordings)))
        case .tilemark:
            for group in TileAction.groups {
                if menu.numberOfItems > 0 { menu.addItem(.separator()) }
                for tile in group {
                    guard let id = CommandID(rawValue: tile.rawValue) else { continue }
                    addCommand(id)
                    commandItems[id]?.image = TileIcon.image(tile)
                }
            }
        }
        return menu
    }

    /// For the harness: the menu as text, with these tools on.
    func menuOutline(_ tools: [DrawerTool]) -> String {
        func lines(_ menu: NSMenu, _ indent: String) -> [String] {
            menu.items.filter { !$0.isHidden }.flatMap { item in
                [indent + (item.isSeparatorItem ? "—" : item.title) + (item.image == nil ? "" : "  [icon]")] + (item.submenu.map { lines($0, indent + "    ") } ?? [])
            }
        }
        return lines(makeMenu(tools), "").joined(separator: "\n")
    }

    /// Each time the menu opens: a permission can be given or taken away at any time.
    func menuNeedsUpdate(_ menu: NSMenu) {
        let missing = Permission.anyMissing
        for item in permissionItems { item.isHidden = !missing }
        let version = Updater.shared.available
        updateItems.first?.title = "Update to \(version ?? "")…"
        for item in updateItems { item.isHidden = version == nil }
    }

    @objc private func checkForUpdates() {
        Updater.shared.check()
    }

    @objc private func openPermissions() {
        SettingsWindowController.shared.show(.general)
    }

    private func item(_ title: String, _ action: Selector, key: String = "", symbol: String? = nil) -> NSMenuItem {
        let item = NSMenuItem(title: title, action: action, keyEquivalent: key)
        item.target = self
        item.image = symbol.flatMap { NSImage(systemSymbolName: $0, accessibilityDescription: nil) }
        return item
    }

    @objc private func runCommand(_ sender: NSMenuItem) {
        guard let raw = sender.representedObject as? String, let id = CommandID(rawValue: raw) else { return }
        run(id, fromMenu: true)
    }

    @objc private func runDelayed(_ sender: NSMenuItem) {
        let entry = delayed[sender.tag]
        capture.start(entry.1, delay: 0.2, countdown: entry.2)
    }

    @objc private func closeAllPins() {
        capture.closeAllPins()
    }

    @objc private func togglePause() {
        clipSettings.paused.toggle()
    }

    @objc private func clearHistory() {
        guard let clipmark else { return }
        NSApp.comeForward()
        let alert = NSAlert()
        alert.messageText = "Clear the clipboard history?"
        alert.informativeText = "This deletes \(clipmark.store.unpinnedCount) clips. Pinned clips and table rows from Cropmark are kept."
        alert.addButton(withTitle: "Clear")
        alert.addButton(withTitle: "Cancel")
        if alert.runModal() == .alertFirstButtonReturn { clipmark.clearHistory() }
    }

    @objc private func editSnippets() {
        typemark.showSnippets()
    }

    @objc private func editRecording() {
        screenmark.chooseFile()
    }

    @objc private func compressVideo() {
        screenmark.chooseToCompress()
    }

    @objc private func openRecordings() {
        screenmark.openFolder()
    }

    /// A recording that's running is saved first, and half a compressed video is removed.
    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        guard screenmark.isBusy else { return .terminateNow }
        Task {
            await screenmark.finish()
            sender.reply(toApplicationShouldTerminate: true)
        }
        return .terminateLater
    }

    func applicationWillTerminate(_ notification: Notification) {
        typemark.finish()
        SettingsWindowController.sync.finish()
        clipmark?.textActions.stop()
        // As late as possible, and only for an update: the file lasts until the new version opens.
        if Updater.shared.isRelaunching { clipmark?.store.handOverKey() }
    }

    @objc func openSettings() {
        SettingsWindowController.shared.show(.general)
    }

    @objc func openAbout() {
        SettingsWindowController.shared.show(.about)
    }

    /// Links that start captures, for Logi Options+, Raycast, Shortcuts or Terminal:
    ///   cropmark://area   cropmark://fullscreen   cropmark://text
    ///   cropmark://scrolling   cropmark://fullpage   cropmark://lastarea   cropmark://settings
    /// (Hyphens and capitals are ignored, so cropmark://last-area works too.)
    func application(_ application: NSApplication, open urls: [URL]) {
        for url in urls where url.scheme?.lowercased() == "cropmark" {
            let action = (url.host ?? url.path).lowercased()
                .replacingOccurrences(of: "-", with: "")
                .trimmingCharacters(in: CharacterSet(charactersIn: "/"))
            if action == "settings" {
                SettingsWindowController.shared.show(.cropmark)
            } else if let id = CommandID.captures.first(where: { $0.rawValue.lowercased() == action }) {
                if prefs.cropmarkEnabled {
                    run(id, fromMenu: false)
                } else {
                    Toast.show("Cropmark is switched off", detail: "Turn it on in Drawer's Settings › General.", symbol: "power")
                }
            } else {
                Toast.show("Unknown Cropmark link", detail: url.absoluteString, symbol: "questionmark.circle")
            }
        }
    }

    /// Clicking the Dock icon brings open editors forward. Opening Drawer again when it has no
    /// window (from Finder, Spotlight or Launchpad) shows its panel.
    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        if isWelcoming {
            showWelcome()
            return false
        }
        if LauncherController.hasWindows { return true }
        launcher.open()
        return false
    }

    func validateMenuItem(_ menuItem: NSMenuItem) -> Bool {
        switch menuItem.action {
        case #selector(closeAllPins): return capture.hasPins
        case #selector(togglePause):
            menuItem.state = clipSettings.paused ? .on : .off
            return clipmark != nil
        case #selector(clearHistory): return clipmark != nil
        case #selector(checkForUpdates): return Updater.shared.canCheck
        case #selector(runCommand(_:)) where menuItem.representedObject as? String == CommandID.pauseSnippets.rawValue:
            menuItem.state = typeSettings.paused ? .on : .off
            return true
        default: return true
        }
    }
}

/// The app's menu bar. It shows while Drawer is in the Dock (an editor or Settings is open);
/// its shortcuts work in Drawer's windows either way.
enum MainMenu {
    @MainActor
    static func make() -> NSMenu {
        let main = NSMenu()

        let app = NSMenu(title: "Drawer")
        app.addItem(NSMenuItem(title: "About Drawer", action: #selector(AppDelegate.openAbout), keyEquivalent: ""))
        app.addItem(.separator())
        app.addItem(NSMenuItem(title: "Settings…", action: #selector(AppDelegate.openSettings), keyEquivalent: ","))
        app.addItem(.separator())
        app.addItem(NSMenuItem(title: "Hide Drawer", action: #selector(NSApplication.hide(_:)), keyEquivalent: "h"))
        let hideOthers = NSMenuItem(title: "Hide Others", action: #selector(NSApplication.hideOtherApplications(_:)), keyEquivalent: "h")
        hideOthers.keyEquivalentModifierMask = [.command, .option]
        app.addItem(hideOthers)
        app.addItem(NSMenuItem(title: "Show All", action: #selector(NSApplication.unhideAllApplications(_:)), keyEquivalent: ""))
        app.addItem(.separator())
        app.addItem(NSMenuItem(title: "Quit Drawer", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q"))
        main.addItem(submenu: app, title: "Drawer")

        let file = NSMenu(title: "File")
        file.addItem(NSMenuItem(title: "Save…", action: #selector(EditorWindowController.saveDocument(_:)), keyEquivalent: "s"))
        file.addItem(NSMenuItem(title: "Close", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w"))
        main.addItem(submenu: file, title: "File")

        let edit = NSMenu(title: "Edit")
        edit.addItem(NSMenuItem(title: "Undo", action: Selector(("undo:")), keyEquivalent: "z"))
        let redo = NSMenuItem(title: "Redo", action: Selector(("redo:")), keyEquivalent: "z")
        redo.keyEquivalentModifierMask = [.command, .shift]
        edit.addItem(redo)
        edit.addItem(.separator())
        edit.addItem(NSMenuItem(title: "Cut", action: #selector(NSText.cut(_:)), keyEquivalent: "x"))
        edit.addItem(NSMenuItem(title: "Copy", action: #selector(NSText.copy(_:)), keyEquivalent: "c"))
        edit.addItem(NSMenuItem(title: "Paste", action: #selector(NSText.paste(_:)), keyEquivalent: "v"))
        edit.addItem(NSMenuItem(title: "Select All", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a"))
        main.addItem(submenu: edit, title: "Edit")

        let view = NSMenu(title: "View")
        view.addItem(NSMenuItem(title: "Zoom In", action: #selector(EditorCanvasView.zoomIn(_:)), keyEquivalent: "+"))
        // ⌘= is the same key as ⌘+ without Shift; accept both.
        let zoomInAlt = NSMenuItem(title: "Zoom In", action: #selector(EditorCanvasView.zoomIn(_:)), keyEquivalent: "=")
        zoomInAlt.isHidden = true
        zoomInAlt.allowsKeyEquivalentWhenHidden = true
        view.addItem(zoomInAlt)
        view.addItem(NSMenuItem(title: "Zoom Out", action: #selector(EditorCanvasView.zoomOut(_:)), keyEquivalent: "-"))
        view.addItem(NSMenuItem(title: "Actual Size", action: #selector(EditorCanvasView.zoomToActualSize(_:)), keyEquivalent: "0"))
        view.addItem(NSMenuItem(title: "Zoom to Fit", action: #selector(EditorCanvasView.zoomToFit(_:)), keyEquivalent: "9"))
        main.addItem(submenu: view, title: "View")

        let window = NSMenu(title: "Window")
        window.addItem(NSMenuItem(title: "Minimize", action: #selector(NSWindow.performMiniaturize(_:)), keyEquivalent: "m"))
        window.addItem(NSMenuItem(title: "Zoom", action: #selector(NSWindow.performZoom(_:)), keyEquivalent: ""))
        window.addItem(.separator())
        window.addItem(NSMenuItem(title: "Bring All to Front", action: #selector(NSApplication.arrangeInFront(_:)), keyEquivalent: ""))
        main.addItem(submenu: window, title: "Window")
        NSApp.windowsMenu = window

        return main
    }
}

private extension NSMenu {
    func addItem(submenu: NSMenu, title: String) {
        let item = NSMenuItem(title: title, action: nil, keyEquivalent: "")
        item.submenu = submenu
        addItem(item)
    }
}
