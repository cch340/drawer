import AppKit
import Combine
import Sparkle

/// Drawer's updates, through Sparkle: it reads the list of versions attached to the latest GitHub
/// release (`SUFeedURL` in Info.plist), and downloads and installs one only when the person says so.
/// Only a list and a download signed with the update key (`SUPublicEDKey`) are accepted.
///
/// Off in a copy without `SUFeedURL`: `build.sh` leaves it out of every build but a release's, so an
/// app built from source isn't replaced by one with another signature (which would lose its permissions).
@MainActor
final class Updater: NSObject, ObservableObject {
    static let shared = Updater()

    /// The version that's waiting, once a daily check has found one.
    @Published private(set) var available: String?
    @Published private(set) var canCheck = false
    @Published private(set) var isOn = false
    @Published private(set) var lastCheck: Date?
    /// Looks for a new version once a day. Sparkle asks the first time, and keeps the answer.
    @Published var checksDaily = false {
        didSet {
            guard let updater = controller?.updater, updater.automaticallyChecksForUpdates != checksDaily else { return }
            updater.automaticallyChecksForUpdates = checksDaily
        }
    }

    /// The welcome window's switch. Written even when it's off already: an answer is what stops
    /// Sparkle from asking.
    func choose(daily: Bool) {
        controller?.updater.automaticallyChecksForUpdates = daily
    }

    /// Quitting now is for an update that opens the new version by itself.
    private(set) var isRelaunching = false

    private var controller: SPUStandardUpdaterController?
    private var subscriptions: Set<AnyCancellable> = []

    static var isConfigured: Bool { Bundle.main.object(forInfoDictionaryKey: "SUFeedURL") != nil }

    func start() {
        guard Self.isConfigured, controller == nil else { return }
        let controller = SPUStandardUpdaterController(startingUpdater: true, updaterDelegate: self, userDriverDelegate: self)
        self.controller = controller
        isOn = true
        let updater = controller.updater
        updater.publisher(for: \.canCheckForUpdates)
            .sink { [weak self] can in MainActor.assumeIsolated { self?.canCheck = can } }
            .store(in: &subscriptions)
        updater.publisher(for: \.automaticallyChecksForUpdates)
            .sink { [weak self] on in
                MainActor.assumeIsolated { if self?.checksDaily != on { self?.checksDaily = on } }
            }
            .store(in: &subscriptions)
        updater.publisher(for: \.lastUpdateCheckDate)
            .sink { [weak self] date in MainActor.assumeIsolated { self?.lastCheck = date } }
            .store(in: &subscriptions)
    }

    /// Looks now, or brings the update that's waiting to the front.
    func check() {
        controller?.checkForUpdates(nil)
    }

    /// The harness: the menu and Settings as they are with updates on, and this version waiting.
    func pretend(available version: String?) {
        isOn = true
        canCheck = true
        checksDaily = true
        available = version
    }
}

extension Updater: SPUUpdaterDelegate {
    /// Sparkle asks about daily checks at the second launch. Not while the welcome window is
    /// waiting, which asks that itself (allowing Screen Recording reopens Drawer).
    @objc(updaterShouldPromptForPermissionToCheckForUpdates:)
    func updaterShouldPromptForPermissionToCheck(forUpdates updater: SPUUpdater) -> Bool {
        Preferences.shared.welcome == nil && UserDefaults.standard.bool(forKey: "SUHasLaunchedBefore")
    }

    func updaterWillRelaunchApplication(_ updater: SPUUpdater) {
        isRelaunching = true
    }

    func updater(_ updater: SPUUpdater, didAbortWithError error: any Error) {
        isRelaunching = false
    }

    func updater(_ updater: SPUUpdater, userDidMake choice: SPUUserUpdateChoice, forUpdate updateItem: SUAppcastItem, state: SPUUserUpdateState) {
        // Later keeps the menu item, so it's easy to come back to.
        available = choice == .dismiss ? updateItem.displayVersionString : nil
    }
}

extension Updater: @preconcurrency SPUStandardUserDriverDelegate {
    var supportsGentleScheduledUpdateReminders: Bool { true }

    /// A daily check never opens a window over what the person is doing. It adds a menu item and
    /// says so once; the window opens from there.
    func standardUserDriverShouldHandleShowingScheduledUpdate(_ update: SUAppcastItem, andInImmediateFocus immediateFocus: Bool) -> Bool {
        false
    }

    func standardUserDriverWillHandleShowingUpdate(_ handleShowingUpdate: Bool, forUpdate update: SUAppcastItem, state: SPUUserUpdateState) {
        guard !handleShowingUpdate, !state.userInitiated else { return }
        let version = update.displayVersionString
        guard available != version else { return } // said already
        available = version
        Toast.show("Drawer \(version) is available", detail: "Update from Drawer's menu, when it suits you.",
                   symbol: "arrow.down.circle.fill", duration: 5)
    }
}
