import AppKit
import Carbon.HIToolbox
import SwiftUI

// MARK: - The fill-in form

/// Asks for a snippet's blanks (`{ask:…}`) before it goes in. Return fills them in; Esc leaves
/// the abbreviation as it was typed.
@MainActor
final class FillFormModel: ObservableObject {
    let abbreviation: String
    let fields: [SnippetRenderer.Field]
    @Published var values: [String: String]
    private let template: String
    private let formatted: Bool
    /// What a pattern caught, for the preview.
    private let captured: [String: String]
    /// The values, or nil when it was cancelled.
    var onAnswer: ([String: String]?) -> Void = { _ in }

    /// Its text goes to the clipboard (Copy in the Snippets window), not into the app in front.
    let copies: Bool

    init(_ snippet: Snippet, template: String, fields: [SnippetRenderer.Field], captured: [String: String], copies: Bool = false) {
        abbreviation = snippet.abbreviation
        self.template = template
        formatted = snippet.formatted
        self.copies = copies
        self.fields = fields
        self.captured = captured
        values = Dictionary(uniqueKeysWithValues: fields.map { ($0.id, $0.initial) })
    }

    /// What it will read as; an empty blank shows its name.
    var preview: String {
        var shown = values.merging(captured) { a, _ in a }
        for f in fields where values[f.id, default: ""].isEmpty { shown[f.id] = "‹\(f.name)›" }
        let rendered = SnippetRenderer.render(template, clipboard: { "‹clipboard›" }, values: shown)
        return formatted ? FormattedSnippet(rendered).plain : rendered.text
    }

    func key(_ event: NSEvent) -> Bool {
        switch Int(event.keyCode) {
        case kVK_Return, kVK_ANSI_KeypadEnter: onAnswer(values)
        case kVK_Escape: onAnswer(nil)
        default: return false
        }
        return true
    }
}

struct FillForm: View {
    @ObservedObject var model: FillFormModel

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 8) {
                Text("Fill in").font(.system(size: 15, weight: .semibold))
                if !model.abbreviation.isEmpty { Keycap(label: model.abbreviation) }
            }
            Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 12, verticalSpacing: 9) {
                ForEach(model.fields) { field in
                    let value = Binding(get: { model.values[field.id] ?? "" }, set: { model.values[field.id] = $0 })
                    GridRow {
                        Text(field.name).lineLimit(1).frame(maxWidth: 130, alignment: .leading)
                        if field.choices.isEmpty {
                            TextField(field.name, text: value, prompt: Text("")).textFieldStyle(.roundedBorder).labelsHidden()
                        } else {
                            Picker(field.name, selection: value) {
                                ForEach(field.choices, id: \.self) { Text($0).tag($0) }
                            }
                            .labelsHidden()
                        }
                    }
                }
            }
            Text(model.preview)
                .font(.system(size: 12.5))
                .foregroundStyle(.secondary)
                .lineLimit(6, reservesSpace: true)
                .frame(maxWidth: .infinity, alignment: .topLeading)
                .padding(10)
                .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(Color.primary.opacity(0.05)))
            HStack(spacing: 6) {
                Keycap(label: "↩"); Text(model.copies ? "Copy" : "Insert").foregroundStyle(.secondary)
                Keycap(label: "esc"); Text(model.copies ? "Cancel" : "Leave as typed").foregroundStyle(.secondary)
                Spacer()
                Button { model.onAnswer(nil) } label: { ButtonLabel(title: "Cancel") }.buttonStyle(FlatButtonStyle(filled: true))
                Button { model.onAnswer(model.values) } label: { ButtonLabel(title: model.copies ? "Copy" : "Insert") }.buttonStyle(FlatButtonStyle(prominent: true))
            }
            .font(.system(size: 11.5))
        }
        .padding(18)
        .frame(width: 460)
        .tint(Brand.accent)
    }
}

// MARK: - The search

/// Every snippet that's on, searched by abbreviation, text and group.
@MainActor
final class SnippetSearchModel: ObservableObject {
    let library: SnippetLibrary
    @Published var query = "" { didSet { selected = 0 } }
    @Published var selected = 0
    /// The snippet chosen, or nil when it was closed.
    var onPick: (Snippet?) -> Void = { _ in }

    init(library: SnippetLibrary) { self.library = library }

    /// A pattern has nothing to work on here, so it's left out. An abbreviation that starts
    /// with what was typed comes first.
    var results: [(group: SnippetGroup, snippet: Snippet)] {
        let query = query.trimmingCharacters(in: .whitespaces).lowercased()
        let words = query.split(separator: " ")
        let found = library.all.filter { group, s in
            guard group.enabled, !s.pattern, !s.text.isEmpty else { return false }
            let hay = "\(s.abbreviation) \(s.text) \(group.name)".lowercased()
            return words.allSatisfy { hay.contains($0) }
        }
        func first(_ s: Snippet) -> Bool {
            let a = s.abbreviation.lowercased()
            return !query.isEmpty && (a.hasPrefix(query) || a.drop { !$0.isLetter && !$0.isNumber }.hasPrefix(query))
        }
        return found.filter { first($0.snippet) } + found.filter { !first($0.snippet) }
    }

    func key(_ event: NSEvent) -> Bool {
        let count = results.count
        switch Int(event.keyCode) {
        case kVK_Escape: onPick(nil)
        case kVK_DownArrow: if count > 0 { selected = (selected + 1) % count }
        case kVK_UpArrow: if count > 0 { selected = (selected + count - 1) % count }
        case kVK_Return, kVK_ANSI_KeypadEnter:
            if results.indices.contains(selected) { onPick(results[selected].snippet) }
        default: return false
        }
        return true
    }
}

struct SnippetSearch: View {
    @ObservedObject var model: SnippetSearchModel

    var body: some View {
        let results = model.results
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 9) {
                Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                TextField("Search snippets", text: $model.query).textFieldStyle(.plain)
            }
            .font(.system(size: 17))
            .padding(16)
            Divider()
            ScrollViewReader { scroll in
                ScrollView {
                    LazyVStack(spacing: 2) {
                        ForEach(Array(results.enumerated()), id: \.element.snippet.id) { i, r in
                            row(r.snippet, r.group, selected: i == model.selected)
                                .id(r.snippet.id)
                                .onTapGesture { model.onPick(r.snippet) }
                        }
                    }
                    .padding(8)
                }
                .onChange(of: model.selected) { _, i in
                    if results.indices.contains(i) { scroll.scrollTo(results[i].snippet.id) }
                }
            }
            .overlay {
                if results.isEmpty { Text("No snippets match").foregroundStyle(.secondary) }
            }
            Divider()
            HStack(spacing: 6) {
                Keycap(label: "↩"); Text("Insert").padding(.trailing, 6)
                Keycap(label: "↑↓"); Text("Choose").padding(.trailing, 6)
                Keycap(label: "esc"); Text("Close")
            }
            .font(.system(size: 11.5))
            .foregroundStyle(.secondary)
            .padding(.horizontal, 16)
            .padding(.vertical, 10)
        }
        .frame(width: 560, height: 400)
    }

    private func row(_ s: Snippet, _ group: SnippetGroup, selected: Bool) -> some View {
        HStack(spacing: 10) {
            Text(s.abbreviation.isEmpty ? "–" : s.abbreviation)
                .font(.system(size: 12.5, design: .monospaced))
                .lineLimit(1)
                .frame(width: 110, alignment: .leading)
            Text(s.text.split(whereSeparator: \.isNewline).joined(separator: " "))
                .lineLimit(1)
                .foregroundStyle(.secondary)
            Spacer(minLength: 8)
            Text(group.name).font(.system(size: 11)).foregroundStyle(.tertiary).lineLimit(1)
        }
        .padding(.horizontal, 10)
        .frame(height: 34)
        .background(RoundedRectangle(cornerRadius: 7, style: .continuous).fill(selected ? Brand.accent.opacity(0.18) : .clear))
        .contentShape(Rectangle())
    }
}
