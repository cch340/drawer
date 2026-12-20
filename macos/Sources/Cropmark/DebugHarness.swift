import AppKit
import Carbon.HIToolbox
import ImageIO

/// Development aid: opens one piece of the UI on a given image, with no menu bar
/// icon or shortcuts, so it can be checked without pressing keys.
///
///   Cropmark --debug-editor  image.png [--quit-after 6]
///   Cropmark --debug-pin     image.png [--quit-after 6]
///   Cropmark --debug-overlay image.png [--quit-after 6]
///   Cropmark --debug-ocr     image.png          (prints the text and exits)
///   Cropmark --debug-render  image.png --out result.png   (draws every annotation type)
///   Cropmark --debug-settings 0-4 [--quit-after 6]   (General, Appearance, Capture, Shortcuts, About)
///   Any window flag also takes --theme system|light|dark and --accent magenta|teal|… (see AccentChoice).
///   Cropmark --debug-toast [--quit-after 4]
///   Cropmark --debug-capture area|fullscreen|text|scrolling|fullpage [--quit-after 6]   (the real capture flow)
///   Cropmark --debug-fullpage tall.png [--frame-height 600] [--per-point 2] [--start 0] [--inverted] [--instant] [--lazy N]
///                                          (full page capture on a simulated page; prints whether the result is identical)
///   Cropmark --debug-zeros                 (checks OCR's 0-for-O rule and exits)
///
/// Prints each visible window's frame (top-left origin, points) so a screenshot can be cropped to it.
@MainActor
enum DebugHarness {
    private static var controller: CaptureController?

    static func runIfRequested() -> Bool {
        let args = CommandLine.arguments
        guard let index = args.firstIndex(where: { $0.hasPrefix("--debug-") }) else { return false }
        let flag = args[index]

        // How shortcuts are named, and whether they clash with macOS's screenshot shortcuts.
        if flag == "--debug-keys" {
            let cmdShift = cmdKey | shiftKey
            for (code, mods) in [(kVK_ANSI_4, cmdShift), (kVK_ANSI_2, controlKey | shiftKey), (kVK_ANSI_S, cmdShift | optionKey),
                                 (kVK_ANSI_4, cmdShift | controlKey), (kVK_ANSI_5, cmdShift), (kVK_F5, controlKey)] {
                let s = Shortcut(keyCode: code, carbonModifiers: mods)
                print("\(s.display)  menu key '\(s.key)'  clashes with macOS: \(s.clashingSystemScreenshotShortcut ?? "no")")
            }
            exit(0)
        }

        if flag == "--debug-zeros" {
            let cases: [(String, String)] = [
                ("OxOf7a27...2e34fd", "0x0f7a27...2e34fd"), ("oXo1", "0X01"), ("2O26/12/15", "2026/12/15"),
                ("1O42", "1042"), ("47,74O.5O", "47,740.50"),
                ("0x0f7a2749acc200cbc7a41921a6ba5e859138f0c57eab6d18d170d069e02e34fd".replacingOccurrences(of: "0", with: "O"),
                 "0x0f7a2749acc200cbc7a41921a6ba5e859138f0c57eab6d18d170d069e02e34fd"),
            ] + ["OK", "Order", "O", "Ox", "Oxford", "0xZZ", "A12-O53", "To", "From", "Finalized", "", "·"].map { ($0, $0) }
            var failed = 0
            for (input, expected) in cases {
                let got = TextRecognizer.zerosInNumbers(input)
                if got != expected { failed += 1; print("FAIL \"\(input)\" -> \"\(got)\", expected \"\(expected)\"") }
            }
            print("RESULT: \(failed == 0 ? "all \(cases.count) cases pass" : "\(failed) of \(cases.count) cases fail")")
            exit(failed == 0 ? 0 : 1)
        }

        // --theme light|dark and --accent teal work with every window flag. Debug runs use the
        // "Cropmark" defaults domain, so these don't touch the app's settings.
        if let theme = argument("--theme").flatMap(AppearanceChoice.init(rawValue:)) { Preferences.shared.appearance = theme }
        if let accent = argument("--accent").flatMap(AccentChoice.init(rawValue:)) { Preferences.shared.accent = accent }
        NSApplication.shared.appearance = Preferences.shared.appearance.nsAppearance

        // Settings window or a sample pop-up, no image needed.
        if flag == "--debug-settings" || flag == "--debug-toast" {
            let app = NSApplication.shared
            app.setActivationPolicy(.accessory)
            app.mainMenu = MainMenu.make()
            if flag == "--debug-settings" {
                let tab = SettingsWindowController.Tab(rawValue: Int(argument("--debug-settings") ?? "") ?? 0) ?? .general
                SettingsWindowController.shared.show(tab)
            } else {
                Toast.show("Copied text (3 lines)", detail: "Important line of text to highlight and two more",
                           symbol: "text.viewfinder", duration: 10)
            }
            scheduleQuit()
            app.run()
            return true
        }

        // Live capture through the real flow (uses the terminal's Screen Recording permission).
        if flag == "--debug-capture" {
            let app = NSApplication.shared
            app.setActivationPolicy(.accessory)
            app.mainMenu = MainMenu.make()
            let controller = CaptureController()
            self.controller = controller
            switch argument("--debug-capture") {
            case "fullscreen": controller.start(.fullScreen)
            case "text": controller.start(.text)
            case "fullpage": controller.start(.fullPage)
            case "scrolling":
                // Skip the overlay: scroll-capture a 600 × 400 pt area around the pointer.
                if let screen = NSScreen.underMouse, let id = screen.displayID {
                    let m = NSEvent.mouseLocation
                    let local = CGRect(x: m.x - screen.frame.minX - 300, y: screen.frame.maxY - m.y - 200, width: 600, height: 400)
                    controller.startScrolling(displayID: id, rect: local, scale: screen.backingScaleFactor)
                }
            default: controller.start(.area)
            }
            scheduleQuit()
            app.run()
            return true
        }

        guard index + 1 < args.count,
              let source = CGImageSourceCreateWithURL(URL(fileURLWithPath: args[index + 1]) as CFURL, nil),
              let image = CGImageSourceCreateImageAtIndex(source, 0, nil)
        else {
            print("usage: \(flag) <image.png>")
            exit(1)
        }
        let scale: CGFloat = Double(argument("--scale") ?? "") ?? 2

        let app = NSApplication.shared
        app.setActivationPolicy(.accessory)
        app.mainMenu = MainMenu.make()
        let controller = CaptureController()
        self.controller = controller

        switch flag {
        case "--debug-editor":
            controller.openEditor(image: image, scale: scale)
            if let zoom = Double(argument("--zoom") ?? "") {
                Task {
                    try? await Task.sleep(for: .milliseconds(300))
                    for window in NSApp.windows {
                        (window.windowController as? EditorWindowController)?.setZoomForTesting(zoom)
                    }
                }
            }
        case "--debug-pin":
            controller.pin(image: image, scale: scale)
        case "--debug-overlay":
            controller.showOverlayForTesting(image: image)
        case "--debug-render":
            renderSample(on: image, scale: scale, to: argument("--out") ?? "/dev/null")
            exit(0)
        case "--debug-stitch":
            Task {
                await stitchTest(image, frameHeight: Int(argument("--frame-height") ?? "") ?? 600,
                                 steps: (argument("--steps") ?? "40,120,90,250,15,300,0,180").split(separator: ",").compactMap { Int($0) },
                                 out: argument("--out"))
                exit(0)
            }
        case "--debug-fullpage":
            Task {
                await fullPageTest(image)
                exit(0)
            }
        case "--debug-ocr":
            Task {
                let result = await TextRecognizer.recognize(image)
                print("CODES: \(result.codes)")
                print("TEXT:\n\(result.text)")
                exit(0)
            }
        default:
            print("unknown flag \(flag)")
            exit(1)
        }

        scheduleQuit()
        app.run()
        return true
    }

    private static func scheduleQuit() {
        Task {
            try? await Task.sleep(for: .seconds(1.5))
            printWindowFrames()
            if let seconds = Double(argument("--quit-after") ?? "") {
                try? await Task.sleep(for: .seconds(max(seconds - 1.5, 0)))
                exit(0)
            }
        }
    }

    /// Draws one of every annotation type, and checks the ruler's edge finding on the image.
    private static func renderSample(on image: CGImage, scale: CGFloat, to path: String) {
        let red = NSColor.systemRed, w = 3 * scale, f = 20 * scale
        func a(_ shape: Annotation.Shape, _ color: NSColor = red) -> Annotation {
            Annotation(shape: shape, color: color, lineWidth: w, fontSize: f)
        }
        let notes = [
            a(.highlight(CGRect(x: 30, y: 60, width: 380, height: 50)), .systemYellow),
            a(.arrow(from: CGPoint(x: 60, y: 440), to: CGPoint(x: 300, y: 200))),
            a(.line(from: CGPoint(x: 450, y: 420), to: CGPoint(x: 760, y: 420)), .systemBlue),
            a(.box(CGRect(x: 420, y: 100, width: 140, height: 90))),
            a(.oval(CGRect(x: 600, y: 100, width: 150, height: 90)), .systemGreen),
            a(.pen([CGPoint(x: 450, y: 470), CGPoint(x: 500, y: 440), CGPoint(x: 550, y: 480), CGPoint(x: 600, y: 445)]), .systemPurple),
            a(.step(at: CGPoint(x: 120, y: 300))),
            a(.step(at: CGPoint(x: 200, y: 360))),
            a(.text("Label", at: CGPoint(x: 230, y: 330)), .systemOrange),
            a(.blur(CGRect(x: 410, y: 290, width: 360, height: 50))),
        ]
        let renderer = AnnotationRenderer(cgImage: image)
        let crop = CGRect(x: 0, y: 0, width: image.width, height: image.height)
        guard let out = renderer.export(notes, region: crop), let png = ImageExport.pngData(out, scale: 1) else {
            print("render failed"); return
        }
        try? png.write(to: URL(fileURLWithPath: path))
        if let pixels = PixelBuffer(image) {
            let s = pixels.span(x: 400, y: 20)
            print("SPAN at (400,20): left \(s.left) right \(s.right) top \(s.top) bottom \(s.bottom) -> \(s.right - s.left + 1) x \(s.bottom - s.top + 1) px, color \(pixels.color(x: 400, y: 20).hex)")
        }
        print("rendered \(notes.count) annotations to \(path)")
    }

    /// Simulates scrolling down `image`: cuts frames at the given scroll steps, stitches
    /// them, and compares the result with the matching part of the original.
    private static func stitchTest(_ image: CGImage, frameHeight: Int, steps: [Int], out: String?) async {
        let stitcher = ScrollStitcher()
        var offset = 0
        var offsets = [0] + steps.map { step in offset += step; return offset }
        offsets = offsets.filter { $0 + frameHeight <= image.height }
        for y in offsets {
            guard let frame = image.cropping(to: CGRect(x: 0, y: y, width: image.width, height: frameHeight)) else { continue }
            let outcome = await stitcher.add(SendableImage(cgImage: frame))
            print("frame at y=\(y): \(outcome)")
        }
        guard let result = await stitcher.compose()?.cgImage else { print("compose failed"); return }
        let expectedHeight = (offsets.last ?? 0) + frameHeight
        print("stitched \(result.width) x \(result.height), expected height \(expectedHeight)")
        if let out, let png = ImageExport.pngData(result, scale: 1) { try? png.write(to: URL(fileURLWithPath: out)) }
        guard result.height == expectedHeight,
              let expected = image.cropping(to: CGRect(x: 0, y: 0, width: image.width, height: expectedHeight)),
              let a = PixelBuffer(result), let b = PixelBuffer(expected) else { print("RESULT: height mismatch"); return }
        var mismatched = 0
        for y in 0..<expectedHeight { for x in stride(from: 0, to: image.width, by: 3) where a.color(x: x, y: y) != b.color(x: x, y: y) { mismatched += 1 } }
        print("RESULT: \(mismatched == 0 ? "identical to the original" : "\(mismatched) sampled pixels differ")")
    }

    /// Runs full page capture on a simulated page cut from `image` and compares the result with it.
    private static func fullPageTest(_ image: CGImage) async {
        let view = Int(argument("--frame-height") ?? "") ?? 600
        let lazy = Int(argument("--lazy") ?? "")
        let total = image.height - (lazy ?? 0)
        let page = SimulatedPage(source: image, total: total, view: min(view, total),
                                 perPoint: Double(argument("--per-point") ?? "") ?? 2,
                                 start: Int(argument("--start") ?? "") ?? 0,
                                 inverted: CommandLine.arguments.contains("--inverted"),
                                 instant: CommandLine.arguments.contains("--instant"), lazyRows: lazy)
        let stitcher = ScrollStitcher()
        var steps = 0, lost = 0
        let started = Date()
        await FullPageCapture.run(page: page, stitcher: stitcher, isStopped: { false }, report: { progress in
            switch progress {
            case .rewinding: print("rewinding")
            case .step(let outcome, _):
                steps += 1
                if case .lostTrack = outcome { lost += 1 }
            case .problem(let message): print("problem: \(message)")
            case .finished: print("finished")
            }
        }, wait: { _ in })
        guard let result = await stitcher.compose()?.cgImage else { print("compose failed"); return }
        let expected = page.image
        print("stitched \(result.width) x \(result.height), page \(expected.width) x \(expected.height), \(steps) steps, \(lost) lost, \(page.looks) looks, \(String(format: "%.1f", Date().timeIntervalSince(started))) s")
        if let out = argument("--out"), let png = ImageExport.pngData(result, scale: 1) { try? png.write(to: URL(fileURLWithPath: out)) }
        guard result.height == expected.height, let a = PixelBuffer(result), let b = PixelBuffer(expected) else {
            print("RESULT: height mismatch"); return
        }
        var mismatched = 0
        for y in 0..<expected.height { for x in stride(from: 0, to: expected.width, by: 3) where a.color(x: x, y: y) != b.color(x: x, y: y) { mismatched += 1 } }
        print("RESULT: \(mismatched == 0 ? "identical to the original" : "\(mismatched) sampled pixels differ")")
    }

    private static func argument(_ name: String) -> String? {
        let args = CommandLine.arguments
        guard let i = args.firstIndex(of: name), i + 1 < args.count else { return nil }
        return args[i + 1]
    }

    private static func printWindowFrames() {
        let primaryHeight = NSScreen.screens.first?.frame.height ?? 0
        for window in NSApp.windows where window.isVisible {
            let f = window.frame
            print("WINDOW \(Int(f.minX)),\(Int(primaryHeight - f.maxY)),\(Int(f.width)),\(Int(f.height)) \(type(of: window)) \"\(window.title)\"")
        }
        print("POLICY \(NSApp.activationPolicy() == .regular ? "regular (Dock + Cmd-Tab)" : "accessory (menu bar only)")")
        let mouse = NSEvent.mouseLocation
        print("MOUSE \(Int(mouse.x)),\(Int(primaryHeight - mouse.y))")
        fflush(stdout)
    }
}
