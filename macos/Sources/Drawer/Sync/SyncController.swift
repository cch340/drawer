import AppKit
import Combine
import CryptoKit
import IOKit
import SystemConfiguration

/// When a sync runs, and what Settings › Sync shows. A port of the Windows app's `sync/runner.rs`.
/// Google is asked in the background, one job at a time; everything that touches the snippets and
/// settings happens here, on the main actor, so nothing changes under it.
@MainActor
final class SyncController: ObservableObject {
    /// What sync reads and changes: the real tools, or the checks' own.
    struct Tools {
        /// nil: the snippets here can't be read, so nothing may sync.
        var local: @MainActor () -> SyncLocal?
        /// Puts these in; what's nil or missing stays.
        var apply: @MainActor (SnippetLibrary?, [String: JSONValue]) -> Void
        /// Everything sync may change, written now.
        var save: @MainActor () throws -> Void
        /// Leaves this device's id with the settings: see `marker`.
        var mark: @MainActor (String) -> Void = { _ in }
    }

    /// What the page shows.
    enum View: Equatable {
        /// This copy was built without Drawer's registration at Google.
        case cantSync
        case off
        case waiting
        case found(device: String, synced: UInt64, joining: SyncJoining)
        case on(busy: Bool)
        case signIn
    }

    /// A device in "Your devices".
    struct Listed: Equatable {
        var name: String
        var here = false
        var mac: Bool
        var synced: UInt64
    }

    private struct Connected: Sendable {
        var session: GoogleSession
        var account: String
        var fetched: GoogleSession.Fetched
    }

    private enum Phase {
        case off
        /// The browser is open, at this address.
        case waiting(String)
        /// Signed in, and there's something in Drive already: the person says whether to join.
        case found(Connected, SyncJoining)
        case on
        /// Google wants the person to sign in again.
        case signIn
    }

    /// Another device's file, as last read.
    private struct Other: Codable, Equatable {
        var device: SyncDevice
        var synced: UInt64
        var left: Bool
    }

    /// What's kept between starts, in `state.json`. (A field added later has to be optional.)
    private struct Saved: Codable, Equatable {
        var state = SyncState()
        var account = ""
        /// The last sync that worked, in Unix milliseconds.
        var last: UInt64 = 0
        /// The files as last read, so only changed ones are read again.
        var read: [GoogleSession.Place] = []
        /// By file.
        var others: [String: Other] = [:]
        /// This Mac's file, and when it was written.
        var file: GoogleSession.Place?
        var written: UInt64 = 0
        /// Which Mac this is: see `load`.
        var machine: String?
    }

    /// Changes here are looked for this long after the first of them.
    private static let look: Duration = .seconds(2)
    /// A change is sent this long after the last one.
    private static let settle: Duration = .seconds(5)
    private static let every: Duration = .seconds(5 * 60)
    private static let retry: Duration = .seconds(2 * 60)
    /// This Mac's file is written this often even without changes, so the others show when it synced.
    private static let sayHello: UInt64 = 15 * 60 * 1000
    private static let newer = "Another of your devices has a newer Drawer. Update Drawer here to keep syncing."
    /// In the settings, so a state that's older than them (or they than it) is noticed.
    private static let marker = "syncDevice"

    /// `~/Library/Application Support/Drawer/Sync`. nil: nothing is kept (the harness).
    private let folder: URL?
    private let service: GoogleService?
    /// Locks the sign-in on disk.
    private let key: SymmetricKey?
    private let tools: Tools?
    private let machine: String?
    /// Opens the browser; the checks' is their own.
    var open: @MainActor (URL) -> Bool = { NSWorkspace.shared.open($0) }

    @Published private var phase: Phase = .off
    @Published private(set) var busy = false
    /// The last thing that failed, for the page.
    @Published private(set) var problem: String?
    private var saved = Saved() { willSet { objectWillChange.send() } }
    private var session: GoogleSession?
    /// The job that's running; an answer to another one is too late.
    private var job = 0
    private var working: Task<Void, Never>?
    /// What's being written: it counts as unsent until it's there.
    private var writing = false
    private var looking: Task<Void, Never>?
    private var waiting: Task<Void, Never>?
    private var subscriptions: Set<AnyCancellable> = []

    init(folder: URL? = nil, service: GoogleService? = nil, key: SymmetricKey? = nil, tools: Tools? = nil, machine: String? = nil) {
        self.folder = folder
        self.service = service
        self.key = key
        self.tools = tools
        self.machine = machine
        load()
    }

    /// Sync over the real tools, as it was when Drawer last ran.
    static func live(typemark: TypemarkController, clipmark: ClipmarkController?) -> SyncController {
        let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first ?? URL(fileURLWithPath: NSTemporaryDirectory())
        let tools = Tools(
            local: { typemark.hasLibrary ? SyncLocal(library: typemark.model.library, settings: SyncSettings.gather()) : nil },
            apply: { library, settings in
                if let library { typemark.model.library = library }
                SyncSettings.apply(settings, clips: clipmark?.store.unpinnedCount ?? 0)
            },
            save: { try typemark.saveNow() },
            mark: { UserDefaults.standard.set($0, forKey: marker) })
        let sync = SyncController(folder: support.appendingPathComponent("Drawer/Sync"), service: .inApp(), key: clipmark?.store.key(for: "Drawer sync"),
                                  tools: tools, machine: thisMachine)
        // What's in a file that's gone or damaged isn't deleted: it comes back from the others.
        if !typemark.foundLibrary { sync.saved.state.forgetSnippets() }
        if UserDefaults.standard.string(forKey: marker) != sync.saved.state.device.id { sync.saved.state.forgetSettings() }
        sync.watch(typemark)
        return sync
    }

    private func watch(_ typemark: TypemarkController) {
        // Nothing that changes a setting knows about sync; all of them are in UserDefaults.
        NotificationCenter.default.publisher(for: UserDefaults.didChangeNotification)
            .receive(on: DispatchQueue.main)
            .sink { [weak self] _ in MainActor.assumeIsolated { self?.changed() } }
            .store(in: &subscriptions)
        typemark.model.$library.dropFirst()
            .sink { [weak self] _ in MainActor.assumeIsolated { self?.changed() } }
            .store(in: &subscriptions)
        changed()
        syncIn(.zero)
    }

    /// Before Drawer quits: what changed last gets the time it was changed.
    func finish() {
        guard isConnected else { return }
        noteChanges()
    }

    // MARK: - What's kept

    private func load() {
        guard let folder, service != nil, let data = try? Data(contentsOf: folder.appendingPathComponent("state.json")),
              let kept = try? JSONDecoder().decode(Saved.self, from: data) else { return }
        saved = kept
        if let refresh = readSignIn(), let service {
            session = GoogleSession(service, refresh: refresh)
            phase = .on
        } else {
            phase = .signIn
        }
        // Moved here from another Mac, by Migration Assistant or a backup. That one may go on
        // syncing, and two devices must never write the same file: this is a new one.
        if let machine, let before = saved.machine, before != machine {
            saved.state.device.id = Self.newID()
            saved.state.device.name = Self.computerName
            saved.state.dirty = true
            (saved.file, saved.read, saved.written) = (nil, [], 0)
            tools?.mark(saved.state.device.id)
        }
        saved.machine = machine
    }

    private func readSignIn() -> String? {
        guard let folder, let key, let sealed = try? Data(contentsOf: folder.appendingPathComponent("google.dat")),
              let box = try? AES.GCM.SealedBox(combined: sealed), let text = try? AES.GCM.open(box, using: key) else { return nil }
        return String(data: text, encoding: .utf8)
    }

    private func keep() throws {
        guard let folder else { return }
        var saved = saved
        if writing { saved.state.dirty = true }
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try JSONEncoder().encode(saved).write(to: folder.appendingPathComponent("state.json"), options: .atomic)
    }

    private func keepOrSay() {
        do { try keep() } catch { problem = "Couldn't save what's synced: \(error.localizedDescription)" }
    }

    private var copies: SyncCopies? { folder.map { SyncCopies(folder: $0.appendingPathComponent("Copies")) } }

    // MARK: - Jobs

    /// Runs `work` in the background; `then` gets what it brought, unless another job started since.
    private func start<T: Sendable>(_ work: @escaping @Sendable () async throws -> T, then: @escaping @MainActor (Result<T, SyncTrouble>) -> Void) {
        job += 1
        busy = true
        let mine = job
        working = Task { [weak self] in
            let result: Result<T, SyncTrouble>
            do {
                result = .success(try await work())
            } catch {
                result = .failure(error as? SyncTrouble ?? .other(error.localizedDescription))
            }
            guard let self, self.job == mine else { return }
            self.busy = false
            then(result)
        }
    }

    /// The running job's answer isn't wanted any more.
    private func dropJob() {
        job += 1
        busy = false
        working?.cancel()
        unsent()
    }

    private func unsent() {
        if writing { saved.state.dirty = true }
        writing = false
    }

    // MARK: - The buttons

    /// Connect…, or Sign In… when Google wants that again.
    func connect() {
        guard let service else { return }
        dropJob()
        problem = nil
        guard key != nil else {
            problem = "Couldn't sign in: Drawer locks the sign-in with its key in the Keychain, and can't read that. Quit Drawer and open it again."
            return
        }
        let signIn: GoogleSignIn
        do { signIn = try GoogleSignIn(service) } catch {
            problem = "Couldn't sign in: the browser couldn't come back to Drawer (\(error.localizedDescription))."
            return
        }
        phase = .waiting(signIn.address)
        openBrowser()
        start({
            let session = try await signIn.wait()
            return Connected(session: session, account: try await session.account(), fetched: try await session.fetch(known: []))
        }, then: { [weak self] in self?.answered($0) })
    }

    func openBrowser() {
        guard case .waiting(let address) = phase, let url = URL(string: address) else { return }
        if !open(url) { problem = "Couldn't open your browser." }
    }

    /// Stops waiting for the browser, or doesn't join. Nothing, once it syncs.
    func cancel() {
        switch phase { case .waiting, .found: break; default: return }
        dropJob()
        phase = saved.state.device.id.isEmpty ? .off : .signIn
    }

    /// Start Syncing.
    func join() {
        if case .found(let connected, _) = phase { join(connected) }
    }

    func syncNow() { fetch() }

    func setSnippets(_ on: Bool) { saved.state.syncSnippets(on); choiceChanged() }
    func setSettings(_ on: Bool) { saved.state.syncSettings(on); choiceChanged() }

    private func choiceChanged() {
        keepOrSay()
        // One that's running started with the old choice; another follows it.
        if busy { syncAgain = true } else { syncIn(.zero) }
    }

    private var syncAgain = false

    /// Goes back to the copy made at `at`.
    func restore(_ at: UInt64) {
        guard let copies, let tools, let copy = copies.all.first(where: { $0.at == at }), let here = tools.local() else { return }
        // Changes made a moment ago keep their own time.
        saved.state.record(here, now: Self.now, newID: Self.newID)
        do {
            try copies.add(here, why: "Before you went back to an earlier version.", now: Self.now)
        } catch {
            problem = "Couldn't keep a copy of what's here, so nothing was restored: \(error.localizedDescription)"
            return
        }
        tools.apply(copy.snippets, copy.settings)
        do { try tools.save() } catch { problem = "Couldn't save what was restored: \(error.localizedDescription)" }
        if let now = tools.local() { saved.state.record(now, now: Self.now, newID: Self.newID) }
        choiceChanged()
    }

    func disconnect(delete: Bool) {
        let session = session
        dropJob()
        if delete, let session, case .on = phase {
            start({ try await session.deleteAll() }, then: { [weak self] result in
                switch result {
                case .success: self?.forget()
                case .failure(let why): self?.failed("Couldn't delete the copy in Google Drive", why)
                }
            })
            return
        }
        // The others no longer list it. If that doesn't get through, they show when it last synced.
        if let session, let place = saved.file {
            var file = SyncFile(device: saved.state.device, synced: Self.now, doc: saved.state.doc)
            file.left = true
            Task { [file] in _ = try? await session.write(file, over: place) }
        }
        forget()
    }

    /// Signed out, on this Mac only (see `GoogleDrive.swift`). The snippets, settings and copies stay.
    private func forget() {
        (session, problem) = (nil, nil)
        saved = Saved(machine: machine)
        phase = .off
        looking?.cancel()
        waiting?.cancel()
        (looking, waiting, syncAgain) = (nil, nil, false)
        guard let folder else { return }
        for name in ["google.dat", "state.json"] {
            let file = folder.appendingPathComponent(name)
            guard FileManager.default.fileExists(atPath: file.path) else { continue }
            do { try FileManager.default.removeItem(at: file) } catch { problem = "Couldn't delete \(file.path): \(error.localizedDescription)" }
        }
    }

    // MARK: - Signing in

    private func answered(_ result: Result<Connected, SyncTrouble>) {
        switch result {
        case .success(let connected): signedIn(connected)
        case .failure(let why):
            phase = saved.state.device.id.isEmpty ? .off : .signIn
            problem = switch why {
            case .cancelled: nil
            case .signIn: "Couldn't sign in: Google didn't accept it. Try again."
            case .newer: Self.newer
            case .other(let why): "Couldn't sign in: \(why)."
            }
        }
    }

    private func signedIn(_ connected: Connected) {
        // Signed in again, to the same account: it goes on where it was.
        if !saved.state.device.id.isEmpty, saved.account == connected.account { return join(connected) }
        // Another account than before: this Mac leaves that one, whatever is chosen next.
        forget()
        let docs = connected.fetched.files.map(\.file.doc)
        guard docs.contains(where: { !$0.isEmpty }) else { return join(connected) }
        guard let here = tools?.local() else {
            problem = Self.unreadable
            return
        }
        phase = .found(connected, SyncState().preview(here, others: docs))
    }

    private static let unreadable = "The snippets on this Mac can't be read, so nothing syncs. Settings › Typemark says why."

    /// Starts syncing with this account.
    private func join(_ connected: Connected) {
        if saved.state.device.id.isEmpty {
            saved.state = SyncState(device: SyncDevice(id: Self.newID(), name: Self.computerName, platform: "mac"))
        }
        saved.account = connected.account
        if let folder {
            do {
                guard let key, let sealed = try AES.GCM.seal(Data(connected.session.refresh.utf8), using: key).combined else { throw CocoaError(.fileWriteUnknown) }
                try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
                let file = folder.appendingPathComponent("google.dat")
                try sealed.write(to: file, options: .atomic)
                try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: file.path)
            } catch {
                phase = .off
                problem = "Couldn't keep the sign-in: \(error.localizedDescription)"
                return
            }
        }
        session = connected.session
        phase = .on
        problem = nil
        tools?.mark(saved.state.device.id)
        take(connected.fetched)
    }

    // MARK: - Syncing

    private func fetch() {
        guard case .on = phase, !busy, let session else { return }
        waiting?.cancel()
        let known = saved.read
        start({ try await session.fetch(known: known) }, then: { [weak self] result in
            switch result {
            case .success(let fetched): self?.take(fetched)
            case .failure(let why): self?.failed("Couldn't sync", why)
            }
        })
    }

    private func failed(_ what: String, _ why: SyncTrouble) {
        syncAgain = false
        syncIn(Self.retry)
        switch why {
        case .signIn:
            phase = .signIn
            problem = nil
        case .newer: problem = Self.newer
        case .cancelled: problem = nil
        case .other(let why): problem = "\(what): \(why). Your changes are kept, and Drawer tries again in a few minutes."
        }
    }

    /// The other devices' files are here: does the sync, then writes this Mac's.
    private func take(_ fetched: GoogleSession.Fetched) {
        let there = Set(fetched.present.map(\.id))
        saved.others = saved.others.filter { there.contains($0.key) }
        if let file = saved.file, !there.contains(file.id) { saved.file = nil }
        for (place, file) in fetched.files {
            // This Mac's own, written without the answer reaching it. It may hold changes from
            // before the state here was lost, so it's read like the others.
            if file.device.id == saved.state.device.id {
                saved.file = saved.file ?? place
            } else {
                saved.others[place.id] = Other(device: file.device, synced: file.synced, left: file.left)
            }
        }
        do {
            guard try apply(fetched.files.map(\.file.doc)) else {
                syncIn(Self.retry)
                problem = Self.unreadable
                return
            }
        } catch {
            // Not read, as far as the next sync knows.
            syncIn(Self.retry)
            problem = "Couldn't save what came from your other devices: \(error.localizedDescription)"
            return
        }
        saved.read = fetched.present
        let now = Self.now
        if saved.state.dirty || saved.file == nil || now >= saved.written + Self.sayHello { write(now) } else { synced() }
    }

    private func write(_ now: UInt64) {
        guard let session else { return }
        let place = saved.file
        let file = SyncFile(device: saved.state.device, synced: now, doc: saved.state.doc)
        saved.state.dirty = false
        writing = true
        keepOrSay()
        start({ try await session.write(file, over: place) }, then: { [weak self] result in
            guard let self else { return }
            switch result {
            case .success(let place):
                self.writing = false
                // Its own file isn't read again.
                self.saved.read.removeAll { $0.id == place.id }
                self.saved.read.append(place)
                self.saved.file = place
                self.saved.written = Self.now
                self.synced()
            case .failure(let why):
                self.unsent()
                self.failed("Couldn't sync", why)
            }
        })
    }

    private func synced() {
        saved.last = Self.now
        problem = nil
        syncIn(syncAgain ? .zero : saved.state.dirty ? Self.settle : Self.every)
        syncAgain = false
        keepOrSay()
    }

    /// One sync of what's here. An error leaves the snippets and settings to be done again: see
    /// `SyncEngine.swift` for the order. False: the snippets here can't be read.
    private func apply(_ docs: [SyncDoc]) throws -> Bool {
        guard let tools, let here = tools.local() else { return false }
        let before = saved.state
        let now = Self.now
        let plan = saved.state.sync(here, others: docs, now: now, newID: Self.newID)
        if !plan.isEmpty {
            do {
                try copies?.add(here, why: why(plan), now: now)
                try keep()
            } catch {
                saved.state = before
                throw error
            }
            tools.apply(plan.library, plan.settings)
        }
        try tools.save()
        if let here = tools.local() { saved.state.done(here) }
        try keep()
        return true
    }

    /// What a copy is from before: "Before Desk PC changed 2 snippets."
    private func why(_ plan: SyncPlan) -> String {
        if saved.last == 0 { return "Before sync was turned on." }
        let names = saved.others.values.filter { plan.from.contains($0.device.id) }.map(\.device.name)
        let what = switch (plan.snippetsChanged, plan.settings.isEmpty) {
        case (0, true): "your snippet groups"
        case (0, false): "your settings"
        case (let n, true): Self.counted(n, "snippet")
        case (let n, false): "\(Self.counted(n, "snippet")) and your settings"
        }
        return "Before \(names.count == 1 ? names[0] : "your other devices") changed \(what)."
    }

    // MARK: - When

    private var isConnected: Bool {
        switch phase { case .on, .signIn: true; default: false }
    }

    /// Something changed in Drawer; most of it doesn't sync.
    private func changed() {
        guard isConnected, looking == nil else { return }
        looking = Task { [weak self] in
            try? await Task.sleep(for: Self.look)
            guard !Task.isCancelled, let self else { return }
            self.looking = nil
            self.noteChanges()
        }
    }

    /// Notes what changed here, to send once it settles.
    func noteChanges() {
        guard isConnected, let here = tools?.local() else { return }
        let wasDirty = saved.state.dirty
        saved.state.dirty = false
        saved.state.record(here, now: Self.now, newID: Self.newID)
        if saved.state.dirty {
            keepOrSay()
            syncIn(Self.settle)
        }
        saved.state.dirty = saved.state.dirty || wasDirty
    }

    private func syncIn(_ time: Duration) {
        waiting?.cancel()
        guard case .on = phase else { return }
        waiting = Task { [weak self] in
            // (The clock goes on while the Mac sleeps, so it syncs soon after waking.)
            try? await Task.sleep(for: time, tolerance: time / 10, clock: .continuous)
            guard !Task.isCancelled else { return }
            self?.fetch() // nothing while one runs: that one plans the next
        }
    }

    // MARK: - For the page

    var view: View {
        switch phase {
        case .off: service == nil ? .cantSync : .off
        case .waiting: .waiting
        case .found(let connected, let joining):
            connected.fetched.files.map(\.file).max { $0.synced < $1.synced }
                .map { .found(device: $0.device.name, synced: $0.synced, joining: joining) } ?? .off
        case .on: .on(busy: busy)
        case .signIn: .signIn
        }
    }

    var account: String { saved.account }
    var last: UInt64 { saved.last }
    var hasUnsent: Bool { saved.state.dirty }
    var snippetsOn: Bool { !saved.state.snippetsOff }
    var settingsOn: Bool { !saved.state.settingsOff }
    /// Where the browser goes, for the checks.
    var address: String? { if case .waiting(let address) = phase { address } else { nil } }

    /// "5 snippets in 1 group."
    var snippetsHere: String {
        guard let library = tools?.local()?.library else { return "" }
        return "\(Self.counted(library.all.count, "snippet")) in \(Self.counted(library.groups.count, "group"))."
    }

    /// This Mac, then the others, the one that synced last first.
    var devices: [Listed] {
        [Listed(name: saved.state.device.name, here: true, mac: true, synced: saved.last)]
            + saved.others.values.filter { !$0.left }.map { Listed(name: $0.device.name, mac: $0.device.platform == "mac", synced: $0.synced) }
            .sorted { $0.synced > $1.synced }
    }

    /// The copies there are, newest first: when, and before what.
    var versions: [(at: UInt64, why: String)] {
        guard let copies else { return pretendVersions }
        return copies.all.map { ($0.at, $0.why) }
    }

    nonisolated static func counted(_ n: Int, _ what: String) -> String { "\(n) \(what)\(n == 1 ? "" : "s")" }

    // MARK: - This Mac

    static var now: UInt64 { UInt64(max(nowMs(), 0)) }
    private static func newID() -> String { (0..<16).map { _ in String(format: "%02x", UInt8.random(in: .min ... .max)) }.joined() }
    private static var computerName: String { SCDynamicStoreCopyComputerName(nil, nil) as String? ?? "Mac" }

    /// Told apart from another Mac by its hardware; this never leaves it.
    private static let thisMachine: String? = {
        let entry = IOServiceGetMatchingService(kIOMainPortDefault, IOServiceMatching("IOPlatformExpertDevice"))
        guard entry != 0 else { return nil }
        defer { IOObjectRelease(entry) }
        return IORegistryEntryCreateCFProperty(entry, kIOPlatformUUIDKey as CFString, kCFAllocatorDefault, 0)?.takeRetainedValue() as? String
    }()

    // MARK: - The harness

    private var pretendVersions: [(at: UInt64, why: String)] = []

    /// The harness's `--sync`: the page in this state, over samples. Nothing signs in or syncs.
    static func pretend(_ state: String, _ library: SnippetLibrary) -> SyncController? {
        let tools = Tools(local: { SyncLocal(library: library) }, apply: { _, _ in }, save: {})
        let service = GoogleService(id: "", secret: "")
        let sync = SyncController(service: service, tools: tools)
        sync.open = { _ in true }
        let minute: UInt64 = 60_000, day = 24 * 60 * minute, now = Self.now
        let pc = SyncDevice(id: "p", name: "Desk PC", platform: "windows")
        sync.saved.state = SyncState(device: SyncDevice(id: "m", name: "MacBook Air", platform: "mac"))
        (sync.saved.account, sync.saved.last) = ("alex@example.com", now - 2 * minute)
        sync.saved.others = ["f": Other(device: pc, synced: now - 10 * minute, left: false)]
        sync.pretendVersions = [(now, "Before Desk PC changed 2 snippets."), (now - day, "Before Desk PC changed your settings."), (now - 3 * day, "Before sync was turned on.")]
        switch state {
        case "off": sync.phase = .off
        case "waiting": sync.phase = .waiting("")
        case "found":
            let place = GoogleSession.Place(id: "f", modified: "")
            let fetched = GoogleSession.Fetched(present: [place], files: [(place, SyncFile(device: pc, synced: now - 10 * minute, doc: SyncDoc()))])
            sync.phase = .found(Connected(session: GoogleSession(service, refresh: ""), account: "", fetched: fetched),
                                SyncJoining(synced: 24, here: 6, after: 29, replaced: [";addr"]))
        case "on", "syncing", "failed", "leaving", "versions": sync.phase = .on
        case "again": sync.phase = .signIn
        default: return nil
        }
        sync.busy = state == "syncing"
        if state == "failed" { sync.problem = "Couldn't sync: there's no connection to Google. Your changes are kept, and Drawer tries again in a few minutes." }
        return sync
    }
}
