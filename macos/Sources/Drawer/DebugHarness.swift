import AppKit
import Carbon.HIToolbox
import CryptoKit
import ImageIO

/// Development aid: opens one piece of the UI on a given image or sample data, with no menu
/// bar icon or shortcuts, so it can be checked without pressing keys.
///
///   Drawer --debug-editor  image.png [--for-clip] [--width 500] [--quit-after 6]
///                                          (--for-clip: editing a Clipmark image; --width: made too narrow, to see it widen)
///   Drawer --debug-pin     image.png [--quit-after 6]
///   Drawer --debug-overlay image.png [--quit-after 6]
///   Drawer --debug-ocr     image.png          (prints the text and exits)
///   Drawer --debug-render  image.png --out result.png   (draws every annotation type)
///   Drawer --debug-settings 0-9 [--quit-after 6]   (General, Appearance, Cropmark, Clipmark, Typemark, Tilemark, Screenmark, Shortcuts, Sync, About)
///                                          (General also takes --transfer export|import|windows|password: that sheet open, over the samples)
///                                          (About also takes --updates [--update 1.3.0]: its Updates as in a release, with that version waiting)
///                                          (Sync also takes --sync off|waiting|found|on|syncing|again|failed|leaving|versions: that state, over samples)
///   Drawer --debug-welcome welcome|import|tools|permissions|ready [--missing-permissions] [--quit-after 6]   (a step of the window a new
///                                          install starts with, every tool on; import: its sheet over a sample file; welcome --sync waiting|found|on|syncing: after
///                                          choosing to sync; saves no step)
///   Drawer --debug-welcome-checks          (the welcome window: who gets it, its steps, the permissions it asks for; no UI)
///   Drawer --debug-update                  (installs an update with no windows; only in the app scripts/check-updater.sh makes)
///   Drawer --debug-transfer-checks         (Export and Import: the file, its password, merging; no UI)
///   Drawer --debug-sync-checks [cases.json]   (sync: shared/sync-cases.json, random changes, two Macs against a pretend Google; no UI)
///   Any window flag also takes --scroll-down: to the end of a page that scrolls.
///   Any window flag also takes --grab-to out.png: the window (or its sheet) drawn to a file, even with the screen locked.
///   Any window flag also takes --theme system|light|dark and --accent magenta|teal|… (see AccentChoice).
///   Drawer --debug-toast [--quit-after 4]
///   Drawer --debug-capture area|fullscreen|text|scrolling|fullpage [--quit-after 6]   (the real capture flow)
///   Drawer --debug-fullpage tall.png [--frame-height 600] [--per-point 2] [--start 0] [--inverted] [--instant] [--lazy N]
///                                          (full page capture on a simulated page; prints whether the result is identical)
///   Drawer --debug-zeros                   (checks OCR's rule for digits read as letters, and exits)
///   Drawer --debug-popup [--query text] [--filter images] [--edit] [--quit-after 6]   (Clipmark's history over sample clips; --edit: the selected clip being edited)
///   Drawer --debug-read                    (what Clipmark would do with the clipboard as it is; prints no content)
///   Drawer --debug-clipmark-checks         (Clipmark's logic: model, search, store, capture rules)
///   Drawer --debug-action-checks           (text actions: each action, what one comes to, late copies)
///   Drawer --debug-actions [--text "…"] [--from-clipboard|--read-only] [--query json] [--quit-after 6]   (the text actions panel; choosing only prints it)
///   Drawer --debug-space-guide spotlight|free|tried|on [--other Raycast]   (the guide that puts the panel on ⌘Space, in that state: Spotlight has it, it's free, it was pressed, it's in use; --other: that launcher is running; changes nothing)
///   Drawer --debug-launcher-checks [--cases panel-cases.json]   (Drawer's panel: what it offers and finds, sums, its keys)
///   Drawer --debug-launcher [--query rec] [--tool cropmark] [--recording running|paused] [--used] [--snippets] [--clips [--show-in-captures]] [--allow] [--preview] [--real] [--quit-after 6]   (the panel, every tool on, over a few apps every Mac has and made-up files; --used: some were used before; --snippets, --clips: lists samples of those too, --clips hiding it from captures as by default; --allow: macOS hasn't asked about folders yet; --preview: the first file's; --real: this Mac's apps and files; choosing only prints it)
///   Drawer --debug-file-search rea         (how many files the panel finds, where and how fast; prints no names)
///   Drawer --debug-front-check             (only through scripts/check-front.sh. Return on Settings in Drawer's panel, three times: Settings must open in front of the app you're in, with
///                                           the keyboard. Takes the keyboard for 5 s; don't click meanwhile, a click lets any app come forward)
///   Drawer --debug-split-checks            (Split Rows: finding rows, row text, the real OCR on a drawn table)
///   Drawer --debug-split-rows [image.png] [--out folder]   (the rows and text Split Rows finds; no UI)
///   Drawer --debug-split [image.png] [--into] [--quit-after 6]   (the editor in Split Rows, over a sample Clipmark)
///   Drawer --debug-queue [--quit-after 6]  (the paste-in-order panel over a sample collection)
///   Drawer --debug-typemark-checks         (Typemark's logic: matching, variables, formatting, import, the file)
///   Drawer --debug-expand "Today ;date, ok" [--immediately]   (the text as it would read, over the example snippets; types nothing)
///   Drawer --debug-snippets [--select ";reply"|kept] [--quit-after 6]   (the Snippets window over the example snippets)
///   Drawer --debug-form ";reply" [--quit-after 6]   (the fill-in form)
///   Drawer --debug-search [--quit-after 6]   (the snippet search)
///   Drawer --debug-menu [cropmark,tilemark] [--update 1.3.0]   (the menu bar menu as text, with those tools on, or all; opens nothing)
///   Drawer --debug-tilemark-checks         (Tilemark's logic: layouts, cycling, displays, restore; moves nothing)
///   Drawer --debug-tilemark-live           (moves a window of its own, in a second process, through Accessibility)
///   Drawer --debug-screenmark-checks       (Screenmark's logic: time, sound, motion, drawing, files, GIFs; records nothing)
///   Drawer --debug-record-check --out f.mp4 [--seconds 8] [--fps 30] [--full] [--pause-at 3 --pause-for 2 | --pause-at 3 --stop-paused] [--sample-track]   (debug builds only)
///                                          (records a small window that flashes and beeps quietly, and checks the file; the computer's
///                                           sound is in it too, so delete it after. --full: the whole display. --sample-track: a made-up
///                                           pointer beside it, for the editor)
///   Drawer --debug-capture area --with-settings [--out f.png] [--quit-after 5]   (an area capture with Settings open first; --out: the picture it starts from)
///   Drawer --debug-own-windows             (which of Drawer's own windows a capture and a recording show, over windows it opens; no sound; debug builds only)
///   Drawer --debug-record-read f.mp4      (what that check finds in a file, such as an edited one with a plain look)
///   Drawer --debug-screenmark ready|counting|recording|paused|saving|done [--quit-after 6]   (its windows; records nothing, takes no keys)
///   Drawer --debug-screenmark editor --file f.mp4 [--gif] [--play] [--quit-after 6]
///   Drawer --debug-screenmark flow|polish --out folder   (the real thing over the test window, from choosing an area to the panel or the editor)
///   Drawer --debug-screenmark compress --file f.mp4 [--goal …] [--play] [--quit-after 6]   (its window; --play makes the smaller file, next to it)
///   Drawer --debug-compress f.mp4 --out out.mp4 [--goal best|balanced|small|25] [--cancel-after 1]   (what Compress a Video makes, next to what it said it would; a number: at most that many MB)
///   Drawer --debug-export f.mp4 --out out.mp4|out.gif [--background 0-7] [--shape wide|square|tall] [--from S] [--to S] [--side 800] [--fps 15]
///   Drawer --debug-rescue folder           (finishes the recordings in it that were cut off, as at launch)
///
/// Prints each visible window's frame (top-left origin, points) so a screenshot can be cropped to it.
/// Debug runs use the defaults domain "Drawer" (the executable's name), not the app's `local.cropmark`.
@MainActor
enum DebugHarness {
    private static var controller: CaptureController?
    private static var clipmark: ClipmarkController?
    private static var typemark: TypemarkController?
    private static var screenmark: ScreenmarkController?

    static func runIfRequested() -> Bool {
        #if DEBUG
        if UpdaterCheck.runAsNewVersion() { return true } // the app check-updater.sh updates to
        #endif
        let args = CommandLine.arguments
        guard let index = args.firstIndex(where: { $0.hasPrefix("--debug-") }) else { return false }
        let flag = args[index]

        // How shortcuts are named, and whether they clash with macOS's screenshot shortcuts.
        if flag == "--debug-keys" {
            let cmdShift = cmdKey | shiftKey
            for (code, mods) in [(kVK_ANSI_4, cmdShift), (kVK_ANSI_2, controlKey | shiftKey), (kVK_ANSI_S, cmdShift | optionKey),
                                 (kVK_ANSI_4, cmdShift | controlKey), (kVK_ANSI_5, cmdShift), (kVK_F5, controlKey)] {
                let s = Shortcut(keyCode: code, carbonModifiers: mods)
                print("\(s.display)  menu key '\(s.key)'  clashes with macOS: \(s.clashingSystemScreenshotShortcut ?? "no")")
            }
            exit(0)
        }

        // --theme light|dark and --accent teal work with every window flag. Debug runs use the
        // "Drawer" defaults domain, so these don't touch the app's settings.
        if let theme = argument("--theme").flatMap(AppearanceChoice.init(rawValue:)) { Preferences.shared.appearance = theme }
        if let accent = argument("--accent").flatMap(AccentChoice.init(rawValue:)) { Preferences.shared.accent = accent }
        NSApplication.shared.appearance = Preferences.shared.appearance.nsAppearance

        if flag == "--debug-clipmark-checks" {
            exit(ClipmarkChecks.run() ? 0 : 1)
        }
        if flag == "--debug-transfer-checks" {
            exit(TransferChecks.run() ? 0 : 1)
        }
        if flag == "--debug-sync-checks" {
            exit(SyncChecks.run(cases: argument(flag)) ? 0 : 1)
        }
        if flag == "--debug-split-checks" {
            exit(SplitChecks.run() ? 0 : 1)
        }

        if flag == "--debug-typemark-checks" {
            exit(TypemarkChecks.run() ? 0 : 1)
        }
        #if DEBUG
        if flag == "--debug-update" {
            UpdaterCheck.run()
            return true
        }
        #endif
        if flag == "--debug-menu" {
            if let version = argument("--update") { Updater.shared.pretend(available: version) }
            let names = argument(flag).map { $0.split(separator: ",").map(String.init) }
            let tools = names.map { $0.compactMap(DrawerTool.init(rawValue:)) } ?? DrawerTool.allCases
            print(AppDelegate().menuOutline(tools))
            exit(0)
        }
        if ["--debug-screenmark-checks", "--debug-record-check", "--debug-record-pattern", "--debug-record-read", "--debug-own-windows", "--debug-screenmark", "--debug-export", "--debug-compress", "--debug-rescue"].contains(flag) {
            runScreenmark(flag)
            return true
        }
        if flag == "--debug-tilemark-checks" {
            exit(TilemarkChecks.run() ? 0 : 1)
        }
        if flag == "--debug-tilemark-live" || flag == "--debug-tilemark-target" {
            flag == "--debug-tilemark-live" ? TilemarkLiveCheck.run() : TilemarkLiveCheck.showTarget(fixedSize: args.contains("--fixed"))
            return true
        }
        if flag == "--debug-expand" {
            let result = TypemarkController.simulate(argument(flag) ?? "", library: .starter(), expand: args.contains("--immediately") ? .immediately : .afterSeparator) {
                print("EXPAND \($0.abbreviation) deletes \($1.chars), then \($1.separator.map { "types \"\($0)\"" } ?? "nothing")")
            }
            print("TEXT \(result)")
            exit(0)
        }
        // Typemark's windows over the example snippets: nothing is watched, typed or saved.
        if flag == "--debug-action-checks" { exit(TextActionChecks.run() ? 0 : 1) }
        if flag == "--debug-welcome-checks" { exit(WelcomeChecks.run() ? 0 : 1) }
        if flag == "--debug-welcome" {
            let app = NSApplication.shared
            app.setActivationPolicy(.accessory)
            app.mainMenu = MainMenu.make()
            Permission.pretendMissing = args.contains("--missing-permissions")
            SettingsWindowController.clipmark = sampleClipmark()
            SettingsWindowController.typemark = sampleTypemark()
            Updater.shared.pretend(available: nil)
            for tool in DrawerTool.allCases { Preferences.shared.setEnabled(tool, true) }
            let name = argument(flag) ?? "welcome"
            guard let step = name == "import" ? .welcome : WelcomeStep(rawValue: name) else { print("no such step"); exit(1) }
            let state = argument("--sync")
            guard let sync = SyncController.pretend(state ?? "off", .starter()) else { print("--sync doesn't know \(state ?? "")"); exit(1) }
            SettingsWindowController.sync = sync
            let welcome = WelcomeWindowController(step: step, live: false, syncing: state != nil)
            if name == "import" {
                welcome.model.start = .file
                Task { // once there's a window for the sheet
                    try? await Task.sleep(for: .milliseconds(300))
                    welcome.model.file = TransferSection.sampleFile("windows").map { .init(data: $0) }
                }
            }
            welcome.show()
            withExtendedLifetime(welcome) {
                scheduleQuit()
                app.run()
            }
            return true
        }
        if flag == "--debug-front-check" {
            guard Bundle.main.bundleIdentifier != nil else {
                print("Run scripts/check-front.sh: started from a terminal, this passes whatever the code does.")
                exit(1)
            }
            let app = NSApplication.shared
            app.setActivationPolicy(.accessory)
            app.mainMenu = MainMenu.make()
            Task { exit(await openInFront() ? 0 : 1) }
            app.run()
            return true
        }
        if flag == "--debug-launcher-checks" { exit(LauncherChecks.run(cases: argument("--cases")) ? 0 : 1) }
        if flag == "--debug-file-search" {
            let typed = argument(flag) ?? ""
            for (what, look) in [("opened before", { FileSearch.openedBefore() }), ("“\(typed)”", { FileSearch.find(typed) })] {
                let start = Date(), found = look(), took = Int(-start.timeIntervalSinceNow * 1000)
                let places = FileAccess.folders.map { folder in "\(folder.name) \(found.count { $0.path.hasPrefix(folder.path + "/") })" }
                print("\(what): \(found.count) in \(took) ms; \(places.joined(separator: ", ")), elsewhere \(found.count { file in !FileAccess.folders.contains { file.path.hasPrefix($0.path + "/") } })")
            }
            exit(0)
        }
        if flag == "--debug-launcher" {
            let app = NSApplication.shared
            app.setActivationPolicy(.accessory)
            app.mainMenu = MainMenu.make()
            let entries = Launcher.entries(tools: Set(DrawerTool.allCases), textActions: true, shortcuts: Preferences.defaultShortcuts,
                                           recording: argument("--recording").map { $0 == "paused" })
            let apps = args.contains("--real") ? AppList.read() : AppList.samples
            let use = PanelUse(before: args.contains("--used") ? [AppList.samples[3].path, "clipboardHistory", AppList.samples[1].path] : [])
            let samples = args.contains("--real") ? [] : FileAccess.samples()
            let files = LauncherModel.Files(canAllow: args.contains("--allow")) { typed in
                guard !samples.isEmpty else { return await Task.detached { FileSearch.find(typed) }.value }
                let typed = PanelRanking.fold(typed)
                return samples.filter { PanelRanking.Name([$0.name]).match(typed) != nil }
            }
            let clipmark = args.contains("--clips") ? sampleClipmark() : nil, typemark = args.contains("--snippets") ? sampleTypemark() : nil
            let model = LauncherModel(entries: entries, apps: apps, files: files, canSearchClips: clipmark == nil, use: use)
            model.setOpened(samples.isEmpty ? FileSearch.openedBefore() : Array(samples.prefix(1)))
            if let tool = argument("--tool").flatMap(DrawerTool.init(rawValue:)) { model.show(tool) }
            if let query = argument("--query") { model.query = query }
            let launcher = LauncherController()
            launcher.showForTesting(model, clips: clipmark, snippets: typemark)
            if args.contains("--preview") {
                Task {
                    try? await Task.sleep(for: .milliseconds(500))
                    while model.previewed == nil, model.at + 1 < model.shown.count { _ = model.key(kVK_DownArrow, down: true) }
                    model.setPreviewing(true)
                }
            }
            withExtendedLifetime(launcher) {
                scheduleQuit()
                app.run()
            }
            return true
        }
        if flag == "--debug-actions" {
            let app = NSApplication.shared
            app.setActivationPolicy(.accessory)
            app.mainMenu = MainMenu.make()
            let text = argument("--text") ?? "INV-1041\tAcme Ltd\t1,200.00\nINV-1042\tBolt   GmbH\t800.00\nhttps://example.com/pay?id=7&utm_source=mail"
            sampleClipmark().textActions.showForTesting(args.contains("--from-clipboard") ? .clipboard : .selection(editable: !args.contains("--read-only")), text, query: argument("--query"))
            scheduleQuit()
            app.run()
            return true
        }

        if ["--debug-snippets", "--debug-form", "--debug-search"].contains(flag) {
            let app = NSApplication.shared
            app.setActivationPolicy(.accessory)
            app.mainMenu = MainMenu.make()
            let typemark = sampleTypemark()
            switch flag {
            case "--debug-snippets":
                if argument("--select") == "kept" {
                    let id = typemark.model.library.addSnippet(to: nil)
                    typemark.model.library.updateSnippet(id) { $0.text = "🔵 Claim form\nName: {ask:Name}\nDate: {date}\n🔶 Amount:" }
                    typemark.showSnippets(.snippet(id))
                } else {
                    typemark.showSnippets(argument("--select").flatMap { typemark.model.library.snippet(abbreviation: $0) }.map { .snippet($0.id) })
                }
            case "--debug-search":
                typemark.toggleSearch()
            default:
                guard typemark.showFormForTesting(argument(flag) ?? ";reply") else { print("no such snippet, or no blanks in it"); exit(1) }
            }
            scheduleQuit()
            app.run()
            return true
        }

        // Split Rows on an image (or the sample table): an image of its own is optional.
        if flag == "--debug-split-rows" || flag == "--debug-split" {
            let path = index + 1 < args.count && !args[index + 1].hasPrefix("--") ? args[index + 1] : nil
            let image = path.flatMap { CGImageSourceCreateWithURL(URL(fileURLWithPath: $0) as CFURL, nil) }
                .flatMap { CGImageSourceCreateImageAtIndex($0, 0, nil) } ?? SplitChecks.sampleTable()
            if flag == "--debug-split-rows" {
                splitRows(image, out: argument("--out"))
                exit(0)
            }
            let app = NSApplication.shared
            app.setActivationPolicy(.accessory)
            app.mainMenu = MainMenu.make()
            let clipmark = sampleClipmark()
            SplitRowsBridge.collections = { clipmark.collections() }
            SplitRowsBridge.deliver = { batch in
                AppDelegate.handOverRows(batch, to: clipmark, shortcut: "⌃⌥V")
                for (i, row) in batch.rows.enumerated() { print("SENT ROW \(i + 1) \(row.image.width)x\(row.image.height) \"\(row.text)\"") }
                fflush(stdout)
            }
            let controller = CaptureController()
            self.controller = controller
            controller.openEditor(image: image, scale: Double(argument("--scale") ?? "") ?? 1)
            let into = args.contains("--into")
            Task {
                try? await Task.sleep(for: .milliseconds(300))
                for window in NSApp.windows {
                    (window.windowController as? EditorWindowController)?.startSplitForTesting(into: into)
                }
            }
            scheduleQuit()
            app.run()
            return true
        }

        if flag == "--debug-queue" {
            let app = NSApplication.shared
            app.setActivationPolicy(.accessory)
            let clipmark = sampleClipmark()
            if let first = clipmark.store.list(limit: 100).filter({ $0.collection != nil }).min(by: { $0.position < $1.position }) {
                clipmark.showQueueForTesting(from: first.id)
            }
            scheduleQuit()
            app.run()
            return true
        }

        // What Clipmark would do with the clipboard as it is: never changes it, prints no content.
        if flag == "--debug-read" {
            let app = NSWorkspace.shared.frontmostApplication
            let snap = ClipboardIO.read()
            print("TYPES \(NSPasteboard.general.types?.map(\.rawValue) ?? [])")
            switch ClipboardIO.decide(snap, appName: app?.localizedName ?? "", bundleID: app?.bundleIdentifier ?? "", settings: .shared) {
            case .keep(let clip):
                print("KEEP \(clip.kind) \(clip.text.count) characters, image \(clip.width)x\(clip.height), formatted \(clip.html != nil || clip.rtf != nil), from \"\(clip.source)\"")
            case .skip(let reason):
                print("SKIP \(reason)")
            }
            exit(0)
        }

        if flag == "--debug-popup" {
            let app = NSApplication.shared
            app.setActivationPolicy(.accessory)
            app.mainMenu = MainMenu.make()
            let clipmark = sampleClipmark()
            let controller = CaptureController()
            self.controller = controller
            clipmark.onEditImage = { id, image, scale in
                AppDelegate.editClip(id, image: image, scale: scale, from: clipmark, in: controller)
            }
            clipmark.canSaveSnippet = true
            clipmark.onSaveSnippet = { print("SAVE SNIPPET \"\($0)\"") }
            clipmark.showPopupForTesting(at: CGPoint(x: 120, y: 80), query: argument("--query"), filter: argument("--filter"),
                                         edit: args.contains("--edit"))
            scheduleQuit()
            app.run()
            return true
        }

        if flag == "--debug-zeros" {
            let cases: [(String, String)] = [
                ("OxOf7a27...2e34fd", "0x0f7a27...2e34fd"), ("oXo1", "0X01"), ("2O26/12/15", "2026/12/15"),
                ("1O42", "1042"), ("Oxgb0cd8...6ee8a2", "0x9b0cd8...6ee8a2"), ("Oxsgab1c...27046b", "0x59ab1c...27046b"),
                ("Oxlbbc3d.", "0x1bbc3d."), ("0xzI0q…", "0x2109…"), ("47,74O.5O", "47,740.50"),
                ("0x0f7a2749acc200cbc7a41921a6ba5e859138f0c57eab6d18d170d069e02e34fd".replacingOccurrences(of: "0", with: "O"),
                 "0x0f7a2749acc200cbc7a41921a6ba5e859138f0c57eab6d18d170d069e02e34fd"),
            ] + ["OK", "Order", "O", "Ox", "Oxford", "Oxlade", "0xZZ", "A12-O53", "To", "From", "Finalized", "", "·"].map { ($0, $0) }
            var failed = 0
            for (input, expected) in cases {
                let got = TextRecognizer.digitsInNumbers(input)
                if got != expected { failed += 1; print("FAIL \"\(input)\" -> \"\(got)\", expected \"\(expected)\"") }
            }
            print("RESULT: \(failed == 0 ? "all \(cases.count) cases pass" : "\(failed) of \(cases.count) cases fail")")
            exit(failed == 0 ? 0 : 1)
        }

        // Settings window or a sample pop-up, no image needed.
        if ["--debug-settings", "--debug-toast", "--debug-space-guide"].contains(flag) {
            let app = NSApplication.shared
            app.setActivationPolicy(.accessory)
            app.mainMenu = MainMenu.make()
            if flag == "--debug-settings" {
                Permission.pretendMissing = args.contains("--missing-permissions")
                // Over the sample history (in memory), so the Clipmark tab has clips and a collection.
                SettingsWindowController.clipmark = sampleClipmark()
                SettingsWindowController.typemark = sampleTypemark()
                TransferSection.debugSheet = argument("--transfer")
                let state = argument("--sync") ?? "off"
                guard let sync = SyncController.pretend(state, .starter()) else { print("--sync doesn't know \(state)"); exit(1) }
                SettingsWindowController.sync = sync
                SyncSettingsView.debugState = state
                if args.contains("--updates") { Updater.shared.pretend(available: argument("--update")) }
                let tab = SettingsWindowController.Tab(rawValue: Int(argument("--debug-settings") ?? "") ?? 0) ?? .general
                SettingsWindowController.shared.show(tab)
            } else if flag == "--debug-space-guide" {
                guard let mac = pretendSpace(argument(flag) ?? "", launcher: argument("--other")) else { print("no such state"); exit(1) }
                SpaceGuideRow.pretend = mac
                SettingsWindowController.typemark = sampleTypemark() // or its tab is missing, and the others move up
                SettingsWindowController.shared.show(.shortcuts)
            } else {
                Toast.show("Copied text (3 lines)", detail: "Important line of text to highlight and two more",
                           symbol: "text.viewfinder", duration: 10)
            }
            scheduleQuit()
            app.run()
            return true
        }

        // Live capture through the real flow (uses the terminal's Screen Recording permission).
        if flag == "--debug-capture" {
            let app = NSApplication.shared
            app.setActivationPolicy(.accessory)
            app.mainMenu = MainMenu.make()
            let controller = CaptureController()
            self.controller = controller
            if args.contains("--with-settings") {
                // Settings open first, as when someone wants a picture of it.
                SettingsWindowController.clipmark = sampleClipmark()
                SettingsWindowController.typemark = sampleTypemark()
                SettingsWindowController.shared.show(.general)
                Task {
                    try? await Task.sleep(for: .seconds(1))
                    print("SHOWN \(CaptureVisibility.windows)")
                    if let path = argument("--out"), let id = NSScreen.underMouse?.displayID,
                       let shot = await CaptureController.captureAllDisplays()?.first(where: { $0.displayID == id }) {
                        try? ImageExport.pngData(shot.image, scale: 1)?.write(to: URL(fileURLWithPath: path))
                    }
                    controller.start(.area)
                }
                scheduleQuit()
                app.run()
                return true
            }
            switch argument("--debug-capture") {
            case "fullscreen": controller.start(.fullScreen)
            case "text": controller.start(.text)
            case "fullpage": controller.start(.fullPage)
            case "scrolling":
                // Skip the overlay: scroll-capture a 600 × 400 pt area around the pointer.
                if let screen = NSScreen.underMouse, let id = screen.displayID {
                    let m = NSEvent.mouseLocation
                    let local = CGRect(x: m.x - screen.frame.minX - 300, y: screen.frame.maxY - m.y - 200, width: 600, height: 400)
                    controller.startScrolling(displayID: id, rect: local, scale: screen.backingScaleFactor)
                }
            default: controller.start(.area)
            }
            scheduleQuit()
            app.run()
            return true
        }

        guard index + 1 < args.count,
              let source = CGImageSourceCreateWithURL(URL(fileURLWithPath: args[index + 1]) as CFURL, nil),
              let image = CGImageSourceCreateImageAtIndex(source, 0, nil)
        else {
            print("usage: \(flag) <image.png>")
            exit(1)
        }
        let scale: CGFloat = Double(argument("--scale") ?? "") ?? 2

        let app = NSApplication.shared
        app.setActivationPolicy(.accessory)
        app.mainMenu = MainMenu.make()
        let controller = CaptureController()
        self.controller = controller

        switch flag {
        case "--debug-editor":
            // --for-clip: as Clipmark's Edit opens it (Update Clip only says so).
            controller.openEditor(image: image, scale: scale, clip: !args.contains("--for-clip") ? nil : .init(id: 1) { edited in
                print("UPDATED CLIP \(edited.width)x\(edited.height)")
                return true
            })
            if let width = Double(argument("--width") ?? "") {
                Task {
                    try? await Task.sleep(for: .milliseconds(300))
                    for window in NSApp.windows {
                        (window.windowController as? EditorWindowController)?.narrowForTesting(to: width)
                    }
                }
            }
            if let zoom = Double(argument("--zoom") ?? "") {
                Task {
                    try? await Task.sleep(for: .milliseconds(300))
                    for window in NSApp.windows {
                        (window.windowController as? EditorWindowController)?.setZoomForTesting(zoom)
                    }
                }
            }
        case "--debug-pin":
            controller.pin(image: image, scale: scale)
        case "--debug-overlay":
            controller.showOverlayForTesting(image: image)
        case "--debug-render":
            renderSample(on: image, scale: scale, to: argument("--out") ?? "/dev/null")
            exit(0)
        case "--debug-stitch":
            Task {
                await stitchTest(image, frameHeight: Int(argument("--frame-height") ?? "") ?? 600,
                                 steps: (argument("--steps") ?? "40,120,90,250,15,300,0,180").split(separator: ",").compactMap { Int($0) },
                                 out: argument("--out"))
                exit(0)
            }
        case "--debug-fullpage":
            Task {
                await fullPageTest(image)
                exit(0)
            }
        case "--debug-ocr":
            Task {
                let result = await TextRecognizer.recognize(image)
                print("CODES: \(result.codes)")
                print("TEXT:\n\(result.text)")
                exit(0)
            }
        default:
            print("unknown flag \(flag)")
            exit(1)
        }

        scheduleQuit()
        app.run()
        return true
    }

    /// Screenmark's flags. Nothing here uses the microphone, the camera or the keyboard.
    /// The ones that record are only in debug builds: the installed app may record the screen, and
    /// any program could otherwise start it with these and have it do so unseen.
    private static func runScreenmark(_ flag: String) {
        let app = NSApplication.shared
        app.setActivationPolicy(.accessory)
        app.mainMenu = MainMenu.make()
        let file = argument("--file").map { URL(fileURLWithPath: $0) }, out = argument("--out").map { URL(fileURLWithPath: $0) }
        func number(_ name: String) -> Double? { argument(name).flatMap(Double.init) }
        switch flag {
        #if DEBUG
        case "--debug-record-pattern": return RecordingPattern.show()
        #endif
        case "--debug-screenmark-checks": Task { exit(await ScreenmarkChecks.run() ? 0 : 1) }
        #if DEBUG
        case "--debug-record-check":
            guard let out else { print("--out f.mp4 is needed"); exit(1) }
            let pause = number("--pause-at").map { (at: $0, length: number("--pause-for") ?? 2) }
            let args = CommandLine.arguments
            Task {
                let ok = await ScreenmarkLiveCheck.run(out: out, seconds: number("--seconds") ?? 8, fps: Int(number("--fps") ?? 60), pause: pause,
                                                       whole: args.contains("--full"), polish: args.contains("--sample-track"),
                                                       stopPaused: args.contains("--stop-paused"))
                exit(ok ? 0 : 1)
            }
        case "--debug-own-windows":
            Task { exit(await ScreenmarkLiveCheck.ownWindows(folder: FileManager.default.temporaryDirectory) ? 0 : 1) }
        case "--debug-record-read":
            let from = URL(fileURLWithPath: argument(flag) ?? ""), scale = NSScreen.screens[0].backingScaleFactor
            Task {
                do { print(try await ScreenmarkLiveCheck.read(from, corner: .zero, scale: scale)) } catch { print("FAIL \(error)") }
                exit(0)
            }
        #endif
        case "--debug-rescue":
            let folder = URL(fileURLWithPath: argument(flag) ?? ".")
            Task {
                for (part, url) in RecordingFiles.cutOff(in: folder) {
                    do {
                        let made = try await RecordingFiles.rescue(part, to: url)
                        print("RESCUED \(url.lastPathComponent): \(made.seconds) s, \(made.size), \(made.bytes) bytes")
                    } catch { print("NOT RESCUED \(error.localizedDescription)") }
                }
                exit(0)
            }
        case "--debug-export":
            guard let from = argument(flag).map({ URL(fileURLWithPath: $0) }), let out else { print("usage: --debug-export f.mp4 --out out.mp4"); exit(1) }
            Task {
                do {
                    let began = Date(), model = try await RecordingEditorModel(url: from)
                    var look = model.look
                    if let n = number("--background") { look.background = Int(n) }
                    look.shape = ["wide": .wide, "square": .square, "tall": .tall][argument("--shape") ?? ""] ?? .same
                    look.keys = model.track != nil
                    let job = RecordingExport.Job(from: from, start: (number("--from") ?? 0) * 1000, end: number("--to").map { $0 * 1000 } ?? model.length,
                                                  look: look, track: model.track, accent: Brand.accentColor.cgColor)
                    let progress = RecordingExport.Progress()
                    if out.pathExtension == "gif" {
                        let size = RecordingExport.GifSize(side: Int(number("--side") ?? 800), fps: Int(number("--fps") ?? 15))
                        print("ESTIMATE \(try await RecordingExport.estimate(job, size, progress: progress)) bytes")
                        try await RecordingExport.gif(job, size, to: out, progress: progress)
                    } else {
                        try await RecordingExport.video(job, to: out, progress: progress)
                    }
                    let made = try await RecordingFiles.describe(out, edited: true)
                    print("EXPORTED \(made.size) \(made.seconds) s, \(made.bytes) bytes, in \(Date().timeIntervalSince(began)) s")
                    exit(0)
                } catch { print("FAIL \(error)"); exit(1) }
            }
        case "--debug-compress":
            guard let from = argument(flag).map({ URL(fileURLWithPath: $0) }), let out, !FileManager.default.fileExists(atPath: out.path) else {
                print("usage: --debug-compress f.mp4 --out new.mp4"); exit(1)
            }
            Task {
                do {
                    let began = Date(), source = try await VideoCompressor.open(from), progress = RecordingExport.Progress()
                    let plan = try VideoCompressor.plan(source, goal(argument("--goal"))).get()
                    print("PLAN \(plan): about \(plan.bytes(source.seconds)) of \(source.bytes) bytes")
                    if let after = number("--cancel-after") {
                        Task { try? await Task.sleep(for: .seconds(after)); progress.cancel() }
                    }
                    try await VideoCompressor.make(source, plan, to: out, progress: progress)
                    let made = try await RecordingFiles.describe(out)
                    print("COMPRESSED \(made.size) \(made.seconds) s, \(made.bytes) bytes, in \(Date().timeIntervalSince(began)) s")
                    exit(0)
                } catch { print("FAIL \(error)"); exit(1) }
            }
        #if DEBUG
        case "--debug-screenmark" where ["flow", "polish"].contains(argument(flag)):
            guard let out else { print("--out folder is needed"); exit(1) }
            Task { exit(await ScreenmarkLiveCheck.flow(folder: out, polish: argument(flag) == "polish") ? 0 : 1) }
        #endif
        #if !DEBUG
        case "--debug-record-pattern", "--debug-record-check", "--debug-record-read", "--debug-own-windows": print("only in debug builds"); exit(1)
        case "--debug-screenmark" where ["flow", "polish"].contains(argument(flag)): print("only in debug builds"); exit(1)
        #endif
        default:
            // Once it has launched: macOS gives the keyboard to a window that's there before.
            Task {
                try? await Task.sleep(for: .milliseconds(200))
                let screenmark = ScreenmarkController(live: false)
                self.screenmark = screenmark
                let screen = NSScreen.screens[0], stage = argument(flag) ?? "ready"
                if stage == "done" {
                    screenmark.show(ScreenmarkSamples.finished())
                } else if stage == "editor", let file {
                    screenmark.edit(file) { editor in
                        if CommandLine.arguments.contains("--gif") { editor.model.kind = .gif }
                        if CommandLine.arguments.contains("--play") { editor.model.togglePlay() }
                    }
                } else if stage == "compress", let file {
                    screenmark.compress(file) { window in
                        window.model.choose(goal(argument("--goal")))
                        if CommandLine.arguments.contains("--play") { window.model.start() }
                    }
                } else {
                    let stages: [String: RecordingStage] = ["counting": .counting(3), "recording": .recording, "paused": .recording, "saving": .saving]
                    ScreenmarkSettings.shared.camera = CommandLine.arguments.contains("--camera")
                    screenmark.choose(CGRect(x: 200, y: 200, width: 700, height: 400), on: screen)
                    screenmark.pretend(stages[stage] ?? .ready, paused: stage == "paused")
                }
            }
            scheduleQuit()
        }
        app.run()
    }

    /// "best", "balanced", "small", or a number of MB.
    private static func goal(_ name: String?) -> VideoCompressor.Goal {
        if let limit = name.flatMap({ Int($0) }) { return .limit(limit * VideoCompressor.megabyte) }
        return ["best": .best, "small": .small][name ?? ""] ?? .balanced
    }

    /// Whether what Return opens in Drawer's panel gets in front of the app behind it. The keys go to this process only.
    private static func openInFront() async -> Bool {
        let launcher = LauncherController()
        launcher.entries = { Launcher.entries(tools: [], textActions: false, shortcuts: [:], recording: nil).filter { $0.feature == .settings } }
        launcher.start = { _ in SettingsWindowController.shared.show(.general) }
        func openWithReturn(_ launcher: LauncherController, wait: Int) async -> Bool {
            launcher.open()
            try? await Task.sleep(for: .milliseconds(400))
            guard let panel = NSApp.windows.first(where: { $0 is ClipmarkPanel && $0.isVisible }) else { print("the panel didn't open"); return false }
            for type in [NSEvent.EventType.keyDown, .keyUp] {
                if let key = NSEvent.keyEvent(with: type, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: panel.windowNumber,
                                              context: nil, characters: "\r", charactersIgnoringModifiers: "\r", isARepeat: false, keyCode: UInt16(kVK_Return)) { NSApp.postEvent(key, atStart: false) }
            }
            try? await Task.sleep(for: .milliseconds(wait))
            return true
        }
        var good = 0
        for turn in 1...3 {
            guard await openWithReturn(launcher, wait: 700) else { return false }
            let window = SettingsWindowController.shared.window
            let front = NSWorkspace.shared.frontmostApplication?.processIdentifier == ProcessInfo.processInfo.processIdentifier
            let keys = window?.isKeyWindow == true && NSApp.isActive
            print("\(turn): Settings \(window?.isVisible == true ? "opened" : "didn't open"), \(front ? "in front" : "BEHIND the app in front"), \(keys ? "with" : "WITHOUT") the keyboard")
            if front, keys { good += 1 }
            window?.close()
            try? await Task.sleep(for: .milliseconds(500)) // out of the Dock again
        }
        // Another app: started by the panel, then running already but behind.
        if let path = argument("--app"), let id = Bundle(path: path)?.bundleIdentifier {
            let apps = LauncherController(use: PanelUse(before: [path]))
            apps.apps = AppList(only: [PanelApp(path: path, name: "Front Test")])
            for state in ["started", "running already"] {
                if state != "started" {
                    SettingsWindowController.shared.show(.general)
                    try? await Task.sleep(for: .milliseconds(500))
                }
                guard await openWithReturn(apps, wait: 1200) else { return false }
                let front = NSWorkspace.shared.frontmostApplication?.bundleIdentifier == id
                print("an app, \(state): \(front ? "in front" : "BEHIND")")
                if front { good += 1 }
            }
        }
        print("RESULT: \(good == 5 ? "in front every time" : "in front \(good) of 5 times")")
        return good == 5
    }

    private static func scheduleQuit() {
        Task {
            try? await Task.sleep(for: .seconds(1.5))
            if CommandLine.arguments.contains("--scroll-down") { NSApp.windows.first(where: \.isVisible)?.contentView.map(scrollDown) }
            printWindowFrames()
            for toolbar in NSApp.windows.filter(\.isVisible).compactMap(\.toolbar) {
                print("TABS \(toolbar.visibleItems?.count ?? 0) of \(toolbar.items.count) fit")
            }
            if let path = argument("--grab-to") { grab(to: path) }
            if let seconds = Double(argument("--quit-after") ?? "") {
                try? await Task.sleep(for: .seconds(max(seconds - 1.5, 0)))
                exit(0)
            }
        }
    }

    /// The end of the tallest thing that scrolls in `view`.
    private static func scrollDown(_ view: NSView) {
        if let scroll = view as? NSScrollView, let content = scroll.documentView, content.frame.height > scroll.contentSize.height {
            content.scroll(NSPoint(x: 0, y: content.isFlipped ? content.frame.height : 0))
        } else {
            view.subviews.forEach(scrollDown)
        }
    }

    /// Draws the front window (its sheet, if it has one) to a PNG by itself, which works with the
    /// screen locked, when `screencapture` doesn't. Materials come out plain.
    private static func grab(to path: String) {
        guard let window = screenmark?.windowForTesting ?? NSApp.windows.first(where: { $0.isVisible && $0.attachedSheet != nil })?.attachedSheet
                ?? NSApp.windows.first(where: \.isVisible),
              let view = window.contentView, let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return }
        view.cacheDisplay(in: view.bounds, to: rep)
        try? rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: path))
    }

    /// Draws one of every annotation type, and checks the ruler's edge finding on the image.
    private static func renderSample(on image: CGImage, scale: CGFloat, to path: String) {
        let red = NSColor.systemRed, w = 3 * scale, f = 20 * scale
        func a(_ shape: Annotation.Shape, _ color: NSColor = red) -> Annotation {
            Annotation(shape: shape, color: color, lineWidth: w, fontSize: f)
        }
        let notes = [
            a(.highlight(CGRect(x: 30, y: 60, width: 380, height: 50)), .systemYellow),
            a(.arrow(from: CGPoint(x: 60, y: 440), to: CGPoint(x: 300, y: 200))),
            a(.line(from: CGPoint(x: 450, y: 420), to: CGPoint(x: 760, y: 420)), .systemBlue),
            a(.box(CGRect(x: 420, y: 100, width: 140, height: 90))),
            a(.oval(CGRect(x: 600, y: 100, width: 150, height: 90)), .systemGreen),
            a(.pen([CGPoint(x: 450, y: 470), CGPoint(x: 500, y: 440), CGPoint(x: 550, y: 480), CGPoint(x: 600, y: 445)]), .systemPurple),
            a(.step(at: CGPoint(x: 120, y: 300))),
            a(.step(at: CGPoint(x: 200, y: 360))),
            a(.text("Label", at: CGPoint(x: 230, y: 330)), .systemOrange),
            a(.blur(CGRect(x: 410, y: 290, width: 360, height: 50))),
        ]
        let renderer = AnnotationRenderer(cgImage: image)
        let crop = CGRect(x: 0, y: 0, width: image.width, height: image.height)
        guard let out = renderer.export(notes, region: crop), let png = ImageExport.pngData(out, scale: 1) else {
            print("render failed"); return
        }
        try? png.write(to: URL(fileURLWithPath: path))
        if let pixels = PixelBuffer(image) {
            let s = pixels.span(x: 400, y: 20)
            print("SPAN at (400,20): left \(s.left) right \(s.right) top \(s.top) bottom \(s.bottom) -> \(s.right - s.left + 1) x \(s.bottom - s.top + 1) px, color \(pixels.color(x: 400, y: 20).hex)")
        }
        print("rendered \(notes.count) annotations to \(path)")
    }

    /// Simulates scrolling down `image`: cuts frames at the given scroll steps, stitches
    /// them, and compares the result with the matching part of the original.
    private static func stitchTest(_ image: CGImage, frameHeight: Int, steps: [Int], out: String?) async {
        let stitcher = ScrollStitcher()
        var offset = 0
        var offsets = [0] + steps.map { step in offset += step; return offset }
        offsets = offsets.filter { $0 + frameHeight <= image.height }
        for y in offsets {
            guard let frame = image.cropping(to: CGRect(x: 0, y: y, width: image.width, height: frameHeight)) else { continue }
            let outcome = await stitcher.add(SendableImage(cgImage: frame))
            print("frame at y=\(y): \(outcome)")
        }
        guard let result = await stitcher.compose()?.cgImage else { print("compose failed"); return }
        let expectedHeight = (offsets.last ?? 0) + frameHeight
        print("stitched \(result.width) x \(result.height), expected height \(expectedHeight)")
        if let out, let png = ImageExport.pngData(result, scale: 1) { try? png.write(to: URL(fileURLWithPath: out)) }
        guard result.height == expectedHeight,
              let expected = image.cropping(to: CGRect(x: 0, y: 0, width: image.width, height: expectedHeight)),
              let a = PixelBuffer(result), let b = PixelBuffer(expected) else { print("RESULT: height mismatch"); return }
        var mismatched = 0
        for y in 0..<expectedHeight { for x in stride(from: 0, to: image.width, by: 3) where a.color(x: x, y: y) != b.color(x: x, y: y) { mismatched += 1 } }
        print("RESULT: \(mismatched == 0 ? "identical to the original" : "\(mismatched) sampled pixels differ")")
    }

    /// Runs full page capture on a simulated page cut from `image` and compares the result with it.
    private static func fullPageTest(_ image: CGImage) async {
        let view = Int(argument("--frame-height") ?? "") ?? 600
        let lazy = Int(argument("--lazy") ?? "")
        let total = image.height - (lazy ?? 0)
        let page = SimulatedPage(source: image, total: total, view: min(view, total),
                                 perPoint: Double(argument("--per-point") ?? "") ?? 2,
                                 start: Int(argument("--start") ?? "") ?? 0,
                                 inverted: CommandLine.arguments.contains("--inverted"),
                                 instant: CommandLine.arguments.contains("--instant"), lazyRows: lazy)
        let stitcher = ScrollStitcher()
        var steps = 0, lost = 0
        let started = Date()
        await FullPageCapture.run(page: page, stitcher: stitcher, isStopped: { false }, report: { progress in
            switch progress {
            case .rewinding: print("rewinding")
            case .step(let outcome, _):
                steps += 1
                if case .lostTrack = outcome { lost += 1 }
            case .problem(let message): print("problem: \(message)")
            case .finished: print("finished")
            }
        }, wait: { _ in })
        guard let result = await stitcher.compose()?.cgImage else { print("compose failed"); return }
        let expected = page.image
        print("stitched \(result.width) x \(result.height), page \(expected.width) x \(expected.height), \(steps) steps, \(lost) lost, \(page.looks) looks, \(String(format: "%.1f", Date().timeIntervalSince(started))) s")
        if let out = argument("--out"), let png = ImageExport.pngData(result, scale: 1) { try? png.write(to: URL(fileURLWithPath: out)) }
        guard result.height == expected.height, let a = PixelBuffer(result), let b = PixelBuffer(expected) else {
            print("RESULT: height mismatch"); return
        }
        var mismatched = 0
        for y in 0..<expected.height { for x in stride(from: 0, to: expected.width, by: 3) where a.color(x: x, y: y) != b.color(x: x, y: y) { mismatched += 1 } }
        print("RESULT: \(mismatched == 0 ? "identical to the original" : "\(mismatched) sampled pixels differ")")
    }

    /// Sample clips for `--debug-popup`: each kind, a pin, and some from earlier days.
    /// Clipmark over a sample history in memory (never the real one), without watching the
    /// clipboard or pasting.
    private static func sampleClipmark() -> ClipmarkController {
        guard let store = try? ClipStore(inMemoryWith: SymmetricKey(size: .bits256)) else { exit(1) }
        fillSampleHistory(store)
        ClipmarkController.showInCaptures = CommandLine.arguments.contains("--show-in-captures")
        let clipmark = ClipmarkController(store: store, live: false)
        self.clipmark = clipmark
        return clipmark
    }

    /// A Mac for the ⌘Space guide, in one of its states. Nothing real is looked at, listened for or changed.
    private static func pretendSpace(_ state: String, launcher: String?) -> SpaceGuide.Mac? {
        guard ["spotlight", "free", "tried", "on"].contains(state) else { return nil }
        var shortcuts = Preferences.defaultShortcuts
        if state == "on" { shortcuts[.openDrawer] = .commandSpace }
        return SpaceGuide.Mac(holder: { state == "spotlight" ? .spotlight : nil }, launcher: { launcher }, shortcuts: { shortcuts },
                              use: { shortcuts[.openDrawer] = $0; print("USE \($0.display)") },
                              listen: { arrived in
                                  if state == "tried" { Task { arrived() } }
                                  return {}
                              })
    }

    private static func sampleTypemark() -> TypemarkController {
        let typemark = TypemarkController(library: .starter(), live: false)
        typemark.setEnabled(true)
        self.typemark = typemark
        return typemark
    }

    /// What Split Rows finds in `image`: the cuts, the column lines, and each row's text, read
    /// by the real OCR. With `out`, each row's picture too.
    private static func splitRows(_ image: CGImage, out: String?) {
        let model = SplitModel(image: image, plain: image, name: "Rows", collections: [])
        print("SIZE \(image.width)x\(image.height)")
        print("CUTS \(model.cuts)")
        print("COLUMNS \(model.columns)")
        let started = Date()
        let batch = model.job().run(read: TextRecognizer.words(in:))
        for (i, row) in batch.rows.enumerated() {
            print("ROW \(i + 1) \(row.image.width)x\(row.image.height) \"\(row.text)\"")
            if let out, let png = ClipboardIO.pngData(row.image) {
                try? FileManager.default.createDirectory(atPath: out, withIntermediateDirectories: true)
                try? png.write(to: URL(fileURLWithPath: out).appendingPathComponent(String(format: "row-%03d.png", i + 1)))
            }
        }
        print(String(format: "READ IN %.2f s", Date().timeIntervalSince(started)))
    }

    private static func fillSampleHistory(_ store: ClipStore) {
        let day: Int64 = 86_400_000, now = nowMs()
        func add(_ clip: NewClip, ago: Int64, pinned: Bool = false) {
            guard let id = try? store.add(clip).id else { return }
            store.setUsedForTesting(id, now - ago)
            if pinned { store.setPinned(id, true) }
        }
        func picture(_ w: Int, _ h: Int, _ hue: CGFloat) -> NewClip? {
            let ctx = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0,
                                space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
            ctx.setFillColor(NSColor(hue: hue, saturation: 0.5, brightness: 0.95, alpha: 1).cgColor)
            ctx.fill(CGRect(x: 0, y: 0, width: w, height: h))
            ctx.setFillColor(NSColor(hue: hue, saturation: 0.8, brightness: 0.6, alpha: 1).cgColor)
            ctx.fill(CGRect(x: w / 8, y: h / 6, width: w / 2, height: h / 2))
            return ClipboardIO.imageClip(ctx.makeImage()!, source: "Preview")
        }
        add(.text("ssh deploy@build-07.example.net", source: "Terminal"), ago: 9 * day, pinned: true)
        add(.text("Thanks! I'll send the signed copy by Friday.", source: "Mail"), ago: 3 * day)
        add(.files([URL(fileURLWithPath: "/Users/me/Documents/Q4 report.pdf"), URL(fileURLWithPath: "/Users/me/Documents/Q4 data.numbers")], source: "Finder"), ago: day + 3_600_000)
        if let p = picture(1200, 700, 0.58) { add(p, ago: day + 60_000) }
        add(.text("#E0218A", source: "Figma"), ago: 5 * 3_600_000)
        add(.text("git commit -m \"Clipmark for Mac\"", source: "Terminal"), ago: 2 * 3_600_000)
        add(NewClip.text("Quarterly results are up 12% on last year, led by the new stores.", source: "Pages")
            .withFormatting(html: Data("<b>Quarterly</b>".utf8), rtf: nil), ago: 40 * 60_000)
        if let p = picture(800, 800, 0.08) { add(p, ago: 25 * 60_000) }
        add(.text("someone@example.com", source: "Contacts"), ago: 12 * 60_000)
        add(.text("https://github.com/cch340/drawer/pulls", source: "Safari"), ago: 90_000)
        // A collection, as Split Rows makes it: one picture per row, with the row's text.
        let cells = [("Acme Ltd", "1,200"), ("Bolt & Co", "3,400"), ("Core Systems", "5,600"), ("Delta Foods", "780"), ("Echo Media", "2,050")]
        let table = SplitChecks.sampleTable(cells: cells)
        let rows: [NewClip] = cells.enumerated().compactMap { i, cell in
            guard let strip = RowSplitter.rowImage(table, (top: i * 70, bottom: (i + 1) * 70 + 1), header: nil),
                  var clip = ClipboardIO.imageClip(strip, source: "Cropmark") else { return nil }
            clip.text = "\(cell.0)\t\(cell.1)"
            return clip
        }
        _ = try? store.addCollection(name: "Invoices, page 1", rows: rows)
    }

    private static func argument(_ name: String) -> String? {
        let args = CommandLine.arguments
        guard let i = args.firstIndex(of: name), i + 1 < args.count else { return nil }
        return args[i + 1]
    }

    private static func printWindowFrames() {
        let primaryHeight = NSScreen.screens.first?.frame.height ?? 0
        for window in NSApp.windows where window.isVisible {
            let f = window.frame
            print("WINDOW \(Int(f.minX)),\(Int(primaryHeight - f.maxY)),\(Int(f.width)),\(Int(f.height)) \(type(of: window)) \"\(window.title)\"\(window.sharingType == .none ? " hidden from captures" : "") ID \(window.windowNumber)")
            // A text field being typed in shows as its field editor (an NSTextView).
            print("FOCUS \(window.isKeyWindow ? "key" : "not key") \(window.firstResponder.map { String(describing: type(of: $0)) } ?? "none")")
        }
        print("POLICY \(NSApp.activationPolicy() == .regular ? "regular (Dock + Cmd-Tab)" : "accessory (menu bar only)")")
        let mouse = NSEvent.mouseLocation
        print("MOUSE \(Int(mouse.x)),\(Int(primaryHeight - mouse.y))")
        fflush(stdout)
    }
}
