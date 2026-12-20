import AppKit
import Carbon.HIToolbox
import SwiftUI

/// The filter chips under the search box. Each adds a `type:` or `is:` term to the search, or
/// shows one collection of table rows (in their order).
enum ClipFilter: Hashable {
    case all, text, images, files, links, pinned
    case collection(Int64)

    static let fixed: [ClipFilter] = [.all, .text, .images, .files, .links, .pinned]

    var title: String {
        switch self {
        case .all: "All"
        case .text: "Text"
        case .images: "Images"
        case .files: "Files"
        case .links: "Links"
        case .pinned: "Pinned"
        case .collection: "Collection"
        }
    }

    /// The search term it stands for.
    var term: String {
        switch self {
        case .all, .collection: ""
        case .text: "type:text"
        case .images: "type:image"
        case .files: "type:file"
        case .links: "type:link"
        case .pinned: "is:pinned"
        }
    }
}

/// What the popup asks of `ClipmarkController`.
enum PopupAction {
    case paste(Int64, plain: Bool)
    case togglePin(Int64)
    case delete(Int64)
    case move(Int64, by: Int64)
    case pasteInOrder(from: Int64)
    case close
}

/// The popup's state: the search, the filter, the matching clips and the selection.
/// A port of the Windows app's `clipmark/src/popup.rs` (its logic; the look is the Mac's).
@MainActor
final class ClipmarkPopupModel: ObservableObject {
    @Published var query = "" { didSet { if query != oldValue { rematch(keepSelection: false) } } }
    @Published var filter: ClipFilter = .all { didSet { if filter != oldValue { rematch(keepSelection: false) } } }
    @Published private(set) var clips: [Clip] = []
    @Published private(set) var collections: [ClipStore.Collection] = []
    /// Indices into `clips` that match, best first.
    @Published private(set) var matches: [Int] = []
    /// Position in `matches`.
    @Published var selected = 0
    /// Bumped to scroll the selection into view.
    @Published private(set) var revealToken = 0
    var rowsAs: RowsAs = .image
    /// Settings › Clipmark › Fuzzy search.
    var fuzzySearch = false

    var onAction: (PopupAction) -> Void = { _ in }
    private var thumbs: [Int64: NSImage] = [:]
    var thumbLoader: (Int64) -> Data? = { _ in nil }

    /// Rows a Page Up or Page Down moves.
    static let page = 8

    func load(clips: [Clip], collections: [ClipStore.Collection]) {
        let selectedID = selectedClip?.id
        self.clips = clips
        self.collections = collections
        if case .collection(let id) = filter, !collections.contains(where: { $0.id == id }) { filter = .all }
        let ids = Set(clips.map(\.id))
        thumbs = thumbs.filter { ids.contains($0.key) }
        rematch(keepSelection: true, selectedID: selectedID)
    }

    /// Back to a fresh state when the popup opens.
    func reset() {
        query = ""
        filter = .all
        rematch(keepSelection: false)
    }

    var filters: [ClipFilter] { ClipFilter.fixed + collections.map { .collection($0.id) } }

    func collectionName(_ id: Int64) -> String {
        collections.first { $0.id == id }?.name ?? "Rows"
    }

    var inCollection: Int64? {
        if case .collection(let id) = filter { return id }
        return nil
    }

    /// The Images filter shows bigger thumbnails.
    var wide: Bool { filter == .images }

    var selectedClip: Clip? {
        matches.indices.contains(selected) ? clips[matches[selected]] : nil
    }

    private func rematch(keepSelection: Bool, selectedID: Int64? = nil) {
        let keepID = keepSelection ? (selectedID ?? selectedClip?.id) : nil
        let text = [query, filter.term].filter { !$0.isEmpty }.joined(separator: " ")
        let q = ClipQuery(parsing: text, fuzzy: fuzzySearch)
        if let collection = inCollection {
            // A collection's rows, in their order (a search narrows them).
            let rows = clips.indices.filter { clips[$0].collection == collection }
            matches = q.words.isEmpty ? rows : searchClips(rows.map { clips[$0] }, q).map { rows[$0] }
        } else {
            // The history; a search from All finds rows in every collection too.
            let pool = clips.indices.filter { clips[$0].collection == nil || (filter == .all && !q.words.isEmpty) }
            matches = searchClips(pool.map { clips[$0] }, q).map { pool[$0] }
        }
        if let keepID, let at = matches.firstIndex(where: { clips[$0].id == keepID }) {
            selected = at
        } else {
            selected = 0
            revealToken += 1
        }
    }

    func move(_ by: Int) {
        guard !matches.isEmpty else { return }
        selected = min(max(selected + by, 0), matches.count - 1)
        revealToken += 1
    }

    func stepFilter(_ by: Int) {
        let list = filters
        let i = list.firstIndex(of: filter) ?? 0
        filter = list[((i + by) % list.count + list.count) % list.count]
    }

    func thumb(_ id: Int64) -> NSImage? {
        if let cached = thumbs[id] { return cached }
        guard let data = thumbLoader(id), let image = NSImage(data: data) else { return nil }
        thumbs[id] = image
        return image
    }

    /// The group a clip is listed under while nothing is typed: pinned ones first, then by the
    /// day it was last copied or pasted.
    static func group(_ clip: Clip, todayStart: Int64) -> String {
        if clip.pinned { return "Pinned" }
        if clip.used >= todayStart { return "Today" }
        if clip.used >= todayStart - 86_400_000 { return "Yesterday" }
        return "Earlier"
    }

    /// The list's lines: group headings (only while nothing is typed, outside a collection)
    /// and rows (positions in `matches`).
    var lines: [PopupLine] {
        let grouped = query.trimmingCharacters(in: .whitespaces).isEmpty && inCollection == nil
        let todayStart = Int64(Calendar.current.startOfDay(for: Date()).timeIntervalSince1970 * 1000)
        var out: [PopupLine] = []
        var last: String?
        for (pos, index) in matches.enumerated() {
            if grouped {
                let g = Self.group(clips[index], todayStart: todayStart)
                if g != last { out.append(.header(g)); last = g }
            }
            out.append(.row(pos))
        }
        return out
    }

    /// Handles a key while the popup is open; false lets the search box have it.
    func key(_ event: NSEvent) -> Bool {
        let mods = event.modifierFlags.intersection([.command, .option, .control, .shift])
        let code = Int(event.keyCode)
        switch (code, mods) {
        case (kVK_Escape, []): onAction(.close)
        case (kVK_DownArrow, []): move(1)
        case (kVK_UpArrow, []): move(-1)
        case (kVK_PageDown, []): move(Self.page)
        case (kVK_PageUp, []): move(-Self.page)
        case (kVK_Tab, [.shift]): stepFilter(-1)
        case (kVK_Tab, []): stepFilter(1)
        case (kVK_UpArrow, [.option]) where inCollection != nil:
            if let clip = selectedClip { onAction(.move(clip.id, by: -1)) }
        case (kVK_DownArrow, [.option]) where inCollection != nil:
            if let clip = selectedClip { onAction(.move(clip.id, by: 1)) }
        case (kVK_Return, [.command]) where inCollection != nil, (kVK_ANSI_KeypadEnter, [.command]) where inCollection != nil:
            if let clip = selectedClip { onAction(.pasteInOrder(from: clip.id)) }
        case (kVK_Return, []), (kVK_ANSI_KeypadEnter, []):
            if let clip = selectedClip { onAction(.paste(clip.id, plain: false)) }
        case (kVK_Return, [.shift]), (kVK_ANSI_KeypadEnter, [.shift]):
            if let clip = selectedClip { onAction(.paste(clip.id, plain: true)) }
        case (kVK_ANSI_P, [.command]):
            if let clip = selectedClip { onAction(.togglePin(clip.id)) }
        case (kVK_Delete, [.command]), (kVK_ForwardDelete, [.shift]), (kVK_Delete, [.shift]):
            if let clip = selectedClip { onAction(.delete(clip.id)) }
        default:
            // ⌘1 to ⌘9 paste that row.
            let digits = [kVK_ANSI_1, kVK_ANSI_2, kVK_ANSI_3, kVK_ANSI_4, kVK_ANSI_5, kVK_ANSI_6, kVK_ANSI_7, kVK_ANSI_8, kVK_ANSI_9]
            if mods == [.command], let n = digits.firstIndex(of: code), matches.indices.contains(n) {
                onAction(.paste(clips[matches[n]].id, plain: false))
                return true
            }
            return false
        }
        return true
    }
}

enum PopupLine: Hashable {
    case header(String)
    case row(Int)
}

// MARK: - The view

/// The popup's size in points.
let clipmarkPopupSize = CGSize(width: 600, height: 680)

struct ClipmarkPopupView: View {
    @ObservedObject var model: ClipmarkPopupModel
    @ObservedObject private var prefs = Preferences.shared
    @FocusState private var searchFocused: Bool

    var body: some View {
        VStack(spacing: 10) {
            searchBox
            chips
            list
            preview
            footer
        }
        .padding(14)
        .frame(width: clipmarkPopupSize.width, height: clipmarkPopupSize.height)
        .overlay(RoundedRectangle(cornerRadius: 16, style: .continuous).stroke(Color.primary.opacity(0.12), lineWidth: 0.5))
        .tint(Brand.accent)
        .onAppear { searchFocused = true }
    }

    private var searchBox: some View {
        HStack(spacing: 8) {
            Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
            TextField("Search the clipboard history", text: $model.query)
                .textFieldStyle(.plain)
                .font(.system(size: 16))
                .focused($searchFocused)
            Text("\(model.matches.count)")
                .font(.system(size: 12))
                .foregroundStyle(.secondary)
                .monospacedDigit()
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 9)
        .background(RoundedRectangle(cornerRadius: 9, style: .continuous).fill(Color.primary.opacity(0.06)))
    }

    private var chips: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 6) {
                ForEach(model.filters, id: \.self) { filter in
                    let title = if case .collection(let id) = filter { model.collectionName(id) } else { filter.title }
                    Button { model.filter = filter } label: {
                        HStack(spacing: 4) {
                            if case .collection = filter { Image(systemName: "tablecells").font(.system(size: 10)) }
                            Text(title).lineLimit(1)
                        }
                        .font(.system(size: 12, weight: model.filter == filter ? .semibold : .regular))
                        .padding(.horizontal, 10)
                        .padding(.vertical, 4)
                        .foregroundStyle(model.filter == filter ? Color.white : Color.primary)
                        .background(Capsule().fill(model.filter == filter ? Brand.accent : Color.primary.opacity(0.07)))
                    }
                    .buttonStyle(.plain)
                }
            }
        }
    }

    @ViewBuilder
    private var list: some View {
        if model.matches.isEmpty {
            VStack {
                Spacer()
                Text(model.clips.contains { $0.collection == nil } || model.inCollection != nil
                     ? (model.query.trimmingCharacters(in: .whitespaces).isEmpty ? "No clips of this kind" : "No clips match")
                     : "Nothing copied yet.\nCopy something and it shows up here.")
                    .multilineTextAlignment(.center)
                    .foregroundStyle(.secondary)
                Spacer()
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 1) {
                        ForEach(model.lines, id: \.self) { line in
                            switch line {
                            case .header(let title):
                                Text(title)
                                    .font(.system(size: 11.5, weight: .semibold))
                                    .foregroundStyle(.secondary)
                                    .padding(.leading, 10)
                                    .padding(.top, 8)
                                    .padding(.bottom, 2)
                            case .row(let pos):
                                ClipRow(model: model, pos: pos, clip: model.clips[model.matches[pos]])
                                    .id(pos)
                            }
                        }
                    }
                }
                .onChange(of: model.revealToken) {
                    proxy.scrollTo(model.selected)
                }
            }
            .frame(maxHeight: .infinity)
        }
    }

    @ViewBuilder
    private var preview: some View {
        ZStack(alignment: .topLeading) {
            RoundedRectangle(cornerRadius: 10, style: .continuous).fill(Color.primary.opacity(0.05))
            if let clip = model.selectedClip {
                ClipPreview(model: model, clip: clip).padding(12)
            }
        }
        .frame(height: 130)
    }

    private var footer: some View {
        let hints: [(String, String)] = model.inCollection != nil
            ? [("↩", "Paste"), ("⌘↩", "Paste in order"), ("⌥↑↓", "Move"), ("⌘⌫", "Delete"), ("esc", "Close")]
            : [("↩", "Paste"), ("⇧↩", "Plain text"), ("⌘P", "Pin"), ("⌘⌫", "Delete"), ("esc", "Close")]
        return HStack(spacing: 6) {
            ForEach(hints, id: \.0) { key, what in
                Keycap(label: key)
                Text(what).font(.system(size: 11.5)).foregroundStyle(.secondary)
                    .padding(.trailing, 6)
            }
            Spacer()
        }
    }
}

private struct ClipRow: View {
    @ObservedObject var model: ClipmarkPopupModel
    let pos: Int
    let clip: Clip
    @State private var hovered = false

    private var selected: Bool { pos == model.selected }

    var body: some View {
        HStack(spacing: 12) {
            lead
            VStack(alignment: .leading, spacing: 2) {
                Text(clip.title(200))
                    .font(looksLikeCode(clip) ? .system(size: 13, design: .monospaced) : .system(size: 13.5, weight: selected ? .semibold : .regular))
                    .lineLimit(1)
                Text(clip.collection.map { "Row \(clip.position + 1) · \(model.collectionName($0))" } ?? infoLine(clip))
                    .font(.system(size: 11.5))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            Spacer(minLength: 4)
            if clip.pinned {
                Image(systemName: "pin.fill").font(.system(size: 11)).foregroundStyle(Brand.accent)
            }
            if pos < 9 {
                Keycap(label: "⌘\(pos + 1)").foregroundStyle(.secondary)
            }
        }
        .padding(.horizontal, 10)
        .frame(height: model.wide ? 62 : 48)
        .background(RoundedRectangle(cornerRadius: 7, style: .continuous)
            .fill(selected ? Brand.accent.opacity(0.18) : hovered ? Color.primary.opacity(0.05) : .clear))
        .contentShape(Rectangle())
        .onHover { hovered = $0 }
        .onTapGesture(count: 2) { model.onAction(.paste(clip.id, plain: false)) }
        .onTapGesture { model.selected = pos }
    }

    @ViewBuilder
    private var lead: some View {
        let size = model.wide ? CGSize(width: 80, height: 45) : CGSize(width: 32, height: 32)
        if clip.kind == .image, let thumb = model.thumb(clip.id) {
            Image(nsImage: thumb)
                .resizable()
                .aspectRatio(contentMode: .fill)
                .frame(width: size.width, height: size.height)
                .clipShape(RoundedRectangle(cornerRadius: 6, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: 6, style: .continuous)
                    .stroke(selected && model.wide ? Brand.accent : Color.primary.opacity(0.12), lineWidth: selected && model.wide ? 2 : 0.5))
        } else if case .color(let r, let g, let b) = clip.textKind {
            RoundedRectangle(cornerRadius: 7, style: .continuous)
                .fill(Color(red: Double(r) / 255, green: Double(g) / 255, blue: Double(b) / 255))
                .overlay(RoundedRectangle(cornerRadius: 7, style: .continuous).stroke(Color.primary.opacity(0.15), lineWidth: 0.5))
                .frame(width: size.width, height: size.height)
        } else {
            RoundedRectangle(cornerRadius: 7, style: .continuous)
                .fill(selected ? Brand.accent.opacity(0.22) : Color.primary.opacity(0.07))
                .overlay(Image(systemName: symbol(for: clip)).font(.system(size: 14))
                    .foregroundStyle(selected ? Brand.accent : .secondary))
                .frame(width: size.width, height: size.height)
        }
    }
}

private struct ClipPreview: View {
    @ObservedObject var model: ClipmarkPopupModel
    let clip: Clip

    var body: some View {
        switch clip.kind {
        case .image:
            HStack(alignment: .top, spacing: 14) {
                if let thumb = model.thumb(clip.id) {
                    Image(nsImage: thumb).resizable().aspectRatio(contentMode: .fit)
                        .frame(maxWidth: 300, maxHeight: 106, alignment: .topLeading)
                        .clipShape(RoundedRectangle(cornerRadius: 6, style: .continuous))
                }
                VStack(alignment: .leading, spacing: 4) {
                    Text("\(clip.width) × \(clip.height) px").font(.system(size: 13, weight: .semibold))
                    if clip.collection != nil {
                        Text(oneLine(clip.text, 200)).font(.system(size: 11.5)).foregroundStyle(.secondary).lineLimit(2)
                    } else {
                        Text(appName(clip)).font(.system(size: 11.5)).foregroundStyle(.secondary)
                        Text("Copied \(clipAge(now: nowMs(), then: clip.created))").font(.system(size: 11.5)).foregroundStyle(.secondary)
                    }
                    Spacer(minLength: 0)
                    Text(imageNote).font(.system(size: 11.5)).foregroundStyle(.secondary)
                }
            }
        case .text, .files:
            VStack(alignment: .leading, spacing: 6) {
                HStack {
                    Text(header).font(.system(size: 11.5)).foregroundStyle(.secondary).lineLimit(1)
                    Spacer()
                    if clip.formatted {
                        Text("Formatted").font(.system(size: 10.5, weight: .semibold))
                            .padding(.horizontal, 7).padding(.vertical, 2)
                            .background(Capsule().fill(Brand.accent.opacity(0.18)))
                    }
                }
                if case .color(let r, let g, let b) = clip.textKind {
                    HStack(spacing: 12) {
                        RoundedRectangle(cornerRadius: 8).fill(Color(red: Double(r) / 255, green: Double(g) / 255, blue: Double(b) / 255))
                            .frame(width: 44, height: 44)
                        Text("\(clip.text.trimmingCharacters(in: .whitespaces))   rgb(\(r), \(g), \(b))").font(.system(size: 13))
                    }
                } else {
                    Text(String(clip.text.prefix(4000)).replacingOccurrences(of: "\t", with: "    "))
                        .font(looksLikeCode(clip) ? .system(size: 12, design: .monospaced) : .system(size: 12.5))
                        .lineLimit(5)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
        }
    }

    private var header: String {
        let what = clip.kind == .files ? "\(clip.files.count) file\(clip.files.count == 1 ? "" : "s")" : "\(clip.text.count) characters"
        return [appName(clip), what].filter { !$0.isEmpty }.joined(separator: " · ")
    }

    private var imageNote: String {
        if clip.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return "↩ pastes the image" }
        return switch model.rowsAs {
        case .image: "↩ pastes the image · ⇧↩ its text"
        case .text: "↩ pastes its text (Settings › Clipmark)"
        case .both: "↩ pastes the image and its text"
        }
    }
}

private func appName(_ clip: Clip) -> String { clip.source }

/// "Safari · 5 min · formatted · pasted 3×", without the parts that are unknown.
private func infoLine(_ clip: Clip) -> String {
    var parts: [String] = []
    if !clip.source.isEmpty { parts.append(clip.source) }
    parts.append(clipAge(now: nowMs(), then: clip.used))
    if clip.formatted { parts.append("formatted") }
    if clip.uses > 0 { parts.append("pasted \(clip.uses)×") }
    return parts.joined(separator: " · ")
}

private func symbol(for clip: Clip) -> String {
    switch clip.kind {
    case .image: "photo"
    case .files: "doc.on.doc"
    case .text:
        switch clip.textKind {
        case .link: "link"
        case .email: "envelope"
        case .color: "paintpalette"
        case .path: "folder"
        case .plain: "text.alignleft"
        }
    }
}

/// Whether text reads like code or a command (monospace suits it): a command line, braces,
/// or indented lines.
private func looksLikeCode(_ clip: Clip) -> Bool {
    guard clip.kind == .text, clip.textKind == .plain else { return false }
    let text = clip.text
    let t = text.drop { $0.isWhitespace }
    let starts = ["git ", "swift ", "cargo ", "npm ", "brew ", "cd ", "$ ", "> ", "fn ", "let ", "const ", "import ", "def ", "SELECT ", "#include", "func "]
    if starts.contains(where: { t.hasPrefix($0) }) { return true }
    if text.contains("{") && text.contains("}") && text.contains(";") { return true }
    return text.split(separator: "\n").filter { $0.hasPrefix("    ") || $0.hasPrefix("\t") }.count >= 2
}
