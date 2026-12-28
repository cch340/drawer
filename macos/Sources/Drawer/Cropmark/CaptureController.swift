import AppKit

/// Runs a capture from start to finish: permission check → grab screens →
/// (for area modes) selection overlay → editor, OCR or pin.
@MainActor
final class CaptureController {
    enum Mode { case area, fullScreen, text, lastArea, scrolling, fullPage }

    private var isCapturing = false
    private var overlay: SelectionOverlayController?
    private var editors: [EditorWindowController] = []
    private var pins: [PinWindowController] = []
    private var scrolling: ScrollingCaptureSession?

    /// The most recent area selection, for "Capture Last Area".
    private var lastArea: (displayID: CGDirectDisplayID, rect: CGRect)?

    var hasPins: Bool { !pins.isEmpty }

    /// `delay` lets a just-clicked menu fade out; `countdown` shows seconds ticking down first.
    func start(_ mode: Mode, delay: TimeInterval = 0, countdown: Int = 0) {
        guard !isCapturing, overlay == nil, scrolling == nil else { return }
        guard Self.ensurePermission() else { return }
        // Full page capture scrolls other apps, which needs Accessibility permission too.
        if mode == .fullPage, !FullPageCapture.ensurePermission() { return }
        isCapturing = true
        Task {
            if delay > 0 { try? await Task.sleep(for: .seconds(delay)) }
            for remaining in stride(from: countdown, to: 0, by: -1) {
                Toast.show("Capturing in \(remaining)…", symbol: "timer", duration: 0.8)
                try? await Task.sleep(for: .seconds(1))
            }
            await run(mode)
            isCapturing = false
        }
    }

    private func run(_ mode: Mode) async {
        guard let shots = await Self.captureAllDisplays() else { return }

        switch mode {
        case .fullScreen:
            guard let screen = NSScreen.underMouse,
                  let shot = shots.first(where: { $0.displayID == screen.displayID }) ?? shots.first
            else { return }
            deliver(shot.image, scale: screen.backingScaleFactor)

        case .area:
            showOverlay(shots: shots, hint: "Drag to select an area") { [weak self] result in
                self?.deliver(result.image, scale: result.scale)
            }

        case .text:
            showOverlay(shots: shots, hint: "Drag over the text to copy") { result in
                Task { await Self.copyText(in: result.image) }
            }

        case .scrolling:
            showOverlay(shots: shots, hint: "Select the area to scroll-capture") { [weak self] result in
                self?.startScrolling(displayID: result.displayID, rect: result.rect, scale: result.scale)
            }

        case .fullPage:
            showOverlay(shots: shots, hint: "Select the area to capture: Cropmark scrolls it for you") { [weak self] result in
                self?.startScrolling(displayID: result.displayID, rect: result.rect, scale: result.scale, auto: true)
            }

        case .lastArea:
            guard let last = lastArea,
                  let shot = shots.first(where: { $0.displayID == last.displayID })
            else {
                // Nothing remembered yet (or that display is gone): fall back to a normal selection.
                showOverlay(shots: shots, hint: "Drag to select an area") { [weak self] result in
                    self?.deliver(result.image, scale: result.scale)
                }
                return
            }
            let scale = CGFloat(shot.image.width) / max(CGDisplayBounds(last.displayID).width, 1)
            let pixels = CGRect(x: last.rect.minX * scale, y: last.rect.minY * scale,
                                width: last.rect.width * scale, height: last.rect.height * scale).integral
            guard let cropped = shot.image.cropping(to: pixels) else { return }
            deliver(cropped, scale: scale)
        }
    }

    static func captureAllDisplays() async -> [DisplayShot]? {
        var scales: [CGDirectDisplayID: CGFloat] = [:]
        for screen in NSScreen.screens {
            if let id = screen.displayID { scales[id] = screen.backingScaleFactor }
        }
        do {
            return try await ScreenCapturer.captureDisplays(scales: scales, own: CaptureVisibility.windows)
        } catch {
            showAlert(title: "Couldn't capture the screen",
                      message: "\(error.localizedDescription)\n\nIf you just granted Screen Recording permission, quit and reopen the app.")
            return nil
        }
    }

    private func showOverlay(shots: [DisplayShot], hint: String,
                             then handle: @escaping (SelectionOverlayController.Result) -> Void) {
        let captures: [(NSScreen, CGImage)] = NSScreen.screens.compactMap { screen in
            guard let shot = shots.first(where: { $0.displayID == screen.displayID }) else { return nil }
            return (screen, shot.image)
        }
        guard !captures.isEmpty else { return }
        let overlay = SelectionOverlayController(captures: captures, windowRects: Self.onScreenWindowRects(),
                                                 hint: hint) { [weak self] result in
            self?.overlay = nil
            guard let result else { return }
            self?.lastArea = (result.displayID, result.rect)
            handle(result)
        }
        self.overlay = overlay
        overlay.show()
    }

    /// Frames of normal app windows on screen (Drawer's too, if captures show them), front to back, in global top-left coordinates.
    static func onScreenWindowRects() -> [CGRect] {
        guard let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID)
                as? [[String: Any]] else { return [] }
        let ownPID = ProcessInfo.processInfo.processIdentifier, own = CaptureVisibility.windows
        return list.compactMap { info in
            guard (info[kCGWindowLayer as String] as? Int) == 0,
                  (info[kCGWindowOwnerPID as String] as? Int32) != ownPID || (info[kCGWindowNumber as String] as? CGWindowID).map(own.contains) == true,
                  (info[kCGWindowAlpha as String] as? Double ?? 1) > 0.01,
                  let bounds = info[kCGWindowBounds as String] as? NSDictionary,
                  let rect = CGRect(dictionaryRepresentation: bounds as CFDictionary),
                  rect.width >= 40, rect.height >= 40
            else { return nil }
            return rect
        }
    }

    /// For DebugHarness: shows the selection overlay on the screen under the mouse over a given image.
    func showOverlayForTesting(image: CGImage) {
        guard let id = (NSScreen.underMouse ?? NSScreen.main)?.displayID else { return }
        showOverlay(shots: [DisplayShot(displayID: id, image: image)], hint: "Drag to select an area") { result in
            print("SELECTED \(result.rect) -> \(result.image.width)x\(result.image.height) px")
        }
    }

    /// `auto`: full page capture, where Cropmark does the scrolling.
    func startScrolling(displayID: CGDirectDisplayID, rect: CGRect, scale: CGFloat, auto: Bool = false) {
        let session = ScrollingCaptureSession(displayID: displayID, rect: rect, scale: scale, auto: auto) { [weak self] image, scale in
            self?.scrolling = nil
            if let image { self?.deliver(image, scale: scale) }
        }
        scrolling = session
        session.start()
    }

    // MARK: - Results

    /// Hands a finished capture to whatever Settings → Capture → After capturing says.
    func deliver(_ image: CGImage, scale: CGFloat) {
        playShutter()
        let prefs = Preferences.shared
        switch prefs.afterCapture {
        case .editor:
            openEditor(image: image, scale: scale)
        case .pin:
            pin(image: image, scale: scale)
        case .copy:
            ImageExport.copyToClipboard(image, scale: scale)
            Toast.show("Copied screenshot", symbol: "doc.on.doc.fill")
        case .save, .copyAndSave:
            let copy = prefs.afterCapture == .copyAndSave
            if copy { ImageExport.copyToClipboard(image, scale: scale) }
            do {
                let url = try ImageExport.save(image, scale: scale, in: prefs.saveFolder)
                Toast.show(copy ? "Copied and saved" : "Saved to \(prefs.saveFolder.lastPathComponent)",
                           detail: url.lastPathComponent, symbol: "folder.fill")
            } catch {
                Toast.show("Couldn't save the screenshot", detail: error.localizedDescription,
                           symbol: "exclamationmark.triangle.fill")
            }
        }
    }

    private func playShutter() {
        guard Preferences.shared.playSound else { return }
        let path = "/System/Library/Components/CoreAudio.component/Contents/SharedSupport/SystemSounds/system/Screen Capture.aif"
        let sound = NSSound(contentsOfFile: path, byReference: true) ?? NSSound(named: "Tink")
        sound?.play()
    }

    /// `clip`: the image is Clipmark's, and Update Clip puts it back. A clip that's already open
    /// comes to the front instead.
    func openEditor(image: CGImage, scale: CGFloat, clip: EditorWindowController.ClipEdit? = nil) {
        if let clip, let open = editors.first(where: { $0.clipID == clip.id }) { return open.present() }
        let editor = EditorWindowController(image: image, scale: scale, clip: clip)
        editor.onClose = { [weak self] closed in
            self?.editors.removeAll { $0 === closed }
        }
        editor.onPin = { [weak self] image, scale in
            self?.pin(image: image, scale: scale)
        }
        editors.append(editor)
        editor.present()
    }

    func pin(image: CGImage, scale: CGFloat) {
        let pin = PinWindowController(image: image, scale: scale)
        pin.onClose = { [weak self] closed in
            self?.pins.removeAll { $0 === closed }
        }
        pins.append(pin)
        pin.present()
    }

    func closeAllPins() {
        for pin in pins { pin.close() }
    }

    /// OCR: copies QR/barcode contents if there are any, otherwise the text.
    static func copyText(in image: CGImage) async {
        let result = await TextRecognizer.recognize(image)
        if !result.codes.isEmpty {
            let payload = result.codes.joined(separator: "\n")
            ImageExport.copyToClipboard(text: payload)
            Toast.show(result.codes.count == 1 ? "Copied QR code" : "Copied \(result.codes.count) codes",
                       detail: payload, symbol: "qrcode")
        } else if !result.text.isEmpty {
            ImageExport.copyToClipboard(text: result.text)
            let lines = result.text.split(separator: "\n").count
            Toast.show("Copied text (\(lines) line\(lines == 1 ? "" : "s"))",
                       detail: result.text.replacingOccurrences(of: "\n", with: " "), symbol: "text.viewfinder")
        } else {
            Toast.show("No text found", detail: "Try selecting a larger area", symbol: "text.magnifyingglass")
        }
    }

    // MARK: - Permission

    /// Whether the screen can be seen, asking for the permission if not. Screenmark's too.
    static func ensurePermission() -> Bool {
        if ScreenCapturer.hasPermission { return true }

        // Ask macOS every time. The first time it shows its own prompt; after that it shows
        // nothing, but it puts this build (its current signature) in the list in System Settings.
        // Without this, a grant recorded for an earlier signature (Cropmark.app, a downloaded
        // build) stays in the list, switching it on doesn't cover this build, and the app never
        // appears to be allowed.
        let askedKey = "askedForScreenRecording"
        let firstTime = !UserDefaults.standard.bool(forKey: askedKey)
        UserDefaults.standard.set(true, forKey: askedKey)
        CGRequestScreenCaptureAccess()
        if firstTime { return false }

        NSApp.comeForward()
        let alert = NSAlert()
        alert.messageText = "Screen Recording permission needed"
        alert.informativeText = """
            Turn on Drawer in System Settings → Privacy & Security → Screen & System Audio Recording.

            Then quit and reopen Drawer. If it's already on and this keeps appearing, remove Drawer (and any Cropmark) from that list with the − button, then try again.
            """
        alert.addButton(withTitle: "Open System Settings")
        alert.addButton(withTitle: "Cancel")
        if alert.runModal() == .alertFirstButtonReturn,
           let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture") {
            NSWorkspace.shared.open(url)
        }
        return false
    }

    private static func showAlert(title: String, message: String) {
        NSApp.comeForward()
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = message
        alert.runModal()
    }
}
