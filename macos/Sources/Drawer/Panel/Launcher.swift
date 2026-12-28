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

/// Drawer's own features in its panel, and what it lists before anything is typed (the Windows app's
/// `launcher.rs`, plus Tilemark). What it finds is `PanelRanking`'s. Pure.
enum Launcher {
    /// How many things the list has before anything is typed.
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

    /// The list before anything is typed: stopping a recording that's running, then the features and
    /// apps used last, filled up with the features most people start with. `recent`: `PanelItem.id`s,
    /// newest first.
    static func starting(_ all: [Entry], apps: [PanelApp] = [], recent: [String]) -> [PanelItem] {
        let first: [CommandID] = [.area, .clipboardHistory, .recordArea, .text, .textActions, .searchSnippets]
        let features = Dictionary(uniqueKeysWithValues: all.map { ($0.id, PanelItem.feature($0)) })
        let apps = Dictionary(uniqueKeysWithValues: apps.map { ($0.path, PanelItem.app($0)) })
        var list = all.filter { !$0.feature.isRemembered }.map(PanelItem.feature)
        for item in (recent + first.map(\.rawValue) + all.map(\.id)).compactMap({ features[$0] ?? apps[$0] })
        where list.count < recentCount && !list.contains(item) {
            list.append(item)
        }
        return list
    }

    /// What finds a feature.
    static func name(_ entry: Entry) -> PanelRanking.Name { .init([entry.name], also: "\(entry.tool?.title ?? "") \(entry.words)") }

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
    /// What can be done with a row.
    enum Answer: Equatable {
        /// Return: open it, start it or copy it.
        case choose(PanelItem)
        /// ⌘Return: show an app or a file in Finder.
        case reveal(PanelItem)
        /// Closed without choosing.
        case none
    }

    /// What the model finds files with.
    struct Files {
        /// Those opened before, newest first.
        var opened: [PanelFile] = []
        /// macOS hasn't asked about Desktop, Documents and Downloads.
        var canAllow = false
        /// Looks in the index.
        var find: (String) async -> [PanelFile]
        /// How long typing has to pause first.
        var pause = Duration.milliseconds(150)
    }

    let entries: [Launcher.Entry]
    let tools: [DrawerTool]
    /// Something was used already, so the first list isn't only suggestions.
    let hasRecent: Bool
    private let use: PanelUse
    private let web: WebSearch
    private let first: [PanelItem]
    private let things: [(item: PanelItem, name: PanelRanking.Name)]
    /// The list, or the tool's tiles.
    @Published private(set) var shown: [PanelItem] = []
    @Published var query = "" {
        didSet {
            guard query != oldValue else { return }
            // Typing always searches everything.
            tool = nil
            update()
        }
    }
    @Published private(set) var tool: DrawerTool?
    @Published private(set) var at = 0
    /// Files are previewed beside the list.
    @Published private(set) var isPreviewing = false
    var onPreview: (Bool) -> Void = { _ in }
    /// nil: files aren't found.
    private let files: Files?
    private var opened: [(file: PanelFile, name: PanelRanking.Name)] = []
    private var texts = PanelTexts()
    /// Clips aren't listed, so the history is offered with what's typed as its search.
    private let canSearchClips: Bool
    /// Looking for files in the index.
    private(set) var search: Task<Void, Never>?
    /// The person moved to the row that's marked, which then stays marked when files come in.
    private var moved = false
    /// They did it with the arrows, and typed nothing since: Space previews then.
    private var arrowed = false
    var onAnswer: (Answer) -> Void = { _ in }

    /// Return went down in this panel. What's chosen starts when it's let go: held, it would
    /// repeat into the app that gets the keys back.
    private var returnDown = false
    /// ⌘ was down with it.
    private var revealing = false
    /// A key was pressed here. Until then, a repeating key is the opening shortcut's, still held.
    private var typing = false
    private var pointer = NSEvent.mouseLocation

    init(entries: [Launcher.Entry], apps: [PanelApp] = [], files: Files? = nil, canSearchClips: Bool = false, use: PanelUse = PanelUse(), web: WebSearch = .google) {
        self.entries = entries
        self.use = use
        self.web = web
        tools = DrawerTool.allCases.filter { tool in entries.contains { $0.tool == tool } }
        self.files = files
        self.canSearchClips = canSearchClips
        let recent = use.recent
        first = Launcher.starting(entries, apps: apps, recent: recent)
        hasRecent = first.contains { recent.contains($0.id) }
        things = entries.map { (.feature($0), Launcher.name($0)) } + apps.map { (.app($0), .init([$0.name, $0.fileName])) }
        update()
    }

    /// The files opened before, newest first. What's listed now stays as it is.
    func setOpened(_ files: [PanelFile]) {
        opened = files.map { ($0, .init([$0.name])) }
    }

    /// The snippets and clips to search, a moment after the panel opened. What was typed by then is
    /// looked for again, unless the person is choosing already.
    func setTexts(_ texts: PanelTexts) {
        self.texts = texts
        if isSearching, !moved, !returnDown { update() }
    }

    private func update() {
        search?.cancel()
        search = nil
        defer { if previewed == nil { setPreviewing(false) } }
        (moved, arrowed) = (false, false)
        if let tool {
            shown = entries.filter { $0.tool == tool }.map(PanelItem.feature)
        } else if isSearching {
            shown = PanelRanking.rows(query, things, texts: texts, files: opened, canAllow: files?.canAllow ?? false, canSearchClips: canSearchClips, web: web) { use.weight($0.id) }
            findFiles()
        } else {
            shown = first
        }
        at = 0
    }

    private func findFiles() {
        let text = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let files, FileSearch.isEnough(text) else { return }
        if case .answer = shown.first { return }
        search = Task { [weak self] in
            try? await Task.sleep(for: files.pause)
            guard !Task.isCancelled else { return }
            let found = await files.find(text)
            guard !Task.isCancelled else { return }
            self?.add(found)
        }
    }

    private func add(_ found: [PanelFile]) {
        // Return is down: what it's on mustn't change under it.
        guard !returnDown else { return }
        let marked = marked?.id
        shown = PanelRanking.adding(found, to: shown)
        if moved, let i = shown.firstIndex(where: { $0.id == marked }) { at = i }
    }

    var marked: PanelItem? { shown.indices.contains(at) ? shown[at] : nil }

    /// The file the preview shows.
    var previewed: PanelFile? {
        if case .file(let file) = marked { file } else { nil }
    }

    func setPreviewing(_ on: Bool) {
        guard on != isPreviewing else { return }
        isPreviewing = on
        onPreview(on)
    }

    var isSearching: Bool { !query.allSatisfy(\.isWhitespace) }

    func show(_ tool: DrawerTool?) {
        query = ""
        self.tool = tool.flatMap { tools.contains($0) ? $0 : nil }
        update()
    }

    /// Tab goes from the list through the tools and back to the list.
    func nextTool(back: Bool) {
        let stops: [DrawerTool?] = [nil] + tools
        let now = stops.firstIndex(of: tool) ?? 0
        show(stops[(now + (back ? stops.count - 1 : 1)) % stops.count])
    }

    func pick(reveal: Bool = false) {
        guard let item = marked else { return }
        search?.cancel()
        onAnswer(reveal && item.path != nil ? .reveal(item) : .choose(item))
    }

    /// A click on a row.
    func pick(at i: Int) {
        at = i
        pick()
    }

    /// The pointer is over a row. Only when it moved, or a list scrolling under it would undo
    /// the arrow keys.
    func point(at i: Int) {
        let now = NSEvent.mouseLocation
        if now != pointer { (at, moved) = (i, true) }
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
            pick(reveal: revealing)
            return true
        }
        if repeats, !typing { return true }
        typing = true
        if isReturn {
            if !repeats { (returnDown, revealing) = (true, flags.contains(.command)) }
            return true
        }
        switch code {
        case kVK_Escape:
            // The preview goes, then back to how it opened, then closed.
            if isPreviewing { setPreviewing(false) } else if tool != nil || !query.isEmpty { show(nil) } else if !repeats { onAnswer(.none) }
        case kVK_Tab: nextTool(back: flags.contains(.shift))
        case kVK_DownArrow: step(.down)
        case kVK_UpArrow: step(.up)
        case kVK_Space where previewed != nil && (arrowed || isPreviewing), KeyboardLayout.keyCode(forCommand: "y") where flags.contains(.command) && previewed != nil:
            if !repeats { setPreviewing(!isPreviewing) }
        // In the list they belong to the search box.
        case kVK_LeftArrow where tool != nil: step(.left)
        case kVK_RightArrow where tool != nil: step(.right)
        default: return false
        }
        return true
    }

    private func step(_ arrow: Launcher.Arrow) {
        at = Launcher.step(at, of: shown.count, columns: tool == nil ? 1 : Launcher.columns, arrow)
        (moved, arrowed) = (true, true)
    }
}

/// Drawer's panel: a search box, what it found (a list, or one tool's features as tiles), and the tools.
struct LauncherView: View {
    @ObservedObject var model: LauncherModel

    static let width: CGFloat = 640, previewWidth: CGFloat = 420

    var body: some View {
        HStack(spacing: 0) {
            main
            if model.isPreviewing {
                Divider()
                ZStack {
                    if let file = model.previewed {
                        FilePreview(file: file)
                    } else {
                        Text("No preview").foregroundStyle(.secondary)
                    }
                }
                .frame(width: Self.previewWidth)
                .frame(maxHeight: .infinity)
            }
        }
        .tint(Brand.accent)
    }

    private var main: some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                TextField("Search apps, files, sums and Drawer", text: $model.query).textFieldStyle(.plain)
            }
            .font(.system(size: 17))
            .padding(.horizontal, 20)
            .frame(height: 56)
            Divider()
            results.frame(height: 304)
            Divider()
            tools.frame(height: 64)
        }
        .frame(width: Self.width)
    }

    private var results: some View {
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

    private func list(_ shown: [PanelItem]) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            if !model.isSearching {
                Text(model.hasRecent ? "Recent" : "Suggested")
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(.secondary)
                    .padding(.leading, 12)
                    .frame(height: 24)
            }
            ForEach(Array(shown.enumerated()), id: \.element.id) { i, item in
                choice(i, item, RoundedRectangle(cornerRadius: 9, style: .continuous)) {
                    HStack(spacing: 12) {
                        icon(item, size: 16).frame(width: 24)
                        title(item).font(.system(size: 14)).lineLimit(1).truncationMode(item.isText ? .tail : .middle).layoutPriority(1)
                        Spacer(minLength: 0)
                        Text(item.detail).font(.system(size: 12)).foregroundStyle(.secondary).lineLimit(1).truncationMode(.head).frame(minWidth: 60, alignment: .trailing)
                    }
                    .padding(.horizontal, 12)
                    .frame(height: 41)
                }
            }
        }
        .padding(8)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    /// Its name; for an answer, what was typed too; for a snippet, its abbreviation first.
    private func title(_ item: PanelItem) -> Text {
        switch item {
        case .answer(let typed, let shown, _):
            Text("\(Text(typed + " =").foregroundStyle(.secondary)) \(Text(shown).fontWeight(.semibold))")
        case .snippet(let snippet) where !snippet.abbreviation.isEmpty:
            Text("\(Text(snippet.abbreviation).font(.system(size: 13, design: .monospaced)))  \(Text(snippet.text).foregroundStyle(.secondary))")
        default: Text(item.name)
        }
    }

    private func tiles(_ shown: [PanelItem]) -> some View {
        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8), count: Launcher.columns), spacing: 8) {
            ForEach(Array(shown.enumerated()), id: \.element.id) { i, item in
                let shape = RoundedRectangle(cornerRadius: 11, style: .continuous)
                choice(i, item, shape) {
                    VStack(spacing: 6) {
                        icon(item, size: 26).frame(height: 40)
                        Text(item.entry?.short ?? "").font(.system(size: 13)).lineLimit(1)
                        Text(item.entry?.keys ?? " ").font(.system(size: 12)).foregroundStyle(.secondary)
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
    private func choice(_ i: Int, _ item: PanelItem, _ shape: RoundedRectangle, @ViewBuilder content: () -> some View) -> some View {
        content()
            .background(shape.fill(i == model.at ? Brand.accent.opacity(0.18) : .clear))
            .contentShape(Rectangle())
            .onContinuousHover { if case .active = $0 { model.point(at: i) } }
            .onTapGesture { model.pick(at: i) }
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(.isButton)
            .id(item.id)
    }

    @ViewBuilder
    private func icon(_ item: PanelItem, size: CGFloat) -> some View {
        switch item {
        case .feature(let entry):
            switch entry.icon {
            case .symbol(let name): Image(systemName: name).font(.system(size: size))
            case .tile(let tile): Image(nsImage: TileIcon.image(tile)).renderingMode(.template).resizable().scaledToFit().frame(width: size * 1.25, height: size * 1.25)
            }
        case .app(let app): FileIcon(path: app.path)
        case .file(let file): FileIcon(path: file.path)
        case .answer: Image(systemName: "equal.circle").font(.system(size: size))
        case .snippet: Image(systemName: DrawerTool.typemark.symbol).font(.system(size: size))
        case .clip(let clip): Image(systemName: clip.symbol).font(.system(size: size))
        case .searchClips: Image(systemName: DrawerTool.clipmark.symbol).font(.system(size: size))
        case .search: Image(systemName: "magnifyingglass").font(.system(size: size))
        case .open: Image(systemName: "globe").font(.system(size: size))
        case .allowFiles: Image(systemName: "folder.badge.questionmark").font(.system(size: size))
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

/// An app's or a file's icon, which appears a moment after the row the first time.
private struct FileIcon: View {
    let path: String
    @State private var icon: NSImage?

    init(path: String) {
        self.path = path
        _icon = State(initialValue: AppList.cachedIcon(path))
    }

    var body: some View {
        ZStack { if let icon { Image(nsImage: icon).resizable() } }
            .frame(width: 24, height: 24)
            .task(id: path) { icon = await AppList.icon(path) }
    }
}

/// Opens Drawer's panel and does what's chosen in it.
@MainActor
final class LauncherController {
    /// What can be started now.
    var entries: () -> [Launcher.Entry] = { [] }
    var start: (Feature) -> Void = { _ in }
    /// Nothing but Drawer's own features without it (the harness).
    var apps: AppList?
    /// Finds no files without it (the harness).
    var files: FileList?
    /// Clipmark and Typemark, while they're on: their clips and snippets are listed when Settings says so.
    var clipmark: () -> ClipmarkController? = { nil }
    var typemark: () -> TypemarkController? = { nil }
    /// The panel has the keys, or gave them back.
    var onOpen: (Bool) -> Void = { _ in }
    /// A recording that's running mustn't show the panel.
    var isRecording: () -> Bool = { false }
    private var panel: FloatingPanel?
    /// The app used last that isn't Drawer: opening Drawer from Finder or the Dock puts Drawer in
    /// front, and the panel's features work on the app before it.
    private var lastApp: NSRunningApplication?
    private var observer: NSObjectProtocol?
    private let prefs = Preferences.shared
    let use: PanelUse

    init(use: PanelUse = PanelUse()) {
        self.use = use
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
        let files = prefs.panelFiles ? files : nil
        let finder = files.map { _ in
            LauncherModel.Files(canAllow: !FileAccess.asked) { [use] typed in
                let used = use.weights
                return await Task.detached(priority: .userInitiated) { FileSearch.find(typed, used: used) }.value
            }
        }
        let clips = prefs.panelClips ? clipmark() : nil, snippets = prefs.panelSnippets ? typemark() : nil
        let model = LauncherModel(entries: entries(), apps: apps?.now() ?? [], files: finder, canSearchClips: !prefs.panelClips && clipmark() != nil,
                                  use: use, web: prefs.webSearch)
        model.onAnswer = { [weak self] in self?.answer($0) }
        show(model, clips: clips)
        Self.addTexts(to: model, clips: clips, snippets: snippets)
        if let files {
            model.setOpened(files.recent)
            files.refresh { [weak model] in model?.setOpened($0) }
        }
        apps?.refresh() // for the next time: an app may have been installed
    }

    /// Has `model` find these tools' clips and snippets, once their texts are ready.
    private static func addTexts(to model: LauncherModel, clips: ClipmarkController?, snippets: TypemarkController?) {
        guard clips != nil || snippets != nil else { return }
        Task { [weak model] in
            let library = snippets?.model.library ?? SnippetLibrary(), history = clips?.clips ?? []
            let texts = await Task.detached(priority: .userInitiated) { PanelTexts(snippets: library, clips: history) }.value
            model?.setTexts(texts)
        }
    }

    /// Captures and screen sharing don't show the panel while a recording runs, nor when it lists clips
    /// and Clipmark hides its history from them. `clips`: how Clipmark shows it, when clips are listed.
    static func sharing(isRecording: Bool, clips: NSWindow.SharingType?) -> NSWindow.SharingType {
        isRecording ? .none : clips ?? .readOnly
    }

    /// For the harness: choosing only prints.
    func showForTesting(_ model: LauncherModel, clips: ClipmarkController? = nil, snippets: TypemarkController? = nil) {
        model.onAnswer = { [weak self] in
            switch $0 {
            case .choose(let item): print("CHOSE \(item.id) \(item.name)")
            case .reveal(let item): print("REVEAL \(item.id)")
            case .none: print("CHOSE nothing")
            }
            self?.close(refocus: false)
        }
        show(model, clips: clips)
        Self.addTexts(to: model, clips: clips, snippets: snippets)
    }

    private func show(_ model: LauncherModel, clips: ClipmarkController?) {
        model.onPreview = { [weak self] on in
            self?.panel?.setWidth(LauncherView.width + (on ? LauncherView.previewWidth + 1 : 0))
        }
        let sharing = Self.sharing(isRecording: isRecording(), clips: clips?.sharingType)
        panel = FloatingPanel(LauncherView(model: model), sharing: sharing, events: [.keyDown, .keyUp], keys: { model.key($0) }) { [weak self] in
            self?.close(refocus: false)
        }
        onOpen(true)
    }

    private func answer(_ answer: LauncherModel.Answer) {
        switch answer {
        case .none: close(refocus: true)
        case .reveal(let item):
            close(refocus: false)
            if let path = item.path { NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)]) }
        case .choose(let item):
            switch item {
            case .feature(let entry): choose(entry.feature)
            case .app(let app):
                close(refocus: false)
                use.note(item.id)
                Self.open(app)
            case .file(let file):
                close(refocus: false)
                use.note(item.id)
                Self.open(file)
            case .allowFiles:
                close(refocus: true)
                Task {
                    let refused = await FileAccess.ask().map(\.name)
                    if refused.isEmpty {
                        Toast.show("Drawer can find your files now")
                    } else {
                        Toast.show("Drawer can't look in \(refused.formatted())", detail: "Change it in Settings › General.", symbol: "info.circle.fill", duration: 4)
                    }
                }
            case .answer(_, _, let copied):
                close(refocus: true)
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(copied, forType: .string)
                Toast.show("Copied \(copied)")
            // Not noted in `use`: only which apps, files and features are used is kept.
            case .snippet(let snippet): giveBack { [weak self] in self?.typemark()?.putIn(snippet.id) }
            case .clip(let clip): giveBack { [weak self] in self?.clipmark()?.paste(clip.id) }
            case .searchClips(let text): giveBack { [weak self] in self?.clipmark()?.showPopup(search: text) }
            case .search(let text, let engine):
                close(refocus: false)
                NSWorkspace.shared.open(engine.url(for: text))
            case .open(let url, _):
                close(refocus: false)
                NSWorkspace.shared.open(url)
            }
        }
    }

    private static func open(_ app: PanelApp) {
        let how = NSWorkspace.OpenConfiguration()
        how.activates = true
        NSWorkspace.shared.openApplication(at: URL(fileURLWithPath: app.path), configuration: how) { _, error in
            guard let problem = error?.localizedDescription else { return }
            Task { @MainActor in Toast.show("Couldn't open \(app.name)", detail: problem, symbol: "exclamationmark.triangle.fill", duration: 4) }
        }
    }

    private static func open(_ file: PanelFile) {
        let how = NSWorkspace.OpenConfiguration()
        how.activates = true
        NSWorkspace.shared.open(URL(fileURLWithPath: file.path), configuration: how) { _, error in
            guard let problem = error?.localizedDescription else { return }
            Task { @MainActor in Toast.show("Couldn't open \(file.name)", detail: problem, symbol: "exclamationmark.triangle.fill", duration: 4) }
        }
    }

    private func choose(_ feature: Feature) {
        if feature.isRemembered { use.note(feature.key) }
        if feature.isOverApp { return giveBack { [weak self] in self?.start(feature) } }
        close(refocus: false)
        start(feature)
    }

    /// Closes the panel, then runs `then` once the app behind has the keys again.
    private func giveBack(_ then: @escaping @MainActor () -> Void) {
        close(refocus: true)
        Task {
            try? await Task.sleep(for: .milliseconds(100))
            then()
        }
    }

    private func close(refocus: Bool) {
        panel?.close()
        panel = nil
        onOpen(false)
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
