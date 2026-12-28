import AppKit
import Carbon.HIToolbox
import SwiftUI

/// Something Drawer's panel can start.
enum Feature: Equatable {
    case command(CommandID)
    case editSnippets
    case stopRecording
    case editRecording
    case compressVideo
    case recordingsFolder
    case settings

    /// Its name in `Preferences.recentFeatures`. Never changes.
    var key: String {
        switch self {
        case .command(let id): id.rawValue
        case .editSnippets: "editSnippets"
        case .stopRecording: "stopRecording"
        case .editRecording: "editRecording"
        case .compressVideo: "compressVideo"
        case .recordingsFolder: "recordingsFolder"
        case .settings: "settings"
        }
    }

    /// It works on, or over, the app that was in front, so that app gets the keys back first.
    /// The others open a window of their own.
    var isOverApp: Bool {
        switch self {
        case .command, .stopRecording: true
        case .editSnippets, .editRecording, .compressVideo, .recordingsFolder, .settings: false
        }
    }

    /// Stopping and pausing are offered while they're of use, and aren't worth remembering.
    var isRemembered: Bool { self != .stopRecording && self != .command(.pauseRecording) }
}

/// What Drawer's panel lists, and in which order (the Windows app's `launcher.rs`, plus Tilemark).
/// Pure.
enum Launcher {
    /// How many features the list has before anything is typed.
    static let recentCount = 6
    static let columns = 4

    enum Icon: Equatable {
        case symbol(String)
        case tile(TileAction)
    }

    /// A feature as the panel shows it.
    struct Entry: Identifiable, Equatable {
        let feature: Feature
        /// The tool it's a tile of.
        let tool: DrawerTool?
        /// In the list.
        let name: String
        /// On a tile, under its tool.
        let short: String
        /// Other words that find it.
        let words: String
        let keys: String?
        let icon: Icon

        var id: String { feature.key }
    }

    /// Everything that can be started now: the features of the tools that are on, each tool's
    /// tiles in order, then Settings. `recording`: whether the one that's running is paused; nil
    /// when none is. `shortcuts`: those that work.
    static func entries(tools: Set<DrawerTool>, textActions: Bool, shortcuts: [CommandID: Shortcut], recording: Bool?) -> [Entry] {
        var list: [Entry] = []
        func add(_ feature: Feature, _ tool: DrawerTool?, _ name: String, _ short: String, _ words: String, _ icon: Icon, keys: CommandID? = nil) {
            list.append(Entry(feature: feature, tool: tool, name: name, short: short, words: words, keys: keys.flatMap { shortcuts[$0]?.display }, icon: icon))
        }
        func add(_ id: CommandID, _ name: String, _ short: String, _ words: String, _ symbol: String) {
            add(.command(id), id.tool, name, short, words, .symbol(symbol), keys: id)
        }

        if tools.contains(.cropmark) {
            add(.area, "Capture Area", "Area", "screenshot snip window region", "crop")
            add(.fullScreen, "Capture Full Screen", "Full Screen", "screenshot monitor display", "display")
            add(.text, "Copy Text from Screen", "Copy Text", "ocr qr barcode read screenshot", "text.viewfinder")
            add(.scrolling, "Scrolling Capture", "Scrolling", "screenshot long scroll", "arrow.up.and.down.text.horizontal")
            add(.fullPage, "Capture Full Page", "Full Page", "screenshot web browser long scroll", "doc.text")
            add(.lastArea, "Capture Last Area Again", "Last Area", "screenshot repeat same", "arrow.clockwise")
        }
        if tools.contains(.clipmark) {
            add(.clipboardHistory, "Clipboard History", "History", "paste copied clips", "clock.arrow.circlepath")
            if textActions {
                add(.textActions, "Text Actions", "Text Actions",
                    "selection uppercase lowercase title case join lines trim spaces duplicates json timestamp links sum total search find clips", "wand.and.stars")
            }
        }
        if tools.contains(.typemark) {
            add(.searchSnippets, "Find a Snippet", "Find", "search snippets text replacement abbreviation", "magnifyingglass")
            add(.editSnippets, .typemark, "Edit Snippets", "Edit", "add new snippet text replacement abbreviation", .symbol("square.and.pencil"))
        }
        if tools.contains(.tilemark) {
            for tile in TileAction.groups.joined() {
                guard let id = CommandID(rawValue: tile.rawValue) else { continue }
                add(.command(id), .tilemark, tile.title, tile.title, "window layout tile snap move resize arrange", .tile(tile), keys: id)
            }
        }
        if tools.contains(.screenmark) {
            if let paused = recording {
                add(.stopRecording, .screenmark, "Stop Recording", "Stop", "video finish save end", .symbol("stop.fill"), keys: .recordArea)
                add(.pauseRecording, paused ? "Resume Recording" : "Pause Recording", paused ? "Resume" : "Pause", "video hold continue", paused ? "play.fill" : "pause.fill")
            } else {
                add(.recordArea, "Record Area or Window", "Area or Window", "screen recording video gif", "rectangle.dashed.badge.record")
                add(.recordScreen, "Record Full Screen", "Full Screen", "screen recording video gif monitor", "menubar.dock.rectangle.badge.record")
            }
            add(.editRecording, .screenmark, "Edit a Recording", "Edit", "video trim zoom gif open", .symbol("scissors"))
            add(.compressVideo, .screenmark, "Compress a Video", "Compress", "smaller reduce shrink file size mp4 mov mb", .symbol("arrow.down.right.and.arrow.up.left"))
            add(.recordingsFolder, .screenmark, "Open Recordings Folder", "Recordings", "video files saved", .symbol("folder"))
        }
        // What's on its pages finds it too. The tools' names are there for "clipmark settings".
        add(.settings, nil, "Drawer Settings", "Settings",
            """
            options preferences general login startup tools permissions export import backup \
            appearance theme dark light mode accent color colour shortcuts keys keyboard hotkeys \
            about updates version cropmark clipmark typemark tilemark screenmark
            """, .symbol("gearshape"))
        return list
    }

    /// The list before anything is typed: stopping a recording that's running, then the features
    /// used last, filled up with the ones most people start with.
    static func starting(_ all: [Entry], recent: [String]) -> [Entry] {
        let first: [CommandID] = [.area, .clipboardHistory, .recordArea, .text, .textActions, .searchSnippets]
        var list = all.filter { !$0.feature.isRemembered }
        let byKey = (recent + first.map(\.rawValue)).compactMap { key in all.first { $0.feature.key == key } }
        for entry in byKey + all where list.count < recentCount && !list.contains(where: { $0.feature == entry.feature }) {
            list.append(entry)
        }
        return list
    }

    /// The features every typed word is about, best first: words of the name, then of the tool and
    /// the other words, then a part of a word.
    static func found(_ all: [Entry], _ typed: String) -> [Entry] {
        let typed = typed.lowercased().split(whereSeparator: \.isWhitespace)
        func score(_ entry: Entry) -> Int? {
            let name = entry.name.lowercased()
            let more = "\(entry.tool?.title ?? "") \(entry.words)".lowercased()
            var total = 0
            for word in typed {
                if name.split(separator: " ").contains(where: { $0.hasPrefix(word) }) {
                    continue
                } else if more.split(separator: " ").contains(where: { $0.hasPrefix(word) }) {
                    total += 1
                } else if word.count >= 3, name.contains(word) || more.contains(word) {
                    total += 4
                } else {
                    return nil
                }
            }
            return total
        }
        // Equally good ones stay in the tools' order.
        return all.enumerated()
            .compactMap { i, entry in score(entry).map { (score: $0, at: i, entry: entry) } }
            .sorted { ($0.score, $0.at) < ($1.score, $1.at) }
            .map(\.entry)
    }

    /// `recent` with `feature` first among the features used last.
    static func remembering(_ feature: Feature, in recent: [String]) -> [String] {
        guard feature.isRemembered else { return recent }
        return Array(([feature.key] + recent.filter { $0 != feature.key }).prefix(recentCount))
    }

    enum Arrow { case up, down, left, right }

    /// Where an arrow key goes from `at` among `n` things in rows of `columns`; stays put at the edges.
    static func step(_ at: Int, of n: Int, columns: Int, _ arrow: Arrow) -> Int {
        let to = switch arrow {
        case .right where columns > 1: at + 1
        case .left where columns > 1: at - 1
        // Down from above a shorter last row goes to its end.
        case .down where at / columns < max(n - 1, 0) / columns: min(at + columns, n - 1)
        case .up: at - columns
        default: at
        }
        return (0..<n).contains(to) ? to : at
    }
}

/// The panel's state: what's typed, or the tool whose features are shown in place of the list.
@MainActor
final class LauncherModel: ObservableObject {
    let entries: [Launcher.Entry]
    let recent: [String]
    let tools: [DrawerTool]
    @Published var query = "" {
        didSet {
            guard query != oldValue else { return }
            // Typing always searches all of Drawer.
            tool = nil
            at = 0
        }
    }
    @Published private(set) var tool: DrawerTool?
    @Published var at = 0
    /// nil: closed without choosing.
    var onAnswer: (Feature?) -> Void = { _ in }

    /// Return went down in this panel. What's chosen starts when it's let go: held, it would
    /// repeat into the app that gets the keys back.
    private var returnDown = false
    /// A key was pressed here. Until then, a repeating key is the opening shortcut's, still held.
    private var typing = false
    private var pointer = NSEvent.mouseLocation

    init(entries: [Launcher.Entry], recent: [String]) {
        self.entries = entries
        self.recent = recent
        tools = DrawerTool.allCases.filter { tool in entries.contains { $0.tool == tool } }
    }

    var shown: [Launcher.Entry] {
        if let tool { return entries.filter { $0.tool == tool } }
        return isSearching ? Launcher.found(entries, query) : Launcher.starting(entries, recent: recent)
    }

    var isSearching: Bool { !query.allSatisfy(\.isWhitespace) }

    func show(_ tool: DrawerTool?) {
        query = ""
        self.tool = tool.flatMap { tools.contains($0) ? $0 : nil }
        at = 0
    }

    /// Tab goes from the list through the tools and back to the list.
    func nextTool(back: Bool) {
        let stops: [DrawerTool?] = [nil] + tools
        let now = stops.firstIndex(of: tool) ?? 0
        show(stops[(now + (back ? stops.count - 1 : 1)) % stops.count])
    }

    func pick() {
        let shown = shown
        if shown.indices.contains(at) { onAnswer(shown[at].feature) }
    }

    /// The pointer is over a feature. Only when it moved, or a list scrolling under it would undo
    /// the arrow keys.
    func point(at i: Int) {
        let now = NSEvent.mouseLocation
        if now != pointer { at = i }
        pointer = now
    }

    /// True when the key was the panel's, not the search box's.
    func key(_ event: NSEvent) -> Bool {
        key(Int(event.keyCode), down: event.type == .keyDown, repeats: event.type == .keyDown && event.isARepeat, flags: event.modifierFlags)
    }

    func key(_ code: Int, down: Bool, repeats: Bool = false, flags: NSEvent.ModifierFlags = []) -> Bool {
        let isReturn = code == kVK_Return || code == kVK_ANSI_KeypadEnter
        guard down else {
            guard isReturn, returnDown else { return false }
            returnDown = false
            pick()
            return true
        }
        if repeats, !typing { return true }
        typing = true
        if isReturn {
            if !repeats { returnDown = true }
            return true
        }
        switch code {
        case kVK_Escape:
            // Back to how it opened, then closed.
            if tool != nil || !query.isEmpty { show(nil) } else if !repeats { onAnswer(nil) }
        case kVK_Tab: nextTool(back: flags.contains(.shift))
        case kVK_DownArrow: step(.down)
        case kVK_UpArrow: step(.up)
        // In the list they belong to the search box.
        case kVK_LeftArrow where tool != nil: step(.left)
        case kVK_RightArrow where tool != nil: step(.right)
        default: return false
        }
        return true
    }

    private func step(_ arrow: Launcher.Arrow) {
        at = Launcher.step(at, of: shown.count, columns: tool == nil ? 1 : Launcher.columns, arrow)
    }
}

/// Drawer's panel: a search box, the features (a list, or one tool's as tiles), and the tools.
struct LauncherView: View {
    @ObservedObject var model: LauncherModel

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                TextField("What do you want to do?", text: $model.query).textFieldStyle(.plain)
            }
            .font(.system(size: 17))
            .padding(.horizontal, 20)
            .frame(height: 56)
            Divider()
            features.frame(height: 304)
            Divider()
            tools.frame(height: 64)
        }
        .frame(width: 640)
        .tint(Brand.accent)
    }

    private var features: some View {
        let shown = model.shown
        return ScrollViewReader { scroll in
            ScrollView {
                if model.tool != nil { tiles(shown) } else { list(shown) }
            }
            .onChange(of: model.at) { _, i in if shown.indices.contains(i) { scroll.scrollTo(shown[i].id) } }
        }
        // From the top again for another tool or search.
        .id("\(model.tool?.rawValue ?? "")/\(model.query)")
    }

    private func list(_ shown: [Launcher.Entry]) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            if !model.isSearching {
                Text(model.recent.isEmpty ? "Suggested" : "Recent")
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(.secondary)
                    .padding(.leading, 12)
                    .frame(height: 24)
            }
            if shown.isEmpty {
                Text("Nothing in Drawer has that name")
                    .foregroundStyle(.secondary)
                    .padding(.leading, 12)
                    .frame(height: 44)
            }
            ForEach(Array(shown.enumerated()), id: \.element.id) { i, entry in
                choice(i, entry, RoundedRectangle(cornerRadius: 9, style: .continuous)) {
                    HStack(spacing: 12) {
                        icon(entry.icon, size: 16).frame(width: 24)
                        Text(entry.name).font(.system(size: 14))
                        Spacer()
                        if let keys = entry.keys { Text(keys).font(.system(size: 12)).foregroundStyle(.secondary) }
                    }
                    .padding(.horizontal, 12)
                    .frame(height: 41)
                }
            }
        }
        .padding(8)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func tiles(_ shown: [Launcher.Entry]) -> some View {
        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8), count: Launcher.columns), spacing: 8) {
            ForEach(Array(shown.enumerated()), id: \.element.id) { i, entry in
                let shape = RoundedRectangle(cornerRadius: 11, style: .continuous)
                choice(i, entry, shape) {
                    VStack(spacing: 6) {
                        icon(entry.icon, size: 26).frame(height: 40)
                        Text(entry.short).font(.system(size: 13)).lineLimit(1)
                        Text(entry.keys ?? " ").font(.system(size: 12)).foregroundStyle(.secondary)
                    }
                    .frame(maxWidth: .infinity)
                    .frame(height: 132)
                    .background(shape.fill(Color.primary.opacity(0.05)))
                    .overlay(shape.strokeBorder(i == model.at ? Brand.accent : Color.primary.opacity(0.08)))
                }
            }
        }
        .padding(16)
    }

    /// A row or a tile: moving onto it marks it, a click starts it.
    private func choice(_ i: Int, _ entry: Launcher.Entry, _ shape: RoundedRectangle, @ViewBuilder content: () -> some View) -> some View {
        content()
            .background(shape.fill(i == model.at ? Brand.accent.opacity(0.18) : .clear))
            .contentShape(Rectangle())
            .onContinuousHover { if case .active = $0 { model.point(at: i) } }
            .onTapGesture { model.at = i; model.pick() }
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(.isButton)
            .id(entry.id)
    }

    @ViewBuilder
    private func icon(_ icon: Launcher.Icon, size: CGFloat) -> some View {
        switch icon {
        case .symbol(let name): Image(systemName: name).font(.system(size: size))
        case .tile(let tile): Image(nsImage: TileIcon.image(tile)).renderingMode(.template).resizable().scaledToFit().frame(width: size * 1.25, height: size * 1.25)
        }
    }

    private var tools: some View {
        HStack(spacing: 8) {
            ForEach(model.tools, id: \.self) { tool in
                let on = model.tool == tool
                Button { model.show(on ? nil : tool) } label: {
                    HStack(spacing: 8) {
                        Image(systemName: tool.symbol).font(.system(size: 14))
                        Text(tool.title).font(.system(size: 13, weight: on ? .semibold : .regular)).lineLimit(1)
                    }
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(RoundedRectangle(cornerRadius: 9, style: .continuous).fill(Color.primary.opacity(on ? 0.12 : 0)))
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }
        }
        .padding(8)
    }
}

/// Opens Drawer's panel and starts what's chosen in it.
@MainActor
final class LauncherController {
    /// What can be started now.
    var entries: () -> [Launcher.Entry] = { [] }
    var start: (Feature) -> Void = { _ in }
    /// A recording that's running mustn't show the panel.
    var isRecording: () -> Bool = { false }
    private var panel: FloatingPanel?
    /// The app used last that isn't Drawer: opening Drawer from Finder or the Dock puts Drawer in
    /// front, and the panel's features work on the app before it.
    private var lastApp: NSRunningApplication?
    private var observer: NSObjectProtocol?
    private let prefs = Preferences.shared

    init() {
        observer = NSWorkspace.shared.notificationCenter.addObserver(forName: NSWorkspace.didActivateApplicationNotification, object: nil, queue: .main) { [weak self] note in
            let pid = (note.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication)?.processIdentifier
            MainActor.assumeIsolated {
                guard let pid, pid != ProcessInfo.processInfo.processIdentifier else { return }
                self?.lastApp = NSRunningApplication(processIdentifier: pid)
            }
        }
    }

    func toggle() {
        if panel != nil { close(refocus: true) } else { open() }
    }

    func open() {
        guard panel == nil else { return }
        let model = LauncherModel(entries: entries(), recent: prefs.recentFeatures)
        model.onAnswer = { [weak self] in self?.answer($0) }
        show(model)
    }

    /// For the harness: choosing only prints.
    func showForTesting(_ model: LauncherModel) {
        model.onAnswer = { [weak self] in
            print("CHOSE \($0?.key ?? "nothing")")
            self?.close(refocus: false)
        }
        show(model)
    }

    private func show(_ model: LauncherModel) {
        panel = FloatingPanel(LauncherView(model: model), sharing: isRecording() ? .none : .readOnly, events: [.keyDown, .keyUp], keys: { model.key($0) }) { [weak self] in
            self?.close(refocus: false)
        }
    }

    private func answer(_ feature: Feature?) {
        close(refocus: feature?.isOverApp ?? true)
        guard let feature else { return }
        prefs.recentFeatures = Launcher.remembering(feature, in: prefs.recentFeatures)
        guard feature.isOverApp else { return start(feature) }
        // The app behind has the keys again by then.
        Task {
            try? await Task.sleep(for: .milliseconds(100))
            start(feature)
        }
    }

    private func close(refocus: Bool) {
        panel?.close()
        panel = nil
        // The panel leaves the app in front where it is, unless Drawer itself was put in front.
        guard refocus, NSApp.isActive, !Self.hasWindows, let lastApp, !lastApp.isTerminated else { return }
        NSApp.yieldActivation(to: lastApp)
        lastApp.activate()
    }

    /// Whether an ordinary window of Drawer's (an editor, Settings) is open, or in the Dock.
    static var hasWindows: Bool {
        NSApp.windows.contains { $0.styleMask.contains(.titled) && !($0 is NSPanel) && ($0.isVisible || $0.isMiniaturized) }
    }
}
