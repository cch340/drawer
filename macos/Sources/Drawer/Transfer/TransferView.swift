import AppKit
import SwiftUI
import UniformTypeIdentifiers

/// Settings › General's Export… and Import…, for moving to another device.
struct TransferSection: View {
    enum Sheet: Identifiable {
        case export
        case open(Data)
        var id: Int { if case .export = self { 0 } else { 1 } }
    }

    /// The harness's `--transfer export|import|windows|password`: the sheet to open with.
    static var debugSheet: String?

    @State private var sheet: Sheet?
    /// What the last export or import did.
    @State private var notice: (text: String, failed: Bool)?

    private static let type = UTType(filenameExtension: TransferFile.fileExtension) ?? .data

    var body: some View {
        Section {
            LabeledContent {
                HStack {
                    Button("Export…") { sheet = .export }
                    Button("Import…", action: openFile)
                }
            } label: {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Move to another device")
                    Text("Save your settings, snippets and clips in one file, and open it in Drawer there.")
                        .font(.callout).foregroundStyle(.secondary)
                }
            }
            if let notice {
                Text(notice.text)
                    .font(.callout)
                    .foregroundStyle(notice.failed ? AnyShapeStyle(.orange) : AnyShapeStyle(.secondary))
            }
        }
        .sheet(item: $sheet) { sheet in
            switch sheet {
            case .export: ExportSheet(type: Self.type) { notice = ($0, false) }
            case .open(let data): ImportSheet(data: data) { notice = ($0, false) }
            }
        }
        .onAppear(perform: openDebugSheet)
    }

    /// Asks for an exported file and reads it; nil when none was chosen. The welcome window's too.
    static func chooseFile() throws -> Data? {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [Self.type]
        panel.message = "A .\(TransferFile.fileExtension) file exported from Drawer on another device"
        panel.prompt = "Open"
        guard panel.runModal() == .OK, let url = panel.url else { return nil }
        let data = try Data(contentsOf: url)
        if !TransferFile.isSealed(data) { _ = try TransferFile.decode(data) }
        return data
    }

    private func openFile() {
        do {
            guard let data = try Self.chooseFile() else { return }
            notice = nil
            sheet = .open(data)
        } catch {
            notice = (error.localizedDescription, true)
        }
    }

    private func openDebugSheet() {
        guard let name = Self.debugSheet else { return }
        Self.debugSheet = nil
        if name == "export" { sheet = .export } else if let data = Self.sampleFile(name) { sheet = .open(data) }
    }

    /// The harness's file to import: its own samples, as a Mac, `windows` or `password` one.
    static func sampleFile(_ name: String) -> Data? {
        var file = Transfer.gather([.settings, .snippets, .kept, .history], typemark: SettingsWindowController.typemark,
                                   store: SettingsWindowController.clipmark?.store)
        if name == "windows" { // another system, with one clip and one tool that differ
            file.platform = "windows"
            file.settings?.mac = nil
            file.settings?.tools = ["cropmark": true, "clipmark": true, "typemark": true]
            file.clips?.append(SavedClip(kind: "text", text: "Copied on the PC", created: file.exported, used: file.exported))
        }
        return try? file.encoded(password: name == "password" ? "sample password" : nil)
    }
}

/// A part of the file, with what it holds.
private struct PartToggle: View {
    let title: String
    let detail: String
    let part: TransferParts
    @Binding var parts: TransferParts
    var available = true

    var body: some View {
        Toggle(isOn: Binding(get: { available && parts.contains(part) },
                             set: { if $0 { parts.insert(part) } else { parts.remove(part) } })) {
            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                Text(detail).font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
        }
        .tint(Brand.accent)
        .disabled(!available)
    }
}

private func counted(_ n: Int, _ what: String) -> String { "\(n) \(what)\(n == 1 ? "" : "s")" }

private struct ExportSheet: View {
    let type: UTType
    let done: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var parts: TransferParts = [.settings, .snippets]
    @State private var password = ""
    @State private var repeated = ""
    /// Unpinned clips that can go in the file.
    @State private var unpinned = 0
    @State private var problem: String?
    @State private var working = false

    private let typemark = SettingsWindowController.typemark
    private let store = SettingsWindowController.clipmark?.store
    private static let shortest = 8

    /// Why it can't be exported yet, once there's something to say.
    private var passwordProblem: String? {
        if password.isEmpty { return parts.needsPassword ? "Clips can hold anything you copied, so they need a password." : nil }
        if password.count < Self.shortest { return "Use at least \(Self.shortest) characters." }
        return password == repeated ? nil : "Type the same password twice."
    }

    var body: some View {
        VStack(spacing: 0) {
            Form {
                Section("What to export") {
                    PartToggle(title: "Settings", detail: "Appearance, tools and their options, shortcuts", part: .settings, parts: $parts)
                    PartToggle(title: "Snippets", detail: counted(typemark?.model.library.all.count ?? 0, "snippet"),
                               part: .snippets, parts: $parts, available: typemark?.hasLibrary == true)
                    PartToggle(title: "Pinned clips and collections", detail: "Text and images, not copied files", part: .kept, parts: $parts,
                               available: store != nil)
                    PartToggle(title: "The rest of the clipboard history", detail: "\(counted(unpinned, "clip")), without copied files",
                               part: .history, parts: $parts, available: store != nil)
                }
                Section {
                    SecureField("Password", text: $password)
                    SecureField("Repeat it", text: $repeated).disabled(password.isEmpty)
                } footer: {
                    Text(problem ?? passwordProblem ?? (password.isEmpty
                        ? "Optional here. Without one, anyone with the file can read it."
                        : "You'll need it to import the file. It can't be recovered."))
                        .font(.callout)
                        .foregroundStyle(problem == nil ? AnyShapeStyle(.secondary) : AnyShapeStyle(.orange))
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
            .formStyle(.grouped)
            SheetButtons(title: "Export…", working: working, enabled: !parts.isEmpty && passwordProblem == nil, action: export)
        }
        .frame(width: 460)
        .fixedSize(horizontal: false, vertical: true)
        .onAppear { unpinned = store?.list(limit: .max).count { $0.collection == nil && !$0.pinned && $0.kind != .files } ?? 0 }
    }

    private func export() {
        let panel = NSSavePanel()
        panel.allowedContentTypes = [type]
        panel.nameFieldStringValue = "Drawer \(Date().formatted(.iso8601.year().month().day())).\(TransferFile.fileExtension)"
        guard panel.runModal() == .OK, let url = panel.url else { return }
        working = true
        problem = nil
        let file = Transfer.gather(parts, typemark: typemark, store: store)
        let secret = password.isEmpty ? nil : password
        Task {
            do {
                // Off the main thread: a password takes a moment, and images can be big.
                try await Task.detached { try file.encoded(password: secret).write(to: url, options: .atomic) }.value
                done("Exported to “\(url.lastPathComponent)”.")
                dismiss()
            } catch {
                problem = "Couldn't export: \(error.localizedDescription)"
                working = false
            }
        }
    }
}

/// What a file has, what to take from it, and Import. Settings' and the welcome window's.
struct ImportSheet: View {
    let data: Data
    let done: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var file: TransferFile?
    @State private var preview = Transfer.Preview()
    @State private var parts: TransferParts = []
    @State private var password = ""
    @State private var problem: String?
    @State private var working = false

    private let clipmark = SettingsWindowController.clipmark
    private let typemark = SettingsWindowController.typemark

    init(data: Data, done: @escaping (String) -> Void) {
        self.data = data
        self.done = done
    }

    /// What this Drawer can take from `file`.
    private func usable(_ file: TransferFile) -> TransferParts {
        var parts = file.parts
        if clipmark == nil { parts.subtract([.kept, .history]) }
        if typemark?.hasLibrary != true { parts.remove(.snippets) }
        return parts
    }

    var body: some View {
        VStack(spacing: 0) {
            Form {
                if let file { contents(file) } else { locked }
                if let problem {
                    Text(problem).font(.callout).foregroundStyle(.orange)
                }
            }
            .formStyle(.grouped)
            if let file {
                SheetButtons(title: "Import", working: working, enabled: !parts.isEmpty) { bringIn(file) }
            } else {
                SheetButtons(title: "Unlock", working: working, enabled: !password.isEmpty) { unlock(password) }
            }
        }
        .frame(width: 460)
        .fixedSize(horizontal: false, vertical: true)
        .onAppear { if !TransferFile.isSealed(data) { unlock(nil) } }
    }

    private var locked: some View {
        Section {
            SecureField("Password", text: $password)
        } header: {
            Text("This file is locked")
        } footer: {
            Text("The password it was exported with.").font(.callout).foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    @ViewBuilder
    private func contents(_ file: TransferFile) -> some View {
        let there = usable(file)
        let made = Date(timeIntervalSince1970: Double(file.exported) / 1000).formatted(date: .abbreviated, time: .shortened)
        Section {
            if file.parts.contains(.settings) {
                PartToggle(title: "Settings", detail: settingsDetail, part: .settings, parts: $parts)
            }
            if file.parts.contains(.snippets) {
                PartToggle(title: "Snippets", detail: "\(preview.newSnippets) new, added to yours",
                           part: .snippets, parts: $parts, available: there.contains(.snippets))
            }
            if file.parts.contains(.kept) {
                PartToggle(title: "Pinned clips and collections",
                           detail: "\(counted(preview.newPinned, "new pinned clip")), \(counted(preview.newCollections, "new collection"))",
                           part: .kept, parts: $parts, available: there.contains(.kept))
            }
            if file.parts.contains(.history) {
                PartToggle(title: "The rest of the clipboard history", detail: counted(preview.newHistory, "new clip"),
                           part: .history, parts: $parts, available: there.contains(.history))
            }
        } header: {
            VStack(alignment: .leading, spacing: 2) {
                Text("Will be imported")
                Text("From \(file.platform == "windows" ? "Windows" : "a Mac"), exported \(made)")
                    .font(.callout).fontWeight(.regular).foregroundStyle(.secondary)
            }
        }
        let leftOut = Transfer.leftOut(file, parts, preview)
        if !leftOut.isEmpty {
            Section("Won't be imported") {
                ForEach(leftOut) { note in
                    VStack(alignment: .leading, spacing: 2) {
                        Text(note.title)
                        Text(note.why).font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                    }
                }
            }
        }
    }

    private var settingsDetail: String {
        var text = "Replaces the ones here."
        if !preview.turnsOn.isEmpty { text += " Turns on \(preview.turnsOn.formatted())." }
        if !preview.turnsOff.isEmpty { text += " Turns off \(preview.turnsOff.formatted())." }
        return text
    }

    private func unlock(_ password: String?) {
        working = true
        problem = nil
        let data = data
        Task {
            do {
                let opened = try await Task.detached { try TransferFile.decode(data, password: password) }.value
                parts = usable(opened)
                preview = Transfer.preview(opened, typemark: typemark, store: clipmark?.store)
                file = opened
            } catch {
                problem = error.localizedDescription
            }
            working = false
        }
    }

    private func bringIn(_ file: TransferFile) {
        do {
            done(try Transfer.apply(file, parts, typemark: typemark, clipmark: clipmark).message)
            dismiss()
        } catch {
            problem = "Couldn't import: \(error.localizedDescription) Nothing was changed."
        }
    }
}

/// Cancel and the sheet's one action.
private struct SheetButtons: View {
    let title: String
    let working: Bool
    let enabled: Bool
    let action: () -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        HStack {
            if working { ProgressView().controlSize(.small) }
            Spacer()
            Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
            Button(title, action: action).keyboardShortcut(.defaultAction).disabled(!enabled || working)
        }
        .padding([.horizontal, .bottom], 20)
        .padding(.top, 4)
    }
}
