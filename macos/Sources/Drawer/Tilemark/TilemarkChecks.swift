import AppKit
import Carbon.HIToolbox

/// `Drawer --debug-tilemark-checks`: where windows would go, on made-up displays. Moves nothing.
@MainActor
enum TilemarkChecks {
    private static var failures = 0
    private static var count = 0

    private static func check(_ ok: Bool, _ what: String, line: Int = #line) {
        count += 1
        if !ok { failures += 1; print("FAIL \(what) (line \(line))") }
    }

    private static func eq<T: Equatable>(_ a: T, _ b: T, _ what: String = "", line: Int = #line) {
        check(a == b, "\(what.isEmpty ? "" : what + ": ")got \(a), expected \(b)", line: line)
    }

    static func run() -> Bool {
        commands()
        layouts()
        cycling()
        restoring()
        displays()
        movingDisplays()
        fitting()
        print("RESULT: \(failures == 0 ? "all \(count) checks pass" : "\(failures) of \(count) checks fail")")
        return failures == 0
    }

    private typealias L = TileLayout
    private static func rect(_ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat) -> CGRect { CGRect(x: x, y: y, width: w, height: h) }

    /// A laptop with a menu bar; a bigger one to its right, higher up; a tall one on the left.
    private static let laptop = L.Display(frame: rect(0, 0, 1470, 956), visible: rect(0, 33, 1470, 923))
    private static let big = L.Display(frame: rect(1470, -300, 2560, 1440), visible: rect(1470, -275, 2560, 1415))
    private static let tall = L.Display(frame: rect(-1080, 0, 1080, 1920), visible: rect(-1080, 25, 1080, 1895))
    private static let window = rect(200, 150, 800, 600)

    private static func press(_ action: TileAction, _ at: CGRect, _ placed: L.Placed? = nil, on displays: [L.Display] = [laptop],
                              cycling: Bool = true) -> (frame: CGRect, placed: L.Placed?)? {
        guard case let .move(frame, _, placed) = L.plan(action, window: at, placed: placed, displays: displays, cycling: cycling) else { return nil }
        return (frame, placed)
    }

    private static func commands() {
        for action in TileAction.allCases {
            eq(CommandID(rawValue: action.rawValue)?.tool, .tilemark, "\(action) has a command")
            eq(CommandID(rawValue: action.rawValue)?.title, action.title)
        }
        eq(CommandID.allCases.filter { $0.tool == .tilemark }.count, TileAction.allCases.count, "and no command lacks an action")
        eq(TileAction.groups.flatMap { $0 }.count, TileAction.allCases.count, "every action is in the menu")
        eq(Set(TileAction.groups.flatMap { $0 }), Set(TileAction.allCases))
        let shortcuts = CommandID.allCases.compactMap(\.defaultShortcut)
        for (i, s) in shortcuts.enumerated() { check(!shortcuts[..<i].contains(s), "\(s.display) is given twice") }
        eq(TileAction.maximize.defaultShortcut?.display, "⌃⌥↩")
        eq(TileAction.nextDisplay.defaultShortcut?.display, "⌃⌥⌘→")
        eq(TileAction.leftHalf.defaultShortcut?.key, "\u{F702}", "menus can show arrows")
        eq(Permission.needed(cropmark: false, clipmark: false, tilemark: true), [.accessibility])
    }

    private static func layouts() {
        func at(_ a: TileAction, _ step: Int = 0, _ d: L.Display = laptop) -> CGRect? { L.frame(.init(action: a, step: step), size: window.size, in: d.visible) }
        eq(at(.maximize), laptop.visible)
        eq(at(.leftHalf), rect(0, 33, 735, 923))
        eq(at(.rightHalf), rect(735, 33, 735, 923))
        eq(at(.leftHalf, 1), rect(0, 33, 980, 923))
        eq(at(.rightHalf, 2), rect(980, 33, 490, 923))
        eq(at(.firstThird), rect(0, 33, 490, 923))
        eq(at(.lastTwoThirds), rect(490, 33, 980, 923))
        eq(at(.center), rect(335, 195, 800, 600), "center keeps the size")
        eq(L.frame(.init(action: .center), size: CGSize(width: 3000, height: 100), in: laptop.visible)?.width, 1470, "or fits it")
        eq(at(.firstThird, 0, tall)?.width, 1080, "thirds go down a tall display")
        eq(at(.lastThird, 0, tall)?.maxY, tall.visible.maxY)
        // Neighbours meet, whatever the rounding.
        for d in [laptop, big, tall] {
            eq(at(.leftHalf, 0, d)?.maxX, at(.rightHalf, 0, d)?.minX)
            eq(at(.topHalf, 0, d)?.maxY, at(.bottomHalf, 0, d)?.minY)
            eq(at(.topLeft, 0, d)?.maxX, at(.bottomRight, 0, d)?.minX)
            eq(at(.leftHalf, 1, d)?.maxX, at(.rightHalf, 2, d)?.minX, "two thirds and one third")
            for a in TileAction.allCases { if let f = at(a, 0, d) { check(d.visible.contains(f), "\(a) stays on the display") } }
        }
    }

    private static func cycling() {
        var at = window, placed: L.Placed?
        var widths: [CGFloat] = []
        for _ in 0..<4 {
            guard let next = press(.leftHalf, at, placed) else { return check(false, "left half moves") }
            (at, placed) = next
            widths.append(at.width)
        }
        eq(widths, [735, 980, 490, 735])
        eq(placed?.original, window, "still remembers the first place")

        let once = press(.leftHalf, window)
        eq(press(.leftHalf, once!.frame, once!.placed, cycling: false)?.frame.width, 735, "switched off")
        eq(press(.rightHalf, once!.frame, once!.placed)?.frame.width, 735, "another half starts over")
        eq(press(.leftHalf, rect(50, 80, 700, 500), once!.placed)?.frame.width, 735, "so does a moved window")

        // An app with a smallest size: it's still where it was put.
        var wide = once!.placed!
        wide.got = rect(0, 33, 900, 923)
        eq(press(.leftHalf, wide.got, wide)?.frame.width, 980)
    }

    private static func restoring() {
        let half = press(.leftHalf, window)!
        let full = press(.maximize, half.frame, half.placed)!
        let back = press(.restore, full.frame, full.placed)
        eq(back?.frame, window, "back to before the first of them")
        check(back?.placed == nil, "and then forgotten")
        eq(L.plan(.restore, window: window, placed: nil, displays: [laptop], cycling: true), .nothingToRestore)
        eq(L.plan(.restore, window: rect(50, 80, 700, 500), placed: half.placed, displays: [laptop], cycling: true), .nothingToRestore, "moved by hand since")
        eq(press(.maximize, rect(50, 80, 700, 500), half.placed)?.placed?.original, rect(50, 80, 700, 500), "a new place to go back to")

        let far = L.Placed(original: rect(2000, 100, 800, 600), tile: .init(action: .maximize), asked: laptop.visible, got: laptop.visible)
        let home = press(.restore, laptop.visible, far)
        check(home.map { laptop.visible.contains($0.frame) } ?? false, "its display is gone: onto this one")
        eq(home?.frame.size, CGSize(width: 800, height: 600))
    }

    private static func displays() {
        let all = [laptop, big, tall] // left to right: tall, laptop, big
        eq(L.display(of: window, among: all), 0)
        eq(L.display(of: rect(1400, 100, 800, 600), among: all), 1, "where most of it is")
        eq(L.display(of: rect(9000, 0, 100, 100), among: all), 1, "the nearest, when it's on none")
        check(L.display(of: window, among: []) == nil, "none at all")
        eq(L.neighbour(of: 0, forward: true, among: all), 1)
        eq(L.neighbour(of: 1, forward: true, among: all), 2, "around again")
        eq(L.neighbour(of: 0, forward: false, among: all), 2)
        eq(L.neighbour(of: 2, forward: false, among: all), 1)
        check(L.neighbour(of: 0, forward: true, among: [laptop]) == nil, "one display")
        let stacked = [laptop, L.Display(frame: rect(0, -1080, 1920, 1080), visible: rect(0, -1055, 1920, 1055))]
        eq(L.neighbour(of: 1, forward: true, among: stacked), 0, "one above the other")
    }

    private static func movingDisplays() {
        let two = [laptop, big]
        eq(L.plan(.nextDisplay, window: window, placed: nil, displays: [laptop], cycling: true), .onlyOneDisplay)

        let half = press(.rightHalf, window, on: two)!
        let twoThirds = press(.rightHalf, half.frame, half.placed, on: two)!
        let sent = press(.nextDisplay, twoThirds.frame, twoThirds.placed, on: two)!
        eq(sent.frame, L.frame(.init(action: .rightHalf, step: 1), size: .zero, in: big.visible), "the same layout there")
        let back = press(.nextDisplay, sent.frame, sent.placed, on: two)!
        eq(back.frame, twoThirds.frame, "and back again")
        let restored = press(.restore, sent.frame, sent.placed, on: two)!
        eq(restored.frame.size, window.size, "the old size")
        check(big.visible.contains(restored.frame), "on the display it's on now")

        eq(press(.nextDisplay, laptop.visible, on: two)?.frame, big.visible, "filled by something else")
        eq(press(.nextDisplay, laptop.visible.insetBy(dx: 8, dy: 8), on: two)?.frame, big.visible, "with macOS's margins")

        let free = press(.nextDisplay, window, on: two)!
        eq(free.frame.size, window.size, "a free window keeps its size")
        check(big.visible.contains(free.frame) && free.placed == nil, "and its place in between")
        let huge = press(.nextDisplay, rect(1500, -200, 2400, 1300), on: two)!
        check(laptop.visible.contains(huge.frame), "a bigger one is made to fit: \(huge.frame)")
        let corner = L.carry(rect(670, 356, 800, 600), from: laptop.visible, to: big.visible)
        eq(CGPoint(x: corner.maxX, y: corner.maxY), CGPoint(x: big.visible.maxX, y: big.visible.maxY), "a corner stays a corner")
    }

    private static func fitting() {
        let v = laptop.visible, right = rect(735, 33, 735, 923)
        eq(L.origin(right.size, asked: right, in: v, resizable: true), right.origin)
        eq(L.origin(CGSize(width: 900, height: 923), asked: right, in: v, resizable: true), CGPoint(x: 570, y: 33), "its smallest size is wider")
        eq(L.origin(CGSize(width: 400, height: 300), asked: right, in: v, resizable: false), CGPoint(x: 903, y: 345), "in the middle of its half")
        eq(L.origin(CGSize(width: 3000, height: 300), asked: right, in: v, resizable: true).x, 0, "too big: its left edge shows")
    }
}

/// `Drawer --debug-tilemark-live`: the real thing, on windows opened by a second copy of the
/// harness (Accessibility is for other processes' windows). It touches no other window. Needs
/// the terminal to have the Accessibility permission.
@MainActor
enum TilemarkLiveCheck {
    static func showTarget(fixedSize: Bool) {
        let app = NSApplication.shared
        app.setActivationPolicy(.accessory)
        let window = NSWindow(contentRect: NSRect(x: 300, y: 250, width: 640, height: 420),
                              styleMask: fixedSize ? [.titled] : [.titled, .resizable], backing: .buffered, defer: false)
        window.title = "Tilemark check"
        window.minSize = NSSize(width: 600, height: 300) // wider than a third of a laptop's screen
        window.orderFrontRegardless()
        app.run()
    }

    static func run() {
        guard AXIsProcessTrusted() else { print("this terminal has no Accessibility permission"); exit(1) }
        let app = NSApplication.shared
        app.setActivationPolicy(.accessory)
        Task {
            var ok = true
            for fixed in [false, true] { ok = await check(fixed: fixed) && ok }
            print("RESULT: \(ok ? "all as expected" : "something's off")")
            exit(ok ? 0 : 1)
        }
        app.run()
    }

    private static func check(fixed: Bool) async -> Bool {
        let target = Process()
        target.executableURL = Bundle.main.executableURL
        target.arguments = ["--debug-tilemark-target"] + (fixed ? ["--fixed"] : [])
        do { try target.run() } catch { print("couldn't open a window: \(error)"); return false }
        defer { target.terminate() }

        var found: TargetWindow?
        for _ in 0..<50 where found == nil {
            try? await Task.sleep(for: .milliseconds(100))
            found = try? TargetWindow.of(pid: target.processIdentifier)
        }
        guard let window = found, let start = window.frame, let visible = NSScreen.screens.first.map({ TargetWindow.flipped($0.visibleFrame) }) else {
            print("the window didn't appear")
            return false
        }
        print(fixed ? "A window with a fixed size:" : "A window (at least 600 wide):", start)
        let tilemark = TilemarkController()
        var ok = window.isResizable != fixed
        if !ok { print("  FAIL resizable is \(window.isResizable)") }
        let presses: [TileAction] = [.leftHalf, .rightHalf, .rightHalf, .rightHalf, .topLeft, .bottomRight, .lastThird, .maximize, .almostMaximize, .center, .restore]
        for action in presses {
            do { try tilemark.run(action, on: window) } catch { print("  FAIL \(action): \(error)"); ok = false; continue }
            let first = window.frame ?? .null
            try? await Task.sleep(for: .milliseconds(300))
            let now = window.frame ?? .null
            var good = visible.insetBy(dx: -1, dy: -1).contains(now)
            if action == .restore { good = TileLayout.near(now, start) }
            if fixed, now.size != start.size { good = false }
            if !fixed, action == .maximize { good = TileLayout.near(now, visible) }
            if !fixed, let part = action.part(), action == .leftHalf || action == .topLeft || action == .bottomRight {
                good = good && abs(now.width - max(part.width * visible.width, 600)) <= 1
            }
            ok = ok && good
            print("  \(good ? "ok  " : "FAIL") \(action.title): \(now)\(first == now ? "" : "  (settled from \(first))")")
        }
        return ok
    }
}
