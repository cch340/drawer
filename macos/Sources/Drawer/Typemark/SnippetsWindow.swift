import AppKit
import SwiftUI
import UniformTypeIdentifiers

/// What the Snippets window shows on the right.
enum SnippetsPane: Hashable {
    case snippet(Int), group(Int)
}

/// The Snippets window. Left: the groups and their snippets. Right: the chosen one, to edit.
/// Bottom: a box to try abbreviations in. Changes go straight into the library; the controller
/// saves it a moment later.
struct SnippetsView: View {
    @ObservedObject var model: TypemarkModel
    let controller: TypemarkController
    @ObservedObject private var settings = TypemarkSettings.shared
    @ObservedObject private var prefs = Preferences.shared
    @State private var query = ""
    @State private var tryText = ""
    /// The snippet under the pointer: its row shows Copy.
    @State private var pointedAt: Int?

    var body: some View {
        HStack(spacing: 0) {
            sidebar.frame(width: 290)
            Divider()
            VStack(spacing: 0) {
                if model.status != .on { statusBar }
                Group {
                    switch model.pane {
                    case .snippet(let id) where model.library.snippet(id) != nil:
                        SnippetEditor(model: model, id: id, copy: controller.copySnippet).id(id)
                    case .group(let id) where model.library.group(id) != nil:
                        GroupEditor(model: model, id: id).id(id)
                    default:
                        Text("Choose a snippet, or make a new one.\nOne without an abbreviation is only kept: copy it from here, or find it with Search Snippets.")
                            .multilineTextAlignment(.center)
                            .foregroundStyle(.secondary)
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                    }
                }
                Divider()
                tryIt
            }
        }
        .tint(Brand.accent)
        .frame(minWidth: 760, minHeight: 500)
        .onAppear { controller.refreshStatus() }
        .onReceive(NotificationCenter.default.publisher(for: NSWindow.didBecomeKeyNotification)) { _ in controller.refreshStatus() }
    }

    // MARK: - Left

    private func shown(_ group: SnippetGroup) -> [Snippet] {
        let words = query.lowercased().split(separator: " ")
        return group.snippets.filter { s in
            let hay = "\(s.abbreviation) \(s.text)".lowercased()
            return words.allSatisfy { hay.contains($0) }
        }
    }

    private var sidebar: some View {
        VStack(spacing: 0) {
            TextField("Search", text: $query)
                .textFieldStyle(.roundedBorder)
                .padding(10)
            List(selection: $model.pane) {
                ForEach(model.library.groups) { group in
                    let snippets = shown(group)
                    if query.isEmpty || !snippets.isEmpty {
                        groupRow(group).tag(SnippetsPane.group(group.id))
                        ForEach(snippets) { s in
                            snippetRow(s, in: group).tag(SnippetsPane.snippet(s.id))
                        }
                    }
                }
            }
            .listStyle(.sidebar)
            .scrollContentBackground(.hidden)
            if let notice = model.notice {
                Text(notice).font(.callout).foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 12).padding(.vertical, 6)
            }
            Divider()
            HStack(spacing: 6) {
                Button(action: newSnippet) { ButtonLabel(title: "Snippet", symbol: "plus") }
                    .buttonStyle(FlatButtonStyle(prominent: true))
                Button(action: newGroup) { ButtonLabel(title: "Group", symbol: "folder.badge.plus") }
                    .buttonStyle(FlatButtonStyle(filled: true))
                Spacer()
                Menu {
                    Button("Import macOS Text Replacements") { add(SnippetImport.macOSReplacements(), "macOS") }
                    Button("Import a File…", action: importFile)
                    Divider()
                    Button("Export as CSV…", action: exportFile)
                } label: {
                    Image(systemName: "ellipsis.circle")
                }
                .menuStyle(.borderlessButton)
                .menuIndicator(.hidden)
                .fixedSize()
                .help("Import and export")
            }
            .padding(10)
        }
    }

    private func groupRow(_ group: SnippetGroup) -> some View {
        HStack(spacing: 6) {
            Image(systemName: "folder").foregroundStyle(.secondary)
            Text(group.name.isEmpty ? "(no name)" : group.name).fontWeight(.semibold).lineLimit(1)
            Spacer(minLength: 4)
            if !group.enabled {
                Text("Off").font(.caption).foregroundStyle(.secondary)
            } else if !group.onlyIn.isEmpty {
                Image(systemName: "app.badge.checkmark").foregroundStyle(.secondary).help("Only in \(group.onlyIn.joined(separator: ", "))")
            }
        }
        .padding(.vertical, 2)
    }

    private func snippetRow(_ s: Snippet, in group: SnippetGroup) -> some View {
        HStack(spacing: 8) {
            let firstLine = s.text.split(whereSeparator: \.isNewline).first.map(String.init) ?? ""
            if s.abbreviation.isEmpty {
                // Its text is what it goes by.
                Text(firstLine.isEmpty ? "(new)" : firstLine)
                    .font(.system(size: 12))
                    .foregroundStyle(firstLine.isEmpty ? .secondary : .primary)
                    .lineLimit(1)
            } else {
                Text(s.abbreviation)
                    .font(.system(size: 12, design: .monospaced))
                    .lineLimit(1)
                    .layoutPriority(1)
                Text(firstLine)
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            Spacer(minLength: 0)
            let copied = model.justCopied == s.id
            if copied || (pointedAt == s.id && !s.text.isEmpty) {
                Button { controller.copySnippet(s.id) } label: {
                    Image(systemName: copied ? "checkmark" : "doc.on.doc").frame(width: 18, height: 16).contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .help(copied ? "Copied" : "Copy")
            }
            if let problem = model.library.problem(s.id) {
                Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange).help(problem.message)
            }
        }
        .padding(.leading, 14)
        .opacity(group.enabled ? 1 : 0.5)
        .contentShape(Rectangle())
        .onHover { over in if over { pointedAt = s.id } else if pointedAt == s.id { pointedAt = nil } }
    }

    private func newSnippet() {
        let group: Int? = switch model.pane {
        case .group(let id): id
        case .snippet(let id): model.library.groupOf(id)
        case nil: nil
        }
        query = ""
        let id = model.library.addSnippet(to: group)
        model.pane = .snippet(id)
        model.focusAbbreviation = true
    }

    private func newGroup() {
        let names = Set(model.library.groups.map(\.name))
        let name = (1...).lazy.map { $0 == 1 ? "New group" : "New group \($0)" }.first { !names.contains($0) } ?? "New group"
        query = ""
        model.pane = .group(model.library.addGroup(name))
    }

    // MARK: - Import and export

    private func add(_ found: SnippetImport.Found, _ source: String) {
        let (added, skipped) = model.library.add(found, source: source)
        var notice = added + skipped == 0 ? "No snippets found (\(source))" : "Imported \(added) snippet\(added == 1 ? "" : "s")"
        if skipped > 0 { notice += "; \(skipped) left out (already here, or empty)" }
        model.notice = notice
    }

    private func importFile() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.json, .propertyList, .commaSeparatedText, .plainText]
        panel.message = "A Typemark snippets.json, a .plist of macOS text replacements, or a .csv of abbreviation, text and group"
        guard panel.runModal() == .OK, let url = panel.url else { return }
        do {
            let (found, source) = try SnippetImport.read(url)
            add(found, source)
        } catch {
            model.notice = error.localizedDescription
        }
    }

    private func exportFile() {
        let panel = NSSavePanel()
        panel.allowedContentTypes = [.commaSeparatedText]
        panel.nameFieldStringValue = "Typemark snippets.csv"
        guard panel.runModal() == .OK, let url = panel.url else { return }
        do {
            try SnippetImport.toCSV(model.library).write(to: url, atomically: true, encoding: .utf8)
            model.notice = "Exported \(model.library.all.count) snippets"
        } catch {
            model.notice = "Couldn't export: \(error.localizedDescription)"
        }
    }

    // MARK: - Top and bottom

    private var statusBar: some View {
        HStack(spacing: 8) {
            Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
            Text(model.status.message).font(.callout)
            Spacer()
            TypemarkStatusButton(status: model.status)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
        .background(Color.orange.opacity(0.10))
    }

    private var tryIt: some View {
        VStack(alignment: .leading, spacing: 5) {
            HStack {
                Text("Try it").font(.system(size: 12, weight: .semibold))
                Text("Type an abbreviation. Every snippet works here, whatever apps its group is limited to.")
                    .font(.caption).foregroundStyle(.secondary)
                Spacer()
                if !tryText.isEmpty { Button("Clear") { tryText = "" }.controlSize(.small) }
            }
            TextField("Try it", text: $tryText, prompt: Text(";date"), axis: .vertical)
                .labelsHidden()
                .textFieldStyle(.roundedBorder)
                .lineLimit(1...4)
                .onChange(of: tryText) { old, new in
                    guard new.count == old.count + 1, new.hasPrefix(old) else { return }
                    let typed = Array(new.suffix(TypingState.maxCharacters))
                    guard let match = SnippetMatcher.find(SnippetMatcher.entries(model.library, expand: settings.expand), typed: typed, app: nil),
                          let s = model.library.snippet(match.snippet) else { return }
                    tryText = new.dropLast(match.chars + (match.separator == nil ? 0 : 1))
                        + TypemarkController.preview(s, in: model.library, match: match) + (match.separator.map(String.init) ?? "")
                }
        }
        .padding(14)
    }
}

/// What can be done about a status, if anything.
struct TypemarkStatusButton: View {
    let status: TypemarkController.Status

    var body: some View {
        switch status {
        case .needsPermission:
            Button("Turn On…") { Permission.accessibility.openSystemSettings() }
        case .paused:
            Button("Resume") { TypemarkSettings.shared.paused = false }
        default:
            EmptyView()
        }
    }
}

// MARK: - A snippet

private struct SnippetEditor: View {
    @ObservedObject var model: TypemarkModel
    let id: Int
    let copy: (Int) -> Void
    @StateObject private var editor = SnippetTextEditor.Handle()
    @FocusState private var abbreviationFocused: Bool
    @State private var confirmDelete = false

    /// The variables Insert offers: what the menu says, and what it puts in.
    private static let variables: [(String, String)] = [
        ("Date", "{date}"), ("Date, in a format", "{date:d MMMM yyyy}"), ("Time", "{time}"), ("Clipboard", "{clipboard}"), ("Cursor goes here", "{cursor}"),
        ("Blank to fill in", "{ask:Name}"), ("Choice to pick", "{ask:Status=Open|Closed}"), ("Part shown if a blank is filled", "{if:Name}…{else}…{end}"),
        ("Another snippet", "{snippet:;date}"),
    ]

    var body: some View {
        let s = model.library.snippet(id) ?? Snippet(id: id)
        let keyed = !s.abbreviation.isEmpty
        Form {
            Section {
                LabeledContent("Abbreviation (optional)") {
                    TextField("Abbreviation", text: bind(\.abbreviation), prompt: Text(";addr"))
                        .labelsHidden()
                        .font(.system(size: 14, design: .monospaced))
                        .autocorrectionDisabled()
                        .focused($abbreviationFocused)
                }
                if keyed || s.pattern { Toggle("The abbreviation is a pattern", isOn: bind(\.pattern)) }
            } footer: {
                if let problem = model.library.problem(id) {
                    note(problem.message).foregroundStyle(.orange)
                } else if !keyed {
                    note("Without one, the snippet is only kept: copy it here, or put it in an app with Search Snippets.")
                } else if s.pattern {
                    note(#"A regular expression for what's typed, like #(\d+) for #123. {match:1} types what its first ( ) caught."#)
                } else {
                    note(";Addr starts the text with a capital, ;ADDR types it in capitals.")
                }
            }
            Section {
                SnippetTextEditor(text: bind(\.text), handle: editor)
                    .frame(height: 150)
                Toggle(isOn: bind(\.formatted)) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Formatted text (Markdown)")
                        note("**bold**, *italic*, [link](https://…), # heading, - list. Plain text where the app takes no formatting.")
                    }
                }
            } header: {
                HStack {
                    Text(keyed ? "Expands to" : "Text")
                    Spacer()
                    let copied = model.justCopied == id
                    Button { copy(id) } label: { ButtonLabel(title: copied ? "Copied" : "Copy", symbol: copied ? "checkmark" : "doc.on.doc") }
                        .buttonStyle(FlatButtonStyle(filled: true))
                        .disabled(s.text.isEmpty)
                        .help("Put the text on the clipboard, as it would be typed now")
                    Menu("Insert") {
                        ForEach(Self.variables, id: \.1) { title, variable in
                            Button("\(title)   \(variable)") { editor.insert(variable) }
                        }
                    }
                    .menuStyle(.borderlessButton)
                    .fixedSize()
                }
            }
            Section(keyed ? "Types now" : "Copies now") {
                Text(TypemarkController.preview(s, in: model.library))
                    .foregroundStyle(.secondary)
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            Section {
                if keyed {
                    Picker("Expands", selection: bind(\.expand)) {
                        Text("As in Settings").tag(ExpandWhen?.none)
                        ForEach(ExpandWhen.allCases) { Text($0.title).tag(ExpandWhen?.some($0)) }
                    }
                }
                Picker("Group", selection: Binding(get: { model.library.groupOf(id) ?? 0 }, set: { model.library.moveSnippet(id, to: $0) })) {
                    ForEach(model.library.groups) { Text($0.name).tag($0.id) }
                }
                Button("Delete Snippet…", role: .destructive) { confirmDelete = true }
            }
        }
        .formStyle(.grouped)
        .onAppear(perform: takeFocus)
        .onChange(of: model.focusAbbreviation) { takeFocus() }
        .confirmationDialog("Delete this snippet?", isPresented: $confirmDelete) {
            Button("Delete", role: .destructive) { model.library.deleteSnippet(id) }
        }
    }

    private func note(_ text: String) -> some View {
        Text(verbatim: text).font(.callout).foregroundStyle(.secondary)
    }

    private func takeFocus() {
        guard model.focusAbbreviation else { return }
        Task { @MainActor in // once the box is in the window
            abbreviationFocused = true
            model.focusAbbreviation = false
        }
    }

    private func bind<T>(_ path: WritableKeyPath<Snippet, T>) -> Binding<T> {
        Binding(get: { (model.library.snippet(id) ?? Snippet(id: id))[keyPath: path] },
                set: { value in model.library.updateSnippet(id) { $0[keyPath: path] = value } })
    }
}

/// The snippet's text. AppKit's text view, for two things SwiftUI's lacks on macOS 14: leaving
/// what's typed alone (no smart quotes, and none of macOS's own replacements), and putting a
/// variable in at the cursor.
private struct SnippetTextEditor: NSViewRepresentable {
    @Binding var text: String
    let handle: Handle

    @MainActor
    final class Handle: ObservableObject {
        fileprivate weak var view: NSTextView?

        func insert(_ text: String) {
            guard let view else { return }
            view.window?.makeFirstResponder(view)
            view.insertText(text, replacementRange: view.selectedRange())
        }
    }

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeNSView(context: Context) -> NSScrollView {
        let scroll = NSTextView.scrollableTextView()
        scroll.drawsBackground = false
        scroll.autohidesScrollers = true
        guard let view = scroll.documentView as? NSTextView else { return scroll }
        view.delegate = context.coordinator
        view.isRichText = false
        view.allowsUndo = true
        view.drawsBackground = false
        view.font = .systemFont(ofSize: 13)
        view.textContainerInset = NSSize(width: 2, height: 4)
        view.isAutomaticQuoteSubstitutionEnabled = false
        view.isAutomaticDashSubstitutionEnabled = false
        view.isAutomaticTextReplacementEnabled = false
        view.isAutomaticSpellingCorrectionEnabled = false
        view.isAutomaticLinkDetectionEnabled = false
        view.setAccessibilityLabel("Text")
        view.string = text
        handle.view = view
        return scroll
    }

    func updateNSView(_ scroll: NSScrollView, context: Context) {
        context.coordinator.onChange = { text = $0 }
        if let view = scroll.documentView as? NSTextView, !view.hasMarkedText(), view.string != text { view.string = text }
    }

    @MainActor
    final class Coordinator: NSObject, NSTextViewDelegate {
        var onChange: (String) -> Void = { _ in }

        func textDidChange(_ notification: Notification) {
            if let view = notification.object as? NSTextView { onChange(view.string) }
        }
    }
}

// MARK: - A group

private struct GroupEditor: View {
    @ObservedObject var model: TypemarkModel
    let id: Int
    @State private var apps = ""
    @State private var confirmDelete = false

    var body: some View {
        let count = model.library.group(id)?.snippets.count ?? 0
        Form {
            Section {
                TextField("Name", text: Binding(get: { model.library.group(id)?.name ?? "" }, set: { name in model.library.updateGroup(id) { $0.name = name } }))
                Toggle("Its snippets expand", isOn: Binding(get: { model.library.group(id)?.enabled ?? true }, set: { on in model.library.updateGroup(id) { $0.enabled = on } }))
            }
            Section {
                TextEditor(text: $apps)
                    .font(.system(size: 12.5))
                    .frame(height: 90)
                    .onChange(of: apps) { model.library.updateGroup(id) { $0.onlyIn = TypemarkSettings.apps(from: apps) } }
            } header: {
                Text("Only in these apps")
            } footer: {
                Text("One app name per line, as it appears in the Dock (or its bundle ID). Empty: every app.")
                    .font(.callout).foregroundStyle(.secondary)
            }
            Section {
                Button("Delete Group…", role: .destructive) { confirmDelete = true }
            }
        }
        .formStyle(.grouped)
        .onAppear { apps = model.library.group(id)?.onlyIn.joined(separator: "\n") ?? "" }
        .confirmationDialog("Delete this group?", isPresented: $confirmDelete) {
            Button("Delete the Group and Its \(count) Snippet\(count == 1 ? "" : "s")", role: .destructive) { model.library.deleteGroup(id) }
        }
    }
}
