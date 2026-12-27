import SwiftUI

/// Settings › Sync: connecting to Google Drive, what syncs, the person's devices and the earlier
/// versions. What it shows is `SyncController`'s.
struct SyncSettingsView: View {
    @ObservedObject var sync: SyncController
    /// The harness's `--sync leaving|versions`.
    static var debugState: String?
    @State private var leaving = false
    @State private var showsVersions = false
    /// "2 minutes ago" goes on while the page is open.
    @State private var now = SyncController.now

    var body: some View {
        Form {
            switch sync.view {
            case .cantSync:
                Section {
                    Text("This copy was built from source without Drawer's registration at Google, so it can't sync.").foregroundStyle(.secondary)
                }
            case .off:
                Section {
                    LabeledContent {
                        Button("Connect…") { sync.connect() }.buttonStyle(.borderedProminent).tint(Brand.accent)
                    } label: {
                        SyncLabel("Google Drive", "Your browser opens to sign in. There's nothing to install.", symbol: "cloud")
                    }
                    problem
                } header: {
                    Text("Keep your snippets and settings the same on all your devices")
                }
                whatSyncs
            case .waiting:
                Section {
                    LabeledContent {
                        HStack {
                            Button("Open Again") { sync.openBrowser() }
                            Button("Cancel") { sync.cancel() }
                        }
                    } label: {
                        SyncLabel("Finish in your browser", "Sign in to Google and choose Allow, then come back here.", symbol: "cloud")
                    }
                    problem
                } header: {
                    Text("Keep your snippets and settings the same on all your devices")
                }
                whatSyncs
            case .found(let device, let synced, let joining):
                found(device, synced, joining)
            case .on(let busy):
                Section {
                    LabeledContent {
                        HStack {
                            Button("Sync Now") { sync.syncNow() }.disabled(busy)
                            Button("Disconnect…") { leaving = true }
                        }
                    } label: {
                        SyncLabel(busy ? "Syncing…" : sync.problem == nil ? "In sync" : "Not in sync", about, symbol: "cloud")
                    }
                    problem
                }
                connected
            case .signIn:
                Section {
                    LabeledContent {
                        HStack {
                            Button("Sign In…") { sync.connect() }.buttonStyle(.borderedProminent).tint(Brand.accent)
                            Button("Disconnect…") { leaving = true }
                        }
                    } label: {
                        SyncLabel("Sign in again to keep syncing", "Google needs you to sign in again. Nothing is lost: your changes here sync as soon as you do.",
                                  symbol: "exclamationmark.triangle")
                    }
                    problem
                }
                connected
            }
        }
        .formStyle(.grouped)
        .frame(width: formWidth)
        .fixedSize(horizontal: false, vertical: true)
        .confirmationDialog("Disconnect this Mac?", isPresented: $leaving) {
            Button("Disconnect") { sync.disconnect(delete: false) }
            // Deleting needs Google.
            if case .on = sync.view {
                Button("Disconnect and Delete the Copy in Google Drive", role: .destructive) { sync.disconnect(delete: true) }
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Your snippets and settings stay here. Your other devices go on syncing, and one that still syncs puts its own copy back in Google Drive.")
        }
        .sheet(isPresented: $showsVersions) { SyncVersions(sync: sync) }
        .onReceive(Timer.publish(every: 30, tolerance: 5, on: .main, in: .common).autoconnect()) { _ in now = SyncController.now }
        .onAppear {
            now = SyncController.now
            if Self.debugState == "leaving" { leaving = true }
            if Self.debugState == "versions" { showsVersions = true }
        }
    }

    private var about: String {
        "\(sync.account)." + (sync.last == 0 ? "" : " Last synced \(syncAgo(sync.last, now: now)).")
    }

    @ViewBuilder private var problem: some View {
        if let problem = sync.problem {
            Text(problem).font(.callout).foregroundStyle(.orange).fixedSize(horizontal: false, vertical: true)
        }
    }

    private var whatSyncs: some View {
        Section {
            SyncLabel("On all your devices", "Snippets, appearance, the tools' options, and shortcuts between Macs.", symbol: "arrow.triangle.2.circlepath")
            SyncLabel("Only on this Mac", "Clipboard history, permissions, Open at login, folders, and which tools are on.", symbol: "house")
        } header: {
            Text("What syncs")
        } footer: {
            footnote("Drawer gets a hidden folder of its own in your Google Drive and can't see your other files. The copy there isn't locked with a password, so don't keep passwords in snippets.")
        }
    }

    private func found(_ device: String, _ synced: UInt64, _ joining: SyncJoining) -> some View {
        Section {
            ForEach(joining.rows, id: \.title) { SyncLabel($0.title, $0.detail, symbol: $0.symbol) }
        } header: {
            VStack(alignment: .leading, spacing: 2) {
                Text("Found your other device")
                Text("\(device) synced \(syncAgo(synced, now: now)). This is what happens on this Mac:").font(.callout).fontWeight(.regular).foregroundStyle(.secondary)
            }
        } footer: {
            HStack {
                Spacer()
                Button("Cancel") { sync.cancel() }
                Button("Start Syncing") { sync.join() }.buttonStyle(.borderedProminent).tint(Brand.accent)
            }
            .padding(.top, 6)
        }
    }

    @ViewBuilder private var connected: some View {
        Section("What syncs") {
            Toggle(isOn: Binding(get: { sync.snippetsOn }, set: { sync.setSnippets($0) })) {
                SyncLabel("Snippets", sync.snippetsHere, symbol: DrawerTool.typemark.symbol)
            }
            .tint(Brand.accent)
            Toggle(isOn: Binding(get: { sync.settingsOn }, set: { sync.setSettings($0) })) {
                SyncLabel("Settings", "Appearance and the tools' options, and shortcuts between Macs.", symbol: "slider.horizontal.3")
            }
            .tint(Brand.accent)
        }
        Section("Your devices") {
            ForEach(Array(sync.devices.enumerated()), id: \.offset) { _, device in
                SyncLabel(device.here ? "\(device.name) (this Mac)" : device.name, device.synced == 0 ? "Not synced yet" : "Synced \(syncAgo(device.synced, now: now))",
                          symbol: device.mac ? "laptopcomputer" : "desktopcomputer")
            }
        }
        Section {
            LabeledContent {
                Button("Restore…") { showsVersions = true }
            } label: {
                SyncLabel("Earlier versions", "Drawer keeps a copy on this Mac before sync changes anything.", symbol: "clock.arrow.circlepath")
            }
        } footer: {
            footnote("The copy in Google Drive isn't locked with a password, so don't keep passwords in snippets.")
        }
    }

    private func footnote(_ text: String) -> some View {
        Text(text).font(.callout).foregroundStyle(.secondary).frame(maxWidth: .infinity, alignment: .leading)
    }
}

extension SyncJoining {
    /// What joining does here, for Settings and the welcome window.
    var rows: [(title: String, detail: String, symbol: String)] {
        [("Snippets", snippets, DrawerTool.typemark.symbol),
         ("Settings", "The synced ones replace the ones on this Mac.", "slider.horizontal.3"),
         ("A copy first", "What's on this Mac now is saved, and you can restore it later.", "clock.arrow.circlepath")]
    }

    private var snippets: String {
        let j = self
        if j.here == 0 { return "\(SyncController.counted(j.synced, "synced snippet")) come\(j.synced == 1 ? "s" : "") to this Mac." }
        let sum = "\(j.synced) synced and \(j.here) here become \(j.after)."
        return switch j.replaced.count {
        case 0: sum
        case 1: "\(sum) \(j.replaced[0]) is on both with different text, so the synced one is used."
        default: "\(sum) \(j.replaced.count) are on both with different text, so the synced ones are used."
        }
    }
}

/// A line with an icon, a title and a description.
private struct SyncLabel: View {
    let title: String
    let detail: String
    let symbol: String

    init(_ title: String, _ detail: String, symbol: String) {
        self.title = title
        self.detail = detail
        self.symbol = symbol
    }

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: symbol).font(.system(size: 15)).foregroundStyle(.secondary).frame(width: 22).accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                Text(detail).font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
        }
        .controlInTheMiddle()
    }
}

extension View {
    /// For a form row's label of several lines: its button or switch goes in the middle of the row.
    /// A form lines those up with the label's first line of text.
    func controlInTheMiddle() -> some View {
        // From a line's baseline to the middle of its capitals, at the size of a control's text.
        alignmentGuide(.firstTextBaseline) { $0[VerticalAlignment.center] + 4.5 }
    }
}

/// Earlier Versions: the copies kept before sync changed something.
private struct SyncVersions: View {
    let sync: SyncController
    @Environment(\.dismiss) private var dismiss
    @State private var versions: [(at: UInt64, why: String)] = []

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            VStack(alignment: .leading, spacing: 4) {
                Text("Earlier versions").font(.headline)
                Text("Restoring counts as your newest change, so your other devices get it too. Copies are kept for 30 days.")
                    .font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
            .padding([.horizontal, .top], 20)
            Form {
                if versions.isEmpty {
                    Text("There are none yet.").foregroundStyle(.secondary)
                }
                ForEach(versions, id: \.at) { version in
                    LabeledContent {
                        Button("Restore") { sync.restore(version.at); dismiss() }
                    } label: {
                        SyncLabel(syncWhen(version.at), version.why, symbol: "clock.arrow.circlepath")
                    }
                }
            }
            .formStyle(.grouped)
            HStack {
                Spacer()
                Button("Done") { dismiss() }.keyboardShortcut(.defaultAction)
            }
            .padding([.horizontal, .bottom], 20)
        }
        .frame(width: 520, height: 400)
        .onAppear { versions = sync.versions }
    }
}

/// "2 minutes ago".
func syncAgo(_ then: UInt64, now: UInt64) -> String {
    let minutes = Int((now > then ? now - then : 0) / 60_000)
    func of(_ n: Int, _ what: String) -> String { "\(n) \(what)\(n == 1 ? "" : "s") ago" }
    return switch minutes {
    case 0: "just now"
    case ..<60: of(minutes, "minute")
    case ..<1440: of(minutes / 60, "hour")
    default: of(minutes / 1440, "day")
    }
}

/// "Today, 14:05".
private func syncWhen(_ at: UInt64) -> String {
    let format = DateFormatter()
    format.locale = Locale(identifier: "en_GB") // Drawer's texts are in English
    format.dateStyle = .long
    format.timeStyle = .short
    format.doesRelativeDateFormatting = true
    return format.string(from: Date(timeIntervalSince1970: Double(at) / 1000)).replacingOccurrences(of: " at ", with: ", ")
}
