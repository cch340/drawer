import AppKit
import AVFoundation

/// Screenmark's settings, kept in UserDefaults under `screenmark.*`. The bar shown before a
/// recording changes most of them, so the next recording starts as the last one did. Its
/// shortcuts are with the others in `Preferences.shortcuts`.
@MainActor
final class ScreenmarkSettings: ObservableObject {
    static let shared = ScreenmarkSettings()
    static let fpsChoices = [30, 60]
    static let countdownChoices = [0, 3, 5]
    private let defaults = UserDefaults.standard

    @Published var fps: Int { didSet { defaults.set(fps, forKey: "screenmark.fps") } }
    @Published var computerSound: Bool { didSet { defaults.set(computerSound, forKey: "screenmark.computerSound") } }
    @Published var microphone: Bool {
        didSet {
            defaults.set(microphone, forKey: "screenmark.microphone")
            if microphone, !oldValue { ask(.audio) { $0.microphone = false } }
        }
    }
    /// The camera in a round picture on the screen.
    @Published var camera: Bool {
        didSet {
            defaults.set(camera, forKey: "screenmark.camera")
            if camera, !oldValue { ask(.video) { $0.camera = false } }
        }
    }
    /// The pointer in the video.
    @Published var pointer: Bool { didSet { defaults.set(pointer, forKey: "screenmark.pointer") } }
    /// Rings around clicks.
    @Published var clicks: Bool { didSet { defaults.set(clicks, forKey: "screenmark.clicks") } }
    /// Shortcuts as they're pressed (never what's typed). Noticing them needs Accessibility.
    @Published var keys: Bool {
        didSet {
            defaults.set(keys, forKey: "screenmark.keys")
            if keys, !oldValue, isApp, !AXIsProcessTrusted() {
                Task { @MainActor in
                    self.keys = false
                    Permission.askForAccessibility("Screenmark can show the shortcuts you press, like ⌘C, only with this permission. What you type is never shown or kept.")
                }
            }
        }
    }
    /// Keep the pointer and clicks beside the video instead of in it, for the editor.
    @Published var polish: Bool { didSet { defaults.set(polish, forKey: "screenmark.polish") } }
    /// Seconds counted down before a recording starts.
    @Published var countdown: Int { didSet { defaults.set(countdown, forKey: "screenmark.countdown") } }
    @Published var saveFolderPath: String { didSet { defaults.set(saveFolderPath, forKey: "screenmark.saveFolder") } }

    var saveFolder: URL { URL(fileURLWithPath: saveFolderPath, isDirectory: true) }

    /// `Movies/Screen Recordings`.
    static var defaultSaveFolder: String {
        let movies = FileManager.default.urls(for: .moviesDirectory, in: .userDomainMask).first?.path ?? NSHomeDirectory() + "/Movies"
        return movies + "/Screen Recordings"
    }

    private init() {
        func bool(_ key: String, _ standard: Bool) -> Bool { UserDefaults.standard.object(forKey: "screenmark." + key) as? Bool ?? standard }
        fps = Self.tidiedFps(defaults.object(forKey: "screenmark.fps") as? Int)
        computerSound = bool("computerSound", true)
        microphone = bool("microphone", false)
        camera = bool("camera", false)
        pointer = bool("pointer", true)
        clicks = bool("clicks", true)
        keys = bool("keys", false)
        polish = bool("polish", false)
        countdown = Self.tidiedCountdown(defaults.object(forKey: "screenmark.countdown") as? Int)
        saveFolderPath = defaults.string(forKey: "screenmark.saveFolder") ?? Self.defaultSaveFolder
    }

    static func tidiedFps(_ n: Int?) -> Int { n.flatMap { fpsChoices.contains($0) ? $0 : nil } ?? 60 }
    static func tidiedCountdown(_ n: Int?) -> Int { n.flatMap { countdownChoices.contains($0) ? $0 : nil } ?? 3 }

    // MARK: - Microphone and camera

    /// The harness has no usage texts, and macOS ends a process that asks without them.
    private var isApp: Bool { Bundle.main.bundleIdentifier != nil }

    /// Whether the microphone or camera can be used, asking macOS the first time.
    static func isAllowed(_ kind: AVMediaType) async -> Bool {
        switch AVCaptureDevice.authorizationStatus(for: kind) {
        case .authorized: true
        case .notDetermined: await AVCaptureDevice.requestAccess(for: kind)
        default: false
        }
    }

    private func ask(_ kind: AVMediaType, refused: @escaping @MainActor (ScreenmarkSettings) -> Void) {
        guard isApp else { return }
        Task { @MainActor in
            let known = AVCaptureDevice.authorizationStatus(for: kind) != .notDetermined
            guard await !Self.isAllowed(kind) else { return }
            refused(self)
            if known { Self.explain(kind) } // the first time, they've just said no themselves
        }
    }

    /// macOS asks only once: after that it's System Settings.
    private static func explain(_ kind: AVMediaType) {
        let name = kind == .audio ? "Microphone" : "Camera"
        NSApp.comeForward()
        let alert = NSAlert()
        alert.messageText = "\(name) permission needed"
        alert.informativeText = "Turn on Drawer in System Settings → Privacy & Security → \(name), then try again."
        alert.addButton(withTitle: "Open System Settings")
        alert.addButton(withTitle: "Not Now").keyEquivalent = "\u{1b}"
        if alert.runModal() == .alertFirstButtonReturn,
           let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_\(name)") {
            NSWorkspace.shared.open(url)
        }
    }
}
