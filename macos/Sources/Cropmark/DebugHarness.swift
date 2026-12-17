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
///   Cropmark --debug-settings 0|1|2|3 [--quit-after 6]   (General, Capture, Shortcuts, About)
///   Cropmark --debug-toast [--quit-after 4]
///   Cropmark --debug-capture area|fullscreen|text|scrolling [--quit-after 6]   (the real capture flow)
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
