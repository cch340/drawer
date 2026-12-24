import AppKit
import Carbon.HIToolbox
import SwiftUI

/// The chips under the search box: the filters, each of which adds a `type:` or `is:` term to
/// the search, and on a row of their own the collections of table rows, each of which lists its
/// rows (in their order). Collections never mix with the history.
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
    case editText(Int64, String)
    /// Open the picture in Cropmark's editor.
    case editImage(Int64)
    case deleteCollection(Int64)
    /// Read the text of a collection's pictures again.
    case rereadCollection(Int64)
    /// Make a Typemark snippet of the clip's text.
    case saveSnippet(Int64)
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
    @Published var selected = 0 { didSet { dropStaleEdit() } }
    /// The text clip being edited, and its text so far.
    @Published private(set) var editing: Edit? {
        didSet { if oldValue != nil, editing == nil { onEditingEnded() } }
    }
    /// Bumped to scroll the selection into view.
    @Published private(set) var revealToken = 0
    var rowsAs: RowsAs = .image
    /// Typemark is on, so a text clip can become a snippet.
    var canSaveSnippet = false
    /// Settings › Clipmark › Fuzzy search.
    var fuzzySearch = false

    struct Edit: Equatable {
        let id: Int64
        var text: String

        /// An empty text can't be saved.
        var canSave: Bool { !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
    }

    var onAction: (PopupAction) -> Void = { _ in }
    /// Editing was saved, cancelled or dropped: the search box can have the focus back.
    var onEditingEnded: () -> Void = {}
    private var thumbs: [Int64: NSImage] = [:]
    private var previews: [Int64: NSImage] = [:]
    var thumbLoader: (Int64) -> Data? = { _ in nil }
    var imageLoader: (Int64) -> Data? = { _ in nil }

    /// The longest side of a preview, in pixels (a tall capture is shown scaled down).
    private static let previewSide = 2048
    /// How many previews are kept.
    private static let previewCount = 6

    /// Rows a Page Up or Page Down moves.
    static let page = 8

    func load(clips: [Clip], collections: [ClipStore.Collection]) {
        let selectedID = selectedClip?.id
        self.clips = clips
        self.collections = collections
        if case .collection(let id) = filter, !collections.contains(where: { $0.id == id }) { filter = .all }
        let ids = Set(clips.map(\.id))
        thumbs = thumbs.filter { ids.contains($0.key) }
        previews = previews.filter { ids.contains($0.key) }
        rematch(keepSelection: true, selectedID: selectedID)
    }

    /// Back to a fresh state when the popup opens.
    func reset() {
        editing = nil
        previews = [:]
        literal = nil
        query = ""
        filter = .all
        rematch(keepSelection: false)
    }

    /// Text selected in another app to search for: none of its words is a filter, until the
    /// search is changed.
    func searchFor(_ text: String) {
        literal = text
        query = text
    }
    private var literal: String?

    var filters: [ClipFilter] { ClipFilter.fixed + collections.map { .collection($0.id) } }

    func collectionName(_ id: Int64) -> String {
        collections.first { $0.id == id }?.name ?? "Rows"
    }

    /// The clip that is row 1 of a collection.
    func firstRow(of collection: Int64) -> Int64? {
        clips.filter { $0.collection == collection }.min { $0.position < $1.position }?.id
    }

    var inCollection: Int64? {
        if case .collection(let id) = filter { return id }
        return nil
    }

    /// Rows with wide thumbnails: images, and table rows (wide and short).
    var wide: Bool { filter == .images || inCollection != nil }

    private var typed: Bool { !query.trimmingCharacters(in: .whitespaces).isEmpty }

    var selectedClip: Clip? {
        matches.indices.contains(selected) ? clips[matches[selected]] : nil
    }

    private func rematch(keepSelection: Bool, selectedID: Int64? = nil) {
        let keepID = keepSelection ? (selectedID ?? selectedClip?.id) : nil
        let text = [query, filter.term].filter { !$0.isEmpty }.joined(separator: " ")
        var q = ClipQuery(parsing: text, fuzzy: fuzzySearch)
        if query == literal {
            q = ClipQuery(parsing: filter.term, fuzzy: fuzzySearch)
            q.words += query.split(whereSeparator: \.isWhitespace).map { $0.lowercased() }
        }
        if let collection = inCollection {
            // A collection's rows, in their order (a search narrows them).
            let rows = clips.indices.filter { clips[$0].collection == collection }
            matches = q.words.isEmpty ? rows : searchClips(rows.map { clips[$0] }, q).map { rows[$0] }
        } else {
            // The history doesn't list collection rows, but a search for words in All finds them
            // too, ranked with the history's matches by how well they match (on an equal match
            // the history comes first).
            let everywhere = filter == .all && !q.words.isEmpty
            let pool = clips.indices.filter { clips[$0].collection == nil }
                + (everywhere ? clips.indices.filter { clips[$0].collection != nil } : [])
            matches = searchClips(pool.map { clips[$0] }, q).map { pool[$0] }
        }
        if let keepID, let at = matches.firstIndex(where: { clips[$0].id == keepID }) {
            selected = at
        } else {
            selected = startRow
            revealToken += 1
        }
        dropStaleEdit()
    }

    /// The row selected when the list opens or the search changes. Pinned clips are listed
    /// first, but what's wanted is usually the latest copy, so while nothing is typed it's the
    /// first unpinned clip (the first row when every clip is pinned, or in a collection). A
    /// search starts at its first match.
    private var startRow: Int {
        if typed || inCollection != nil { return 0 }
        return matches.firstIndex { !clips[$0].pinned } ?? 0
    }

    // MARK: Editing

    /// Starts editing the selected clip: text here, an image in Cropmark's editor. Files can't
    /// be edited.
    func startEdit() {
        guard let clip = selectedClip else { return }
        switch clip.kind {
        case .text: editing = Edit(id: clip.id, text: clip.text)
        case .image: onAction(.editImage(clip.id))
        case .files: break
        }
    }

    func edit(_ text: String) {
        editing?.text = text
    }

    func saveEdit() {
        guard let edit = editing, edit.canSave else { return }
        onAction(.editText(edit.id, edit.text))
        editing = nil
    }

    func cancelEdit() {
        editing = nil
    }

    /// Editing follows the selection: choosing another clip drops it.
    private func dropStaleEdit() {
        if let editing, editing.id != selectedClip?.id { self.editing = nil }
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

    /// The whole picture for the preview pane, at most `previewSide` pixels long. The last few
    /// are kept.
    func preview(_ id: Int64) -> NSImage? {
        if let cached = previews[id] { return cached }
        guard let png = imageLoader(id), let image = ClipboardIO.preview(png: png, side: Self.previewSide) else { return nil }
        if previews.count >= Self.previewCount { previews = [:] }
        let picture = NSImage(cgImage: image, size: NSSize(width: image.width, height: image.height))
        previews[id] = picture
        return picture
    }

    /// Clip `id`'s picture changed.
    func forgetImage(_ id: Int64) {
        thumbs[id] = nil
        previews[id] = nil
    }

    /// The group a clip is listed under while nothing is typed: pinned ones first, then by the
    /// day it was last copied or pasted.
    static func group(_ clip: Clip, todayStart: Int64) -> String {
        if clip.pinned { return "Pinned" }
        if clip.used >= todayStart { return "Today" }
        if clip.used >= todayStart - 86_400_000 { return "Yesterday" }
        return "Earlier"
    }

    /// The list's lines: rows (positions in `matches`) and headings. Outside a collection the
    /// clips are grouped by day while nothing is typed. A search lists by how well clips match,
    /// so groups would cut it up.
    var lines: [PopupLine] {
        let grouped = !typed && inCollection == nil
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
        return key(Int(event.keyCode), mods)
    }

    func key(_ code: Int, _ mods: NSEvent.ModifierFlags) -> Bool {
        // While text is edited the keys are the editor's, but for saving and cancelling.
        if editing != nil {
            switch (code, mods) {
            case (kVK_Escape, []): cancelEdit()
            case (kVK_ANSI_S, [.command]), (kVK_Return, [.command]), (kVK_ANSI_KeypadEnter, [.command]): saveEdit()
            default: return false
            }
            return true
        }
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
        case (kVK_Return, [.command]) where selectedClip?.collection != nil,
             (kVK_ANSI_KeypadEnter, [.command]) where selectedClip?.collection != nil:
            if let clip = selectedClip { onAction(.pasteInOrder(from: clip.id)) }
        case (kVK_Return, []), (kVK_ANSI_KeypadEnter, []):
            if let clip = selectedClip { onAction(.paste(clip.id, plain: false)) }
        case (kVK_Return, [.shift]), (kVK_ANSI_KeypadEnter, [.shift]):
            if let clip = selectedClip { onAction(.paste(clip.id, plain: true)) }
        case (kVK_ANSI_E, [.command]): startEdit()
        case (kVK_ANSI_P, [.command]):
            // Collection rows have no pin: they're kept anyway.
            if let clip = selectedClip, clip.collection == nil { onAction(.togglePin(clip.id)) }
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

/// The popup's size in points, and its list pane's width (the preview pane takes the rest).
let clipmarkPopupSize = CGSize(width: 920, height: 620)
private let listPaneWidth: CGFloat = 380

/// Two panes. Left: the search box, the filters, the collections and the matching clips.
/// Right: the selected clip, large, with where it came from and what can be done with it.
struct ClipmarkPopupView: View {
    @ObservedObject var model: ClipmarkPopupModel
    @ObservedObject private var prefs = Preferences.shared
    @FocusState private var searchFocused: Bool

    var body: some View {
        HStack(spacing: 0) {
            VStack(alignment: .leading, spacing: 9) {
                searchBox
                filterChips
                if !model.collections.isEmpty { collectionChips }
                list
            }
            .padding(12)
            .frame(width: listPaneWidth)
            Divider()
            Group {
                if let clip = model.selectedClip {
                    ClipDetail(model: model, clip: clip)
                } else {
                    Text("Nothing selected").foregroundStyle(.secondary)
                }
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 16)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(Color.primary.opacity(0.035))
        }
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
                .font(.system(size: 15))
                .focused($searchFocused)
                .disabled(model.editing != nil) // the typing is the clip's
            Text("\(model.matches.count)")
                .font(.system(size: 12))
                .foregroundStyle(.secondary)
                .monospacedDigit()
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 9)
        .background(RoundedRectangle(cornerRadius: 9, style: .continuous).fill(Color.primary.opacity(0.06)))
    }

    private var filterChips: some View {
        HStack(spacing: 6) {
            ForEach(ClipFilter.fixed, id: \.self) { filter in
                Chip(title: filter.title, selected: model.filter == filter) { model.filter = filter }
            }
        }
    }

    /// One chip per collection, on a row of their own (it scrolls sideways when they don't fit).
    private var collectionChips: some View {
        HStack(spacing: 8) {
            Image(systemName: "tablecells")
                .font(.system(size: 12))
                .foregroundStyle(.secondary)
                .help("Collections: table rows from Cropmark")
            ScrollViewReader { proxy in
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 6) {
                        ForEach(model.collections) { collectionChip($0).id($0.id) }
                    }
                }
                .onChange(of: model.filter) {
                    if let id = model.inCollection { proxy.scrollTo(id) }
                }
            }
        }
    }

    private func collectionChip(_ c: ClipStore.Collection) -> some View {
        let name = c.name.count > 22 ? "\(c.name.prefix(21))…" : c.name
        let rows = "\(c.rows) row\(c.rows == 1 ? "" : "s")"
        let filter = ClipFilter.collection(c.id)
        return Chip(title: "\(name) · \(c.rows)", selected: model.filter == filter) { model.filter = filter }
            .help("\(c.name): \(rows). Right-click for more.")
            .contextMenu {
                Button("Paste in Order from Row 1") {
                    if let first = model.firstRow(of: c.id) { model.onAction(.pasteInOrder(from: first)) }
                }
                .disabled(c.rows == 0)
                Button("Read the Text Again") { model.onAction(.rereadCollection(c.id)) }
                    .disabled(c.rows == 0)
                Divider()
                Button("Delete “\(name)” and Its \(rows.capitalized)", role: .destructive) {
                    model.onAction(.deleteCollection(c.id))
                }
            }
    }

    @ViewBuilder
    private var list: some View {
        if model.matches.isEmpty {
            Text(model.clips.contains { $0.collection == nil } || model.inCollection != nil
                 ? (model.query.trimmingCharacters(in: .whitespaces).isEmpty ? "No clips of this kind" : "No clips match")
                 : "Nothing copied yet.\nCopy something and it shows up here.")
                .multilineTextAlignment(.center)
                .foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        ForEach(model.lines, id: \.self) { line in
                            switch line {
                            case .header(let title):
                                Text(title)
                                    .font(.system(size: 11, weight: .semibold))
                                    .foregroundStyle(.secondary)
                                    .padding(.leading, 10)
                                    .frame(height: 28, alignment: .bottom)
                                    .padding(.bottom, 3)
                            case .row(let pos):
                                ClipRow(model: model, pos: pos, clip: model.clips[model.matches[pos]])
                                    .id(pos)
                            }
                        }
                    }
                }
                .onAppear { proxy.scrollTo(model.selected) }
                .onChange(of: model.revealToken) {
                    proxy.scrollTo(model.selected)
                }
            }
            .frame(maxHeight: .infinity)
        }
    }
}

/// A filter or a collection.
private struct Chip: View {
    let title: String
    let selected: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Text(title)
                .lineLimit(1)
                .fixedSize()
                .font(.system(size: 12, weight: selected ? .semibold : .regular))
                .padding(.horizontal, 9)
                .padding(.vertical, 4)
                .foregroundStyle(selected ? Color.white : Color.primary)
                .background(Capsule().fill(selected ? Brand.accent : Color.primary.opacity(0.07)))
                .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}

/// One line of the list: the kind's icon (or the color, or a wide thumbnail), the title, and
/// on the right the pin and ⌘N while it's selected or pointed at (else how long ago).
private struct ClipRow: View {
    @ObservedObject var model: ClipmarkPopupModel
    let pos: Int
    let clip: Clip
    @State private var hovered = false

    private var selected: Bool { pos == model.selected }

    var body: some View {
        HStack(spacing: 10) {
            lead
            Text(clip.title(200))
                .font(looksLikeCode(clip) ? .system(size: 12.5, design: .monospaced) : .system(size: 13.5, weight: selected ? .semibold : .regular))
                .lineLimit(1)
            Spacer(minLength: 4)
            if clip.pinned {
                Image(systemName: "pin.fill").font(.system(size: 11)).foregroundStyle(Brand.accent)
            }
            if selected || hovered, pos < 9 {
                Keycap(label: "⌘\(pos + 1)").foregroundStyle(.secondary)
            } else {
                Text(clip.collection == nil ? shortAge(now: nowMs(), then: clip.used) : "Row \(clip.position + 1)")
                    .font(.system(size: 11.5))
                    .foregroundStyle(.secondary)
                    .monospacedDigit()
            }
        }
        .padding(.horizontal, 10)
        .frame(height: model.wide ? 56 : 40)
        .background(RoundedRectangle(cornerRadius: 7, style: .continuous)
            .fill(selected ? Brand.accent.opacity(0.18) : hovered ? Color.primary.opacity(0.05) : .clear)
            .padding(.vertical, 1))
        .contentShape(Rectangle())
        .onHover { hovered = $0 }
        // Together, so a click selects at once instead of waiting to see if it's a double-click.
        .onTapGesture { model.selected = pos }
        .simultaneousGesture(TapGesture(count: 2).onEnded { model.onAction(.paste(clip.id, plain: false)) })
    }

    @ViewBuilder
    private var lead: some View {
        if model.wide, clip.kind == .image, let thumb = model.thumb(clip.id) {
            Image(nsImage: thumb)
                .resizable()
                .aspectRatio(contentMode: .fill)
                .frame(width: 72, height: 40, alignment: clip.collection == nil ? .center : .leading) // a row's first cell
                .clipShape(RoundedRectangle(cornerRadius: 5, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: 5, style: .continuous)
                    .stroke(selected ? Brand.accent : Color.primary.opacity(0.12), lineWidth: selected ? 2 : 0.5))
        } else if case .color(let r, let g, let b) = clip.textKind {
            RoundedRectangle(cornerRadius: 4, style: .continuous)
                .fill(rgb(r, g, b))
                .overlay(RoundedRectangle(cornerRadius: 4, style: .continuous).stroke(Color.primary.opacity(0.15), lineWidth: 0.5))
                .frame(width: 16, height: 16)
                .frame(width: 20)
        } else {
            Image(systemName: symbol(for: clip))
                .font(.system(size: 14))
                .foregroundStyle(selected ? Brand.accent : .secondary)
                .frame(width: 20)
        }
    }
}

/// The preview pane: the selected clip's header, the clip itself (or the text being edited),
/// where it came from, the buttons, and the keys.
private struct ClipDetail: View {
    @ObservedObject var model: ClipmarkPopupModel
    let clip: Clip

    private var edit: ClipmarkPopupModel.Edit? { model.editing?.id == clip.id ? model.editing : nil }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            header
            content
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(Color(nsColor: .textBackgroundColor).opacity(0.55)))
                .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .strokeBorder(edit == nil ? Color.primary.opacity(0.12) : Brand.accent, lineWidth: edit == nil ? 1 : 2))
            details
            buttons
            footer
        }
    }

    private var header: some View {
        HStack(spacing: 12) {
            RoundedRectangle(cornerRadius: 9, style: .continuous)
                .fill(Brand.accent.opacity(0.18))
                .overlay(Image(systemName: symbol(for: clip)).font(.system(size: 17)).foregroundStyle(Brand.accent))
                .frame(width: 38, height: 38)
            VStack(alignment: .leading, spacing: 2) {
                Text(clip.title(120)).font(.system(size: 15, weight: .semibold)).lineLimit(1)
                Text(whatItIs(clip)).font(.system(size: 12)).foregroundStyle(.secondary).lineLimit(1)
            }
            Spacer(minLength: 0)
            if clip.pinned {
                Image(systemName: "pin.fill").font(.system(size: 14)).foregroundStyle(Brand.accent)
            }
        }
    }

    /// The clip itself, as large as fits.
    @ViewBuilder
    private var content: some View {
        if let edit {
            PlainTextView(text: edit.text, code: looksLikeCode(clip), onChange: { model.edit($0) })
        } else {
            switch clip.kind {
            case .image: image
            case .files:
                ScrollView {
                    VStack(alignment: .leading, spacing: 8) {
                        ForEach(clip.files, id: \.self) { file in
                            Label(file.path, systemImage: "doc").font(.system(size: 13)).lineLimit(1).truncationMode(.middle).help(file.path)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(14)
                }
            case .text:
                if case .color(let r, let g, let b) = clip.textKind {
                    HStack(spacing: 16) {
                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                            .fill(rgb(r, g, b))
                            .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).stroke(Color.primary.opacity(0.15), lineWidth: 0.5))
                            .frame(width: 96, height: 96)
                        VStack(alignment: .leading, spacing: 6) {
                            Text(clip.text.trimmingCharacters(in: .whitespacesAndNewlines)).font(.system(size: 18))
                            Text("rgb(\(r), \(g), \(b))").font(.system(size: 14)).foregroundStyle(.secondary)
                        }
                    }
                    .padding(14)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                } else {
                    PlainTextView(text: clip.text.replacingOccurrences(of: "\t", with: "    "), code: looksLikeCode(clip), onChange: nil)
                        .id(clip.id) // each clip starts at its top
                }
            }
        }
    }

    private var image: some View {
        VStack(spacing: 10) {
            if let picture = model.preview(clip.id) {
                Image(nsImage: picture)
                    .resizable()
                    .aspectRatio(contentMode: .fit)
                    .frame(maxWidth: picture.size.width, maxHeight: picture.size.height) // never enlarged
                    .clipShape(RoundedRectangle(cornerRadius: 4, style: .continuous))
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                Text("The image is missing from the history").foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            if clip.hasText {
                Text(clip.text.split(separator: "\t").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }.joined(separator: "  ·  "))
                    .font(.system(size: 13))
                    .lineLimit(2)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .padding(14)
    }

    /// Where the clip came from and when.
    private var details: some View {
        Grid(alignment: .leading, horizontalSpacing: 16, verticalSpacing: 4) {
            ForEach(detailLines, id: \.0) { label, value in
                GridRow {
                    Text(label).foregroundStyle(.secondary)
                    Text(value).lineLimit(1)
                }
            }
        }
        .font(.system(size: 12))
    }

    private var detailLines: [(String, String)] {
        if let id = clip.collection {
            let rows = model.collections.first { $0.id == id }?.rows ?? 0
            let paste = switch model.rowsAs {
            case .image: "the image (⇧↩: its text)"
            case .text: "its text, columns separated by tabs"
            case .both: "the image and its text"
            }
            return [("Collection", model.collectionName(id)), ("Row", "\(clip.position + 1) of \(rows)"), ("↩ pastes", paste)]
        }
        let now = nowMs()
        let pasted = switch clip.uses {
        case 0: "Not yet"
        case 1: "Once, \(ago(now: now, then: clip.used))"
        default: "\(clip.uses) times, last \(ago(now: now, then: clip.used))"
        }
        return [("From", clip.source.isEmpty ? "Unknown" : clip.source), ("Copied", ago(now: now, then: clip.created)), ("Pasted", pasted)]
    }

    /// What can be done with the clip (the keys do the same).
    private var buttons: some View {
        HStack(spacing: 8) {
            if let edit {
                button("Save", "checkmark", "Replace the clip with this text (⌘S)", prominent: true) { model.saveEdit() }
                    .disabled(!edit.canSave)
                button("Cancel", nil, "Esc") { model.cancelEdit() }
            } else {
                button("Paste", "doc.on.clipboard", "Paste into the app you were in (↩)", prominent: true) { model.onAction(.paste(clip.id, plain: false)) }
                if clip.collection != nil {
                    button("Paste in Order", nil, "Paste this row, then each ⌘V pastes the next (⌘↩)") { model.onAction(.pasteInOrder(from: clip.id)) }
                } else if let (label, tip) = plain {
                    button(label, nil, tip) { model.onAction(.paste(clip.id, plain: true)) }
                }
                if clip.kind != .files {
                    button("Edit", "pencil", clip.kind == .image ? "Edit the picture in Cropmark's editor (⌘E)" : "Change the text before pasting (⌘E)") { model.startEdit() }
                }
                if clip.collection == nil {
                    button(clip.pinned ? "Unpin" : "Pin", clip.pinned ? "pin.slash" : "pin", "Pinned clips stay at the top and are never deleted (⌘P)") { model.onAction(.togglePin(clip.id)) }
                }
                if clip.kind == .text, model.canSaveSnippet {
                    button("Snippet", "text.badge.plus", "Save as a Typemark snippet, to type with an abbreviation") { model.onAction(.saveSnippet(clip.id)) }
                }
                button("Delete", "trash", "⌘⌫") { model.onAction(.delete(clip.id)) }
            }
        }
    }

    /// The button that pastes the clip as plain text, for clips that have some.
    private var plain: (String, String)? {
        switch clip.kind {
        case .files: ("Paths", "Paste the files' paths as text (⇧↩)")
        case .image: clip.hasText ? ("Text", "Paste the text (⇧↩)") : nil
        case .text: ("Plain Text", "Paste without formatting (⇧↩)")
        }
    }

    private func button(_ title: String, _ symbol: String?, _ tip: String, prominent: Bool = false, action: @escaping () -> Void) -> some View {
        Button(action: action) { ButtonLabel(title: title, symbol: symbol) }
            .buttonStyle(FlatButtonStyle(prominent: prominent, filled: true))
            .help(tip)
    }

    private var footer: some View {
        let hints: [(String, String)] = if edit != nil {
            [("⌘S", "Save"), ("esc", "Cancel")]
        } else if model.inCollection != nil {
            [("⌥↑↓", "Move row"), ("⌘E", "Edit"), ("tab", "Next filter"), ("esc", "Close")]
        } else {
            (clip.kind == .files ? [] : [("⌘E", "Edit")]) + [("⌘1–9", "Paste row"), ("tab", "Next filter"), ("esc", "Close")]
        }
        return HStack(spacing: 6) {
            ForEach(hints, id: \.0) { key, what in
                Keycap(label: key)
                Text(what).font(.system(size: 11.5)).foregroundStyle(.secondary).padding(.trailing, 6)
            }
        }
    }
}

/// Plain text that scrolls: read-only, or an editor that takes the focus when `onChange` is
/// given. AppKit's text view, because it copes with very long text and leaves what's typed
/// alone (no smart quotes or dashes, which would spoil code and IDs).
private struct PlainTextView: NSViewRepresentable {
    let text: String
    let code: Bool
    let onChange: ((String) -> Void)?

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeNSView(context: Context) -> NSScrollView {
        let view = FocusingTextView(usingTextLayoutManager: false)
        view.takesFocus = onChange != nil
        view.isEditable = onChange != nil
        view.isSelectable = onChange != nil // read-only, it must not take the search box's focus
        view.allowsUndo = true
        view.isRichText = false
        view.importsGraphics = false
        view.isAutomaticQuoteSubstitutionEnabled = false
        view.isAutomaticDashSubstitutionEnabled = false
        view.isAutomaticTextReplacementEnabled = false
        view.isAutomaticSpellingCorrectionEnabled = false
        view.isAutomaticLinkDetectionEnabled = false
        view.isContinuousSpellCheckingEnabled = false
        view.drawsBackground = false
        view.textColor = .labelColor
        view.insertionPointColor = Brand.accentColor
        view.font = code ? .monospacedSystemFont(ofSize: 12.5, weight: .regular) : .systemFont(ofSize: 13.5)
        view.textContainerInset = NSSize(width: 9, height: 12)
        view.isVerticallyResizable = true
        view.autoresizingMask = [.width]
        view.maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: .greatestFiniteMagnitude)
        view.textContainer?.widthTracksTextView = true
        view.layoutManager?.allowsNonContiguousLayout = true
        view.delegate = context.coordinator
        view.string = text
        let scroll = NSScrollView()
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.documentView = view
        return scroll
    }

    func updateNSView(_ scroll: NSScrollView, context: Context) {
        context.coordinator.onChange = onChange
        if let view = scroll.documentView as? NSTextView, !view.hasMarkedText(), view.string != text { view.string = text }
    }

    @MainActor
    final class Coordinator: NSObject, NSTextViewDelegate {
        var onChange: ((String) -> Void)?

        func textDidChange(_ notification: Notification) {
            if let view = notification.object as? NSTextView { onChange?(view.string) }
        }
    }

    private final class FocusingTextView: NSTextView {
        var takesFocus = false

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            if takesFocus { window?.makeFirstResponder(self) }
        }
    }
}

private func rgb(_ r: UInt8, _ g: UInt8, _ b: UInt8) -> Color {
    Color(red: Double(r) / 255, green: Double(g) / 255, blue: Double(b) / 255)
}

/// "Text · formatted · 80 characters", "Image · 1280 × 720 px", "3 files".
func whatItIs(_ clip: Clip) -> String {
    switch clip.kind {
    case .image: return "Image · \(clip.width) × \(clip.height) px"
    case .files: return "\(clip.files.count) file\(clip.files.count == 1 ? "" : "s")"
    case .text:
        let kind = switch clip.textKind {
        case .link: "Link"
        case .email: "Email address"
        case .color: "Color"
        case .path: "Path"
        case .plain: "Text"
        }
        let n = clip.text.count
        return "\(kind)\(clip.formatted ? " · formatted" : "") · \(n) character\(n == 1 ? "" : "s")"
    }
}

/// How long ago, short, for the list: "now", "5m", "2h", "3d".
func shortAge(now: Int64, then: Int64) -> String {
    let s = max(now - then, 0) / 1000
    return switch s {
    case ..<60: "now"
    case ..<3600: "\(s / 60)m"
    case ..<86_400: "\(s / 3600)h"
    default: "\(s / 86_400)d"
    }
}

/// How long ago, in a sentence: "just now", "5 min ago", "yesterday".
private func ago(now: Int64, then: Int64) -> String {
    let age = clipAge(now: now, then: then)
    return age == "just now" || age == "yesterday" ? age : "\(age) ago"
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
