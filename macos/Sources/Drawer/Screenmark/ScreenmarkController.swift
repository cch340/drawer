import AppKit
import AVFoundation
import SwiftUI
import UniformTypeIdentifiers

/// Screenmark: records the screen. From choosing an area to the finished file's panel:
///
/// 1. A shortcut or the menu shows the selection overlay; the full screen one skips it.
/// 2. The bar shows under the area with what to record. Record, Return or the shortcut again
///    starts the countdown, and the app that was in front gets the keyboard back.
/// 3. `ScreenRecorder` runs. Either of the start shortcuts stops it.
/// 4. The file is finished, then its panel opens in the corner, or the editor when it's to be
///    polished.
@MainActor
final class ScreenmarkController {
    /// One recording, from choosing its area to its file.
    private struct Session {
        let number: Int
        let screen: NSScreen
        let displayID: CGDirectDisplayID
        /// What's recorded, in points from the display's top left, and the video's size.
        let rect: CGRect
        let size: CGSize
        /// The same place in AppKit's global points.
        let area: NSRect
        var frame: NSWindow?
        var bar: KeyablePanel?
        var countdown: NSWindow?
        var recorder: ScreenRecorder?
        var effects: RecordingEffects?
        var camera: CameraBubble?
        var tracker: PointerTracker?
    }

    /// The menu is made again when a recording starts, pauses or ends.
    var onChange: () -> Void = {}
    let model = RecordingBarModel()
    private let settings = ScreenmarkSettings.shared
    /// False for the harness: nothing is recorded.
    private let live: Bool
    /// Whether the bar takes the keyboard. Not in the harness: what the person types would land in it.
    private let takesKeys: Bool
    private var session: Session?
    private var sessions = 0
    private var overlay: SelectionOverlayController?
    private var choosing = false
    private var counting: Task<Void, Never>?
    private var panel: NSPanel?
    /// Finished recordings waiting for a panel: one shows at a time.
    private var finished: [FinishedRecording] = []
    private var editors: [RecordingEditorController] = []
    private var compressors: [CompressController] = []
    /// Those still making a video, whose window may be closed already.
    private var compressing: [CompressModel] { compressors.map(\.model).filter { $0.part != nil } + closing }
    private var closing: [CompressModel] = []
    /// The app in front before Screenmark's own windows.
    private var before: NSRunningApplication?
    private var saving: Task<Void, Never>?
    private var cameraSwitch: Any?
    private var keyWindows: Any?
    /// Drawer's own windows in the recording that's running.
    private var included: Set<CGWindowID> = []

    init(live: Bool = true, takesKeys: Bool = true) {
        self.live = live
        self.takesKeys = live && takesKeys
        model.onRecord = { [weak self] in self?.record() }
        model.onCancel = { [weak self] in self?.cancel() }
        model.onChangeArea = { [weak self] in self?.cancel(); self?.chooseArea() }
        model.onPause = { [weak self] in self?.togglePause() }
        model.onStop = { [weak self] in self?.stop() }
        model.onDelete = { [weak self] in self?.stop(deleting: true) }
        // The camera opens as soon as it's switched on, to be put in place before recording.
        cameraSwitch = settings.$camera.dropFirst().sink { [weak self] on in
            MainActor.assumeIsolated { self?.updateCamera(on) }
        }
        // Settings or another window that captures show, opened while it records.
        keyWindows = NotificationCenter.default.publisher(for: NSWindow.didBecomeKeyNotification).sink { [weak self] _ in
            MainActor.assumeIsolated { self?.includeOwnWindows() }
        }
    }

    var isRecording: Bool { model.stage == .recording }
    var isPaused: Bool { model.isPaused }
    /// Whether quitting has to wait for a file.
    var isBusy: Bool { isRecording || model.stage == .saving || model.stage == .starting || !compressing.isEmpty }

    // MARK: - What Drawer uses

    /// Finishes recordings that were cut off when Drawer or the Mac stopped.
    func rescue() {
        let folder = settings.saveFolder
        Task {
            for (part, url) in RecordingFiles.cutOff(in: folder) {
                do {
                    finished.append(try await RecordingFiles.rescue(part, to: url))
                    showNext()
                } catch {
                    tell("Couldn't recover a recording", error.localizedDescription)
                }
            }
        }
    }

    /// Switched on or off in Settings. A recording that's running is saved.
    func setEnabled(_ on: Bool) {
        guard !on else { return }
        if isRecording { stop() } else { cancel() }
    }

    /// The start shortcuts: stop a recording that's running, hurry one along that isn't yet, or
    /// begin a new one. `delay` lets a just-clicked menu fade out.
    func startOrStop(fullScreen: Bool, delay: TimeInterval = 0) {
        if session != nil {
            switch model.stage {
            case .ready: record()
            case .counting: startRecorder()
            case .recording: stop()
            case .starting, .saving: break
            }
            return
        }
        guard !choosing, overlay == nil, CaptureController.ensurePermission() else { return }
        remember()
        guard fullScreen else { return chooseArea(delay: delay) }
        if let screen = NSScreen.underMouse { choose(CGRect(origin: .zero, size: screen.frame.size), on: screen) }
    }

    func togglePause() {
        guard isRecording, let session, let recorder = session.recorder else { return }
        let now = HostClock.now
        if model.isPaused {
            recorder.resume(at: now)
            session.tracker?.resume(at: now)
            model.timeline?.resume(at: now)
        } else {
            recorder.pause(at: now)
            session.tracker?.pause(at: now)
            model.timeline?.pause(at: now)
        }
        onChange()
    }

    /// Saves what's being recorded, for quitting. A video that's being compressed is given up.
    func finish() async {
        if model.stage == .starting { cancel() }
        if isRecording { stop() }
        for model in compressing { await model.finish() }
        await saving?.value
    }

    func openFolder() {
        do {
            try FileManager.default.createDirectory(at: settings.saveFolder, withIntermediateDirectories: true)
            NSWorkspace.shared.open(settings.saveFolder)
        } catch {
            tell("Couldn't open the recordings folder", error.localizedDescription)
        }
    }

    /// Asks for a video to edit.
    func chooseFile() {
        if let url = ask("Edit a Recording", "Edit", [.mpeg4Movie, .quickTimeMovie]) { edit(url) }
    }

    /// Asks for a video to make smaller.
    func chooseToCompress() {
        if let url = ask("Compress a Video", "Choose", [.mpeg4Movie, .quickTimeMovie, UTType("com.apple.m4v-video")].compactMap { $0 }) { compress(url) }
    }

    private func ask(_ title: String, _ prompt: String, _ types: [UTType]) -> URL? {
        NSApp.comeForward()
        let open = NSOpenPanel()
        open.title = title
        open.message = title
        open.prompt = prompt
        open.allowedContentTypes = types
        open.directoryURL = settings.saveFolder
        return open.runModal() == .OK ? open.url : nil
    }

    /// Opens the window that makes a video smaller.
    func compress(_ url: URL, then: (@MainActor (CompressController) -> Void)? = nil) {
        Task {
            do {
                let window = try await CompressController.open(url)
                window.onClose = { closed in
                    self.compressors.removeAll { $0 === closed }
                    // It takes a moment to end, which quitting waits for.
                    guard closed.model.part != nil else { return }
                    self.closing.append(closed.model)
                    Task {
                        await closed.model.finish()
                        self.closing.removeAll { $0 === closed.model }
                    }
                }
                window.model.onMade = { [weak window] made in
                    if !self.takesKeys { print("COMPRESSED \(made.bytes) of \(made.was ?? 0) bytes, \(made.size) \(made.url.path)") }
                    window?.close()
                    self.show(made)
                }
                compressors.append(window)
                window.present(quietly: !takesKeys)
                then?(window)
            } catch {
                tell("Couldn't open the video", error.localizedDescription)
            }
        }
    }

    func edit(_ url: URL, then: (@MainActor (RecordingEditorController) -> Void)? = nil) {
        Task {
            do {
                let editor = try await RecordingEditorController.open(url)
                editor.onClose = { closed in self.editors.removeAll { $0 === closed } }
                editor.onExported = { made in self.show(made) }
                editors.append(editor)
                editor.present(quietly: !takesKeys)
                then?(editor)
            } catch {
                tell("Couldn't open the recording", error.localizedDescription)
            }
        }
    }

    // MARK: - Choosing what to record

    private func tell(_ title: String, _ detail: String) {
        if !takesKeys { print("MESSAGE \(title): \(detail)") }
        Toast.show(title, detail: detail, symbol: "exclamationmark.triangle.fill", duration: 5)
    }

    private func remember() {
        let front = NSWorkspace.shared.frontmostApplication
        before = front?.processIdentifier == ProcessInfo.processInfo.processIdentifier ? nil : front
    }

    private func chooseArea(delay: TimeInterval = 0) {
        choosing = true
        Task {
            defer { choosing = false }
            if delay > 0 { try? await Task.sleep(for: .seconds(delay)) }
            guard let shots = await CaptureController.captureAllDisplays() else { return }
            let captures: [(NSScreen, CGImage)] = NSScreen.screens.compactMap { screen in
                shots.first { $0.displayID == screen.displayID }.map { (screen, $0.image) }
            }
            guard !captures.isEmpty else { return }
            let overlay = SelectionOverlayController(captures: captures, windowRects: CaptureController.onScreenWindowRects(),
                                                     hint: "Drag over what to record", wholeScreen: true) { result in
                self.overlay = nil
                self.before?.activate()
                if let result, let screen = NSScreen.screens.first(where: { $0.displayID == result.displayID }) { self.choose(result.rect, on: screen) }
            }
            self.overlay = overlay
            overlay.show()
        }
    }

    /// `rect` is what to record, in points from the screen's top left: shows the marks around it
    /// and the bar.
    func choose(_ rect: CGRect, on screen: NSScreen) {
        guard let displayID = screen.displayID else { return }
        guard let (rect, size) = ScreenRecorder.fit(rect, display: screen.frame.size, scale: screen.backingScaleFactor) else {
            return tell("That area is too small", "Choose one at least 32 pixels wide and high.")
        }
        closePanel()
        sessions += 1
        let area = NSRect(x: screen.frame.minX + rect.minX, y: screen.frame.maxY - rect.maxY, width: rect.width, height: rect.height)
        var session = Session(number: sessions, screen: screen, displayID: displayID, rect: rect, size: size, area: area)
        // None around a whole screen: they'd be on the next one.
        if rect.width < screen.frame.width - 2 || rect.height < screen.frame.height - 2 {
            let margin = CaptureAreaView.margin
            let frame = NSPanel.overScreen(area.insetBy(dx: -margin, dy: -margin), level: .floating, clickThrough: true)
            frame.contentView = CaptureAreaView()
            frame.orderFrontRegardless()
            session.frame = frame
        }
        let bar = NSPanel.overScreen(.zero, level: .screenSaver, clickThrough: false)
        bar.title = "Screenmark"
        bar.contentView = NSHostingView(rootView: RecordingBar(model: model))
        session.bar = bar
        self.session = session
        model.timeline = nil
        let keys = Preferences.shared.shortcuts
        model.stopKeys = (keys[.recordArea] ?? keys[.recordScreen])?.display
        setStage(.ready)
        updateCamera(settings.camera)
        guard takesKeys else { return }
        bar.makeKey()
        // The app that was in front may only just be coming back, which takes the keyboard.
        Task {
            try? await Task.sleep(for: .milliseconds(200))
            if self.session?.number == session.number, model.stage == .ready { bar.makeKey() }
        }
    }

    private func setStage(_ stage: RecordingStage) {
        model.stage = stage
        onChange()
        guard let session, let bar = session.bar, let host = bar.contentView else { return }
        // Its new contents decide its size, once SwiftUI has them.
        placeBar(bar, host, session)
        Task { self.placeBar(bar, host, session) }
    }

    private func placeBar(_ bar: NSPanel, _ host: NSView, _ session: Session) {
        host.layoutSubtreeIfNeeded()
        let size = host.fittingSize
        // The glass has 16 pt of room around it for its shadow.
        let at = RecordingBar.place(CGSize(width: size.width, height: size.height - 32), for: session.area, visible: session.screen.visibleFrame, gap: 26)
        bar.setFrame(NSRect(x: at.x, y: at.y - 16, width: size.width, height: size.height), display: true)
        if !bar.isVisible { bar.orderFrontRegardless() }
    }

    private func updateCamera(_ on: Bool) {
        guard var session else { return }
        guard [.ready, .starting].contains(model.stage) || !on else { return }
        if on, session.camera == nil {
            guard !live || AVCaptureDevice.authorizationStatus(for: .video) == .authorized else {
                // Asked for the first time. It opens once it's allowed.
                Task {
                    if await ScreenmarkSettings.isAllowed(.video) {
                        if settings.camera { updateCamera(true) }
                    } else if settings.camera {
                        settings.camera = false
                    }
                }
                return
            }
            session.camera = CameraBubble(area: session.area, sample: live ? nil : ScreenmarkSamples.face())
            if session.camera == nil { tell("The camera can't be used", "There's none, or another app has it.") }
        } else if !on {
            session.camera?.close()
            session.camera = nil
        }
        self.session = session
    }

    // MARK: - Recording

    private func record() {
        guard session != nil, model.stage == .ready else { return }
        giveKeyboardBack()
        guard settings.countdown > 0 else { return startRecorder() }
        count(from: settings.countdown)
    }

    /// The bar stays, but the keys go to the app that's being recorded.
    private func giveKeyboardBack() {
        guard takesKeys, let bar = session?.bar, bar.isKeyWindow else { return }
        bar.orderOut(nil)
        bar.orderFrontRegardless()
    }

    func count(from seconds: Int) {
        guard let area = session?.area else { return }
        setStage(.counting(seconds))
        let window = NSPanel.overScreen(NSRect(x: area.midX - 60, y: area.midY - 60, width: 120, height: 120), level: .screenSaver, clickThrough: true)
        window.contentView = NSHostingView(rootView: RecordingCountdown(model: model))
        window.orderFrontRegardless()
        session?.countdown = window
        guard live else { return }
        counting = Task {
            for left in stride(from: seconds - 1, through: 0, by: -1) {
                try? await Task.sleep(for: .seconds(1))
                guard !Task.isCancelled else { return }
                if left > 0 { model.stage = .counting(left) } else { startRecorder() }
            }
        }
    }

    private func startRecorder() {
        counting?.cancel()
        guard live, var session else { return }
        session.countdown?.orderOut(nil)
        session.countdown = nil
        self.session = session
        setStage(.starting)
        let number = session.number, settings = settings
        Task {
            // Not allowed (any more): it's left out rather than nothing being recorded.
            if settings.microphone, await !ScreenmarkSettings.isAllowed(.audio) {
                settings.microphone = false
                tell("Recording without the microphone", "Drawer isn't allowed to use it. See System Settings › Privacy & Security.")
            }
            guard self.session?.number == number, model.stage == .starting else { return }
            let marks = !settings.polish && (settings.clicks || settings.keys)
            session = self.session ?? session
            if marks { session.effects = RecordingEffects(area: session.area) }
            let own = Self.ownWindows(session)
            included = Set(own)
            let url = RecordingFiles.new(in: settings.saveFolder)
            let options = ScreenRecorder.Options(
                displayID: session.displayID, rect: session.rect, size: session.size, fps: settings.fps, pointer: settings.pointer && !settings.polish,
                computerSound: settings.computerSound, microphone: settings.microphone, ownWindows: own, url: url)
            let recorder = ScreenRecorder(options) {
                Task { @MainActor in if self.session?.number == number { self.stop() } }
            }
            session.recorder = recorder
            self.session = session
            do {
                try FileManager.default.createDirectory(at: settings.saveFolder, withIntermediateDirectories: true)
                let start = try await recorder.start()
                // Cancelled while it was starting.
                guard self.session?.number == number, model.stage == .starting else { return await recorder.discard() }
                began(at: start)
            } catch {
                guard self.session?.number == number else { return }
                closeSession()
                tell("Couldn't start recording", error.localizedDescription)
            }
        }
    }

    private static func ownWindows(_ session: Session) -> [CGWindowID] {
        [session.effects?.window, session.camera?.window].compactMap { $0.map { CGWindowID($0.windowNumber) } } + CaptureVisibility.windows
    }

    private func includeOwnWindows() {
        guard isRecording else { return }
        Task { // once the window is on the screen
            try? await Task.sleep(for: .milliseconds(50))
            guard isRecording, let session, let recorder = session.recorder else { return }
            let own = Self.ownWindows(session)
            // One that closed needn't be taken out.
            guard !included.isSuperset(of: own) else { return }
            included.formUnion(own)
            await recorder.include(own)
        }
    }

    private func began(at start: Double) {
        model.timeline = RecordingTimeline(start: start)
        let keys = Preferences.shared.shortcuts
        let own = [CommandID.recordArea, .recordScreen, .pauseRecording].compactMap { keys[$0] }
        if settings.polish, let session, let bounds = session.screen.displayID.map(CGDisplayBounds) {
            // The editor draws the pointer, rings and shortcuts, so none are on the screen now.
            let tracker = PointerTracker(area: session.rect.offsetBy(dx: bounds.minX, dy: bounds.minY), size: session.size, start: start)
            tracker.watch(keys: settings.keys, leavingOut: own)
            self.session?.tracker = tracker
        }
        session?.effects?.watch(clicks: settings.clicks, keys: settings.keys, leavingOut: own) { [weak self] in self?.isPaused ?? true }
        setStage(.recording)
        includeOwnWindows()
    }

    /// Ends the recording and finishes its file. `deleting`: throws it away instead.
    func stop(deleting: Bool = false) {
        guard isRecording, let session, let recorder = session.recorder else { return }
        let now = HostClock.now
        let track = session.tracker?.finish()
        // The marks go now: the picture is over.
        session.frame?.orderOut(nil)
        session.effects?.close()
        session.camera?.close()
        model.timeline = nil
        setStage(.saving)
        saving = Task {
            defer { showNext() }
            if deleting {
                await recorder.discard()
                return closeSession()
            }
            do {
                let report = try await recorder.stop(at: now)
                try track?.save(beside: recorder.options.url)
                let made = try await RecordingFiles.describe(recorder.options.url)
                closeSession()
                if let problem = report.problem {
                    tell("The recording ended early", problem)
                } else if report.late > report.frames / 10 {
                    tell("The recording may not be smooth", "This Mac couldn't keep up. Try 30 fps or a smaller area.")
                }
                finished.append(made)
            } catch {
                closeSession()
                tell("Couldn't save the recording", error.localizedDescription)
            }
        }
    }

    /// Gives up a recording that hasn't started.
    func cancel() {
        guard session != nil, model.stage != .recording, model.stage != .saving else { return }
        giveKeyboardBack()
        closeSession()
        showNext()
    }

    private func closeSession() {
        counting?.cancel()
        if let session {
            for window in [session.frame, session.bar, session.countdown] { window?.orderOut(nil) }
            session.effects?.close()
            session.camera?.close()
            _ = session.tracker?.finish()
        }
        session = nil
        model.stage = .ready
        model.timeline = nil
        onChange()
    }

    // MARK: - The finished recording

    /// One that was made to be polished has no pointer yet: it goes to the editor.
    private func showNext() {
        guard panel == nil, session == nil, !finished.isEmpty else { return }
        let next = finished.removeFirst()
        let toPolish = !next.rescued && RecordingTrack.load(beside: next.url) != nil
        if toPolish { edit(next.url) } else { show(next) }
    }

    func show(_ made: FinishedRecording) {
        closePanel()
        let view = RecordingPanel(
            finished: made,
            onCopy: { [weak self] in
                NSPasteboard.general.clearContents()
                if NSPasteboard.general.writeObjects([made.url as NSURL]) {
                    self?.closePanel(next: true)
                } else {
                    self?.tell("Couldn't copy the recording", "The clipboard didn't take it.")
                }
            },
            onEdit: { [weak self] in self?.closePanel(); self?.edit(made.url) },
            onPlay: { NSWorkspace.shared.open(made.url) },
            onShow: { NSWorkspace.shared.activateFileViewerSelecting([made.url]) },
            onDelete: { [weak self] in
                do {
                    try FileManager.default.trashItem(at: made.url, resultingItemURL: nil)
                    // What the pointer did in it is no use without it.
                    if !made.edited { try? FileManager.default.trashItem(at: RecordingTrack.file(beside: made.url), resultingItemURL: nil) }
                    self?.closePanel(next: true)
                } catch {
                    self?.tell("Couldn't delete the recording", error.localizedDescription)
                }
            },
            onClose: { [weak self] in self?.closePanel(next: true) })
        let host = NSHostingView(rootView: view)
        let size = host.fittingSize, visible = (NSScreen.underMouse ?? NSScreen.main)?.visibleFrame ?? .zero
        let panel = NSPanel.overScreen(NSRect(x: visible.maxX - size.width, y: visible.minY, width: size.width, height: size.height), level: .floating, clickThrough: false)
        panel.title = "Screenmark recording"
        panel.contentView = host
        panel.orderFrontRegardless()
        self.panel = panel
    }

    private func closePanel(next: Bool = false) {
        panel?.orderOut(nil)
        panel = nil
        if next { showNext() }
    }

    // MARK: - For the harness

    /// The bar as it is at `stage`, over a made-up area.
    func pretend(_ stage: RecordingStage, paused: Bool = false) {
        if case .counting(let n) = stage { return count(from: n) }
        if stage == .recording {
            model.timeline = RecordingTimeline(start: HostClock.now - 83)
            if paused { model.timeline?.pause(at: HostClock.now) }
        }
        setStage(stage)
    }

    var hasPanelForTesting: Bool { panel != nil }
    var editorForTesting: RecordingEditorController? { editors.first }
    var windowForTesting: NSWindow? { session?.bar ?? panel ?? editors.first?.window ?? compressors.first?.window }
}
