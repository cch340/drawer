import AppKit
import SwiftUI

/// How Cropmark's Split Rows reaches Clipmark. `AppDelegate` sets these (the harness sets its
/// own), so the editor doesn't need to know where Clipmark lives. The same role as the Windows
/// app's `split::set_collections` and `AppEvent::RowsReady`.
@MainActor
enum SplitRowsBridge {
    /// Clipmark's collections, newest first, to offer as "Into"; nil when Clipmark is off or
    /// its history couldn't open (then Split Rows explains instead of starting).
    static var collections: () -> [ClipStore.Collection]? = { nil }
    /// Keeps the rows (a new collection, the end of `batch.into`, or the history) and says so.
    static var deliver: (RowBatch) -> Void = { _ in }
}

/// Split Rows in the editor: where the cuts are and what to send. The canvas draws the cuts
/// and lets the person move them; `SplitBar` shows the rest.
@MainActor
final class SplitModel: ObservableObject {
    /// The finished screenshot (annotations drawn): what the row pictures are cut from.
    let image: CGImage
    /// The same area without annotations: where rows and text are read.
    let plain: CGImage
    /// The table's vertical gridlines: where its columns split.
    let columns: [Int]
    /// Where to cut, in the image's pixel rows (top to bottom).
    @Published var cuts: [Int]
    @Published var header: SplitHeader = .row
    /// What Clipmark calls a new collection.
    @Published var name: String
    /// Add to this existing collection instead (the next page of a table).
    @Published var into: Int64?
    @Published private(set) var collections: [ClipStore.Collection]
    /// Send the rows as a collection (Settings › Cropmark › Split Rows). Off, they go into
    /// Clipmark's history as ordinary clips, and the bar has no Into or name.
    let toCollection: Bool

    init(image: CGImage, plain: CGImage, name: String, collections: [ClipStore.Collection], toCollection: Bool = true) {
        self.image = image
        self.plain = plain
        self.name = name
        self.collections = collections
        self.toCollection = toCollection
        if let luma = RowSplitter.Luma(plain) {
            cuts = RowSplitter.findCuts(luma)
            columns = RowSplitter.verticalLines(luma)
        } else {
            cuts = []
            columns = []
        }
    }

    var height: Int { image.height }

    /// The rows sent: every strip, or all but the first when it's the header.
    var rowCount: Int { SplitJob.rowCount(cuts: cuts, height: height, header: header) }

    /// The collection rows are added to, if it still exists.
    var target: ClipStore.Collection? {
        into.flatMap { id in collections.first { $0.id == id } }
    }

    /// Clipmark's collections again (one may have been deleted, or added, meanwhile).
    func refreshCollections() {
        collections = SplitRowsBridge.collections() ?? []
        if target == nil { into = nil }
    }

    /// Adds a cut at `y`, or does nothing if it's too near an edge.
    func addCut(_ y: Int) {
        guard y > RowSplitter.minRow, y < height - RowSplitter.minRow else { return }
        cuts = Array(Set(cuts + [y])).sorted()
    }

    func job() -> SplitJob {
        let trimmed = name.trimmingCharacters(in: .whitespaces)
        return SplitJob(image: image, plain: plain, cuts: cuts, columns: columns, header: header,
                        name: trimmed.isEmpty ? "Rows" : trimmed, into: toCollection ? target?.id : nil,
                        collection: toCollection)
    }

    /// "Rows, 20 Dec 14:05": the new collection's name until the person types one.
    static func defaultName(_ date: Date = Date()) -> String {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.dateFormat = "d MMM HH:mm"
        return "Rows, \(f.string(from: date))"
    }
}

/// The bar in place of the tool palette while splitting: how many rows, what to do with the
/// first one, where they go, Cancel and Send. A hint above it says how to change the cuts.
struct SplitBar: View {
    @ObservedObject var model: SplitModel
    @ObservedObject private var prefs = Preferences.shared
    let onSend: () -> Void
    let onCancel: () -> Void

    static let labelHeight: CGFloat = 28

    var body: some View {
        VStack(spacing: 6) {
            hint.frame(height: Self.labelHeight)
            bar
        }
        .tint(Brand.accent)
    }

    private var hint: some View {
        HStack(spacing: 6) {
            Text("Split into rows: drag a line to move it, click to add one, right-click to remove it")
                .font(.system(size: 12, weight: .medium))
            Keycap(label: "↩")
            Text("Send").font(.system(size: 12))
            Keycap(label: "esc")
            Text("Cancel").font(.system(size: 12))
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 4)
        .glass(in: Capsule())
    }

    /// The rows go on the end of a collection made before.
    private var adding: Bool { model.toCollection && model.into != nil }

    private var sendHint: String {
        if !model.toCollection { return "Each row becomes a clip in Clipmark's history, the first row on top (↩)" }
        return adding ? "The rows go on the end of the collection (↩)" : "Each row becomes a clip in Clipmark (↩)"
    }

    /// Into (a new collection, or one made before) and the new one's name.
    @ViewBuilder
    private var collectionPickers: some View {
        Picker("Into", selection: $model.into) {
            Text("New collection").tag(Int64?.none)
            if !model.collections.isEmpty { Divider() }
            ForEach(model.collections) { c in
                Text("\(c.name) · \(c.rows) row\(c.rows == 1 ? "" : "s")").tag(Int64?.some(c.id))
            }
        }
        .pickerStyle(.menu)
        .labelsHidden()
        .fixedSize()
        .help("Into: a new collection, or one you made before (the next page of the same table)")
        if model.into == nil {
            TextField("Name", text: $model.name)
                .textFieldStyle(.roundedBorder)
                .frame(width: 120)
                .onSubmit(onSend)
        }
    }

    private var bar: some View {
        HStack(spacing: 8) {
            Text(model.rowCount == 1 ? "1 row" : "\(model.rowCount) rows")
                .font(.system(size: 13, weight: .semibold))
                .monospacedDigit()
                .padding(.leading, 4)
            Divider().frame(height: 20)
            // No labels: the bar has to fit the narrowest editor (about 785 pt). The tooltips say what each is.
            Picker("First row", selection: $model.header) {
                ForEach(SplitHeader.allCases) { header in
                    Text(header.title).tag(header)
                }
            }
            .pickerStyle(.menu)
            .labelsHidden()
            .fixedSize()
            .help("First row: \(model.header.hint)")
            if model.toCollection { collectionPickers }
            Divider().frame(height: 20)
            Button("Cancel", action: onCancel)
                .glassButtonStyle()
                .help("Esc")
            Button(adding ? "Add to Clipmark" : "Send to Clipmark", action: onSend)
                .glassButtonStyle(prominent: true)
                .help(sendHint)
                .disabled(model.rowCount == 0)
        }
        .controlSize(.small)
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .glass(in: Capsule())
        .shadow(color: .black.opacity(0.15), radius: 10, y: 3)
        .onAppear { model.refreshCollections() }
    }
}
