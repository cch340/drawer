#if DEBUG
import AppKit
import Sparkle

/// `--debug-update`: finds, downloads, checks and installs an update with no windows, saying yes to
/// everything, and prints each step. Only in an app made for it (`scripts/check-updater.sh`), with
/// its own bundle ID and list of versions, so the real Drawer is never replaced.
@MainActor
final class UpdaterCheck: NSObject, SPUUserDriver {
    private static var running: UpdaterCheck?
    private var updater: SPUUpdater?

    static func run() {
        guard Updater.isConfigured, Bundle.main.bundleIdentifier != "local.cropmark" else {
            print("only in the app scripts/check-updater.sh makes")
            exit(2)
        }
        let app = NSApplication.shared
        app.setActivationPolicy(.prohibited)
        let check = UpdaterCheck()
        running = check
        let updater = SPUUpdater(hostBundle: .main, applicationBundle: .main, userDriver: check, delegate: nil)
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
