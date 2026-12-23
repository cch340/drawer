#if DEBUG
import AppKit
import CryptoKit
import Security
import Sparkle

/// `--debug-update`: finds, downloads, checks and installs an update with no windows, saying yes to
/// everything, and prints each step. Only in an app made for it (`scripts/check-updater.sh`), with
/// its own bundle ID and list of versions, so the real Drawer is never replaced.
@MainActor
final class UpdaterCheck: NSObject, SPUUserDriver {
    private static var running: UpdaterCheck?
    private var updater: SPUUpdater?

    /// A history and a Keychain service of its own, in the folder `check-updater.sh` names in Info.plist.
    /// The Keychain may not ask: what would be a password box is an error here.
    private static func sampleStore() throws -> (store: ClipStore, keys: HistoryKey) {
        guard let folder = Bundle.main.object(forInfoDictionaryKey: "DrawerCheckFolder") as? String else { exit(2) }
        SecKeychainSetUserInteractionAllowed(false)
        let history = URL(fileURLWithPath: folder).appendingPathComponent("history/history.db")
        let keys = HistoryKey(service: "local.drawer.updatecheck", history: history)
        return (try ClipStore(url: history, key: try keys.load()), keys)
    }

    /// The new version, opened by Sparkle with no flags: writes down whether it could read the clip
    /// the old one kept. False in any other app.
    static func runAsNewVersion() -> Bool {
        guard !CommandLine.arguments.contains("--debug-update"),
              let folder = Bundle.main.object(forInfoDictionaryKey: "DrawerCheckFolder") as? String,
              Bundle.main.bundleIdentifier == "local.drawer.updatecheck" else { return false }
        var said: String
        do {
            let (store, keys) = try sampleStore()
            said = store.list(limit: 1).first?.text ?? "no clip"
            said += FileManager.default.fileExists(atPath: keys.handoverURL.path) ? "\nfile left" : "\nfile gone"
            _ = try keys.load() // the next launch, with no file
            keys.handOver(SymmetricKey(size: .bits256)) // one that isn't the history's
            let right = ClipStore.opens(keys.history, with: try keys.load()) == true
            said += right && !FileManager.default.fileExists(atPath: keys.handoverURL.path) ? "\nwrong key ignored" : "\nWRONG KEY TAKEN"
            said += "\nopens again\n\(keys.accounts().count) keys"
        } catch {
            said = "FAILED: \(error.localizedDescription)"
        }
        try? said.write(toFile: folder + "/opened", atomically: true, encoding: .utf8)
        return true
    }

    static func run() {
        guard Updater.isConfigured, Bundle.main.bundleIdentifier != "local.cropmark" else {
            print("only in the app scripts/check-updater.sh makes")
            exit(2)
        }
        let app = NSApplication.shared
        app.setActivationPolicy(.prohibited)
        let check = UpdaterCheck()
        running = check
        do {
            let (store, keys) = try sampleStore()
            _ = try store.add(.text("kept by the old version"))
            if Bundle.main.object(forInfoDictionaryKey: "DrawerCheckNoHandover") == nil {
                // As AppDelegate does.
                NotificationCenter.default.addObserver(forName: NSApplication.willTerminateNotification, object: nil, queue: .main) { _ in
                    MainActor.assumeIsolated { if Updater.shared.isRelaunching { store.handOverKey(keys) } }
                }
            }
        } catch { say("FAILED to make a history: \(error.localizedDescription)"); exit(1) }
        let updater = SPUUpdater(hostBundle: .main, applicationBundle: .main, userDriver: check, delegate: Updater.shared)
        check.updater = updater
        do { try updater.start() } catch { say("FAILED to start: \(error.localizedDescription)"); exit(1) }
        updater.checkForUpdates()
        Task { try? await Task.sleep(for: .seconds(30)); say("FAILED: timed out"); exit(1) }
        app.run()
    }

    private static func say(_ line: String) {
        print(line)
        fflush(stdout)
    }

    private static func fail(_ error: any Error) {
        let e = error as NSError
        let under = (e.userInfo[NSUnderlyingErrorKey] as? NSError)?.localizedDescription ?? ""
        say("REFUSED \(e.code): \(e.localizedDescription) \(under)")
        exit(1)
    }

    func show(_ request: SPUUpdatePermissionRequest) async -> SUUpdatePermissionResponse {
        SUUpdatePermissionResponse(automaticUpdateChecks: false, sendSystemProfile: false)
    }
    func showUserInitiatedUpdateCheck(cancellation: @escaping () -> Void) { Self.say("checking") }
    func showUpdateFound(with appcastItem: SUAppcastItem, state: SPUUserUpdateState) async -> SPUUserUpdateChoice {
        Self.say("found \(appcastItem.displayVersionString)")
        return .install
    }
    func showUpdateReleaseNotes(with downloadData: SPUDownloadData) {}
    func showUpdateReleaseNotesFailedToDownloadWithError(_ error: any Error) {}
    func showUpdateNotFoundWithError(_ error: any Error, acknowledgement: @escaping () -> Void) {
        Self.say("up to date")
        exit(0)
    }
    func showUpdaterError(_ error: any Error, acknowledgement: @escaping () -> Void) { Self.fail(error) }
    func showDownloadInitiated(cancellation: @escaping () -> Void) { Self.say("downloading") }
    func showDownloadDidReceiveExpectedContentLength(_ expectedContentLength: UInt64) {}
    func showDownloadDidReceiveData(ofLength length: UInt64) {}
    func showDownloadDidStartExtractingUpdate() { Self.say("unpacking") }
    func showExtractionReceivedProgress(_ progress: Double) {}
    func showReadyToInstallAndRelaunch() async -> SPUUserUpdateChoice {
        Self.say("installing")
        return .install
    }
    func showInstallingUpdate(withApplicationTerminated applicationTerminated: Bool, retryTerminatingApplication: @escaping () -> Void) {}
    func showUpdateInstalledAndRelaunched(_ relaunched: Bool, acknowledgement: @escaping () -> Void) { acknowledgement() }
    func dismissUpdateInstallation() {}
    func showUpdateInFocus() {}
}
#endif
