import AppKit
import Carbon.HIToolbox
import SwiftUI

/// Where the text to work on came from.
enum TextSource: Equatable {
    /// Selected in the app in front. A result can replace it, unless it's text that can only be
    /// read (a web page, what a terminal printed).
    case selection(editable: Bool)
    /// The clipboard, because there was no selection to read; results are only copied.
    case clipboard
    /// There's no text to work on: why.
    case nothing(String)

    var why: String? {
        if case .nothing(let why) = self { why } else { nil }
    }

    /// Whether a result goes in place of the text (otherwise it's copied).
    func isReplaced(by outcome: TextAction.Outcome) -> Bool {
        self == .selection(editable: true) && !outcome.copyOnly
    }
}

/// The text actions panel's state: the actions on the left (those made for this text first), what
/// the chosen one makes of it on the right.
@MainActor
final class TextActionsModel: ObservableObject {
    enum Answer: Equatable {
        case replace(String), copy(String), search(String), nothing
    }

    let source: TextSource
    /// The start of the text, to show what it's about.
    let about: String
    let entries: [TextAction.Entry]
    @Published var query = "" { didSet { if query != oldValue { selected = 0 } } }
    @Published var selected = 0
    var onAnswer: (Answer) -> Void = { _ in }

    /// More of a result than this isn't drawn (all of it is pasted or copied).
    static let shownCharacters = 6_000, shownLines = 200

    init(_ source: TextSource, _ text: String) {
        let (source, text) = Self.checked(source, text)
        self.source = source
        entries = source.why == nil ? TextAction.entries(text) : []
        let first = text.split(separator: "\n").lazy.map { $0.trimmingCharacters(in: .whitespaces) }.first { !$0.isEmpty }
        about = String((first ?? "").prefix(200))
    }

    /// The text to work on, with `\n` line ends, or why there's none.
    static func checked(_ source: TextSource, _ text: String) -> (TextSource, String) {
        let text = TextAction.normalized(text)
        if source.why != nil { return (source, text) }
        if text.allSatisfy(\.isWhitespace) {
            return (.nothing(source == .clipboard ? "Select some text first, or copy some, then press the shortcut again." : "There's no text in the selection."), text)
        }
        if text.count > TextAction.maxCharacters {
            return (.nothing("That's more than \(TextAction.maxCharacters.formatted()) characters, too long for text actions."), text)
        }
        return (source, text)
    }

    /// As much of `text` as is worth drawing.
    static func shown(_ text: String) -> String {
        let lines = text.split(separator: "\n", maxSplits: shownLines, omittingEmptySubsequences: false)
        let some = lines.prefix(shownLines).joined(separator: "\n")
        if some.count > shownCharacters { return some.prefix(shownCharacters) + "…" }
        return lines.count > shownLines ? some + "\n…" : some
    }

    var found: [TextAction.Entry] { entries.filter { $0.action.matches(query) } }

    var chosen: TextAction.Entry? {
        let found = found
        return found.indices.contains(selected) ? found[selected] : nil
    }

    /// Replaces, searches or copies, whichever the chosen action comes to; `copy` always copies.
    func pick(copy: Bool = false) {
        guard let chosen, let outcome = chosen.outcome else { return }
        if chosen.action == .search {
            onAnswer(.search(outcome.text))
        } else {
            onAnswer(!copy && source.isReplaced(by: outcome) ? .replace(outcome.text) : .copy(outcome.text))
        }
    }

    func key(_ event: NSEvent) -> Bool {
        let command = event.modifierFlags.contains(.command)
        switch Int(event.keyCode) {
        case kVK_Escape: onAnswer(.nothing)
        case kVK_DownArrow: selected = min(selected + 1, max(found.count - 1, 0))
        case kVK_UpArrow: selected = max(selected - 1, 0)
        case kVK_Return, kVK_ANSI_KeypadEnter: if !event.isARepeat { pick(copy: command) }
        default: return false
        }
        return true
    }
}

struct TextActionsPanel: View {
    @ObservedObject var model: TextActionsModel

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 9) {
                Image(systemName: "wand.and.stars").foregroundStyle(.secondary)
                TextField("What to do with the text", text: $model.query).textFieldStyle(.plain)
            }
            .font(.system(size: 17))
            .padding(16)
            Divider()
            if model.source.why == nil {
                HStack(spacing: 5) {
                    Text(model.source == .clipboard ? "No selection, so from the clipboard:" : "Selected:").fontWeight(.semibold)
                    Text(model.about).lineLimit(1)
                }
                .font(.system(size: 12))
                .foregroundStyle(.secondary)
                .padding(.horizontal, 16)
                .padding(.top, 11)
            }
            HStack(alignment: .top, spacing: 12) {
                if !model.entries.isEmpty { list.frame(width: 212) }
                result
            }
            .padding(12)
            .frame(maxHeight: .infinity)
            Divider()
            footer
        }
        .frame(width: 700, height: 500)
        .tint(Brand.accent)
    }

    private var list: some View {
        let found = model.found
        return ScrollViewReader { scroll in
            ScrollView {
                VStack(spacing: 1) {
                    ForEach(Array(found.enumerated()), id: \.element.id) { i, entry in
                        Text(entry.action.name)
                            .font(.system(size: 13))
                            .foregroundStyle(entry.outcome == nil ? .tertiary : .primary)
                            .lineLimit(1)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.horizontal, 10)
                            .frame(height: 30)
                            .background(RoundedRectangle(cornerRadius: 7, style: .continuous).fill(i == model.selected ? Brand.accent.opacity(0.18) : .clear))
                            .contentShape(Rectangle())
                            .onTapGesture(count: 2) { model.selected = i; model.pick() }
                            .simultaneousGesture(TapGesture().onEnded { model.selected = i })
                            .id(entry.id)
                    }
                }
            }
            .onChange(of: model.selected) { _, i in if found.indices.contains(i) { scroll.scrollTo(found[i].id) } }
            .overlay { if found.isEmpty { Text("No action has that").foregroundStyle(.secondary) } }
        }
    }

    /// What the chosen action makes of the text.
    private var result: some View {
        let chosen = model.chosen
        return ScrollView {
            VStack(alignment: .leading, spacing: 8) {
                if let why = model.source.why ?? (chosen?.outcome == nil ? chosen?.action.nothing : nil) {
                    Text(why).foregroundStyle(.secondary)
                } else if let outcome = chosen?.outcome {
                    Text(verbatim: TextActionsModel.shown(outcome.text)).font(.system(size: 13.5))
                    if let note = outcome.note { Text(verbatim: note).foregroundStyle(.secondary) }
                }
            }
            .font(.system(size: 12.5))
            .frame(maxWidth: .infinity, alignment: .topLeading)
            .padding(12)
        }
        .id(chosen?.id)
        .background(RoundedRectangle(cornerRadius: 9, style: .continuous).fill(Color.primary.opacity(0.05)))
    }

    private var footer: some View {
        let chosen = model.chosen, outcome = chosen?.outcome
        let searches = chosen?.action == .search
        let replaces = !searches && outcome.map { model.source.isReplaced(by: $0) } == true
        return HStack(spacing: 6) {
            if outcome != nil {
                Keycap(label: "↩"); Text(searches ? "Search" : replaces ? "Replace it" : "Copy the result").padding(.trailing, 6)
                if replaces { Keycap(label: "⌘↩"); Text("Copy").padding(.trailing, 6) }
            }
            Keycap(label: "esc"); Text("Close")
            Spacer()
            if outcome != nil {
                if replaces {
                    Button { model.pick(copy: true) } label: { ButtonLabel(title: "Copy", symbol: "doc.on.doc") }.buttonStyle(FlatButtonStyle(filled: true))
                }
                Button { model.pick() } label: {
                    ButtonLabel(title: searches ? "Search" : replaces ? "Replace" : "Copy", symbol: searches ? "magnifyingglass" : replaces ? nil : "doc.on.doc")
                }
                .buttonStyle(FlatButtonStyle(prominent: true))
            }
        }
        .font(.system(size: 11.5))
        .foregroundStyle(.secondary)
        .padding(.horizontal, 16)
        .frame(height: 48)
    }
}
