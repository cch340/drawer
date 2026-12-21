import CoreGraphics

/// Where windows go. Pure: rectangles in, rectangles out, all in global points with the origin
/// at the top left of the main display (what Accessibility uses).
enum TileLayout {
    /// One display: all of it, and the part the menu bar and Dock leave free.
    struct Display: Equatable {
        var frame: CGRect
        var visible: CGRect
    }

    /// A layout a window is in.
    struct Tile: Equatable {
        var action: TileAction
        var step = 0
    }

    /// Where a window that is `size` goes. Edges are whole points, so neighbours meet exactly.
    static func frame(_ tile: Tile, size: CGSize, in visible: CGRect) -> CGRect? {
        if tile.action == .center {
            let w = min(size.width, visible.width), h = min(size.height, visible.height)
            return CGRect(x: (visible.midX - w / 2).rounded(), y: (visible.midY - h / 2).rounded(), width: w, height: h)
        }
        guard let part = tile.action.part(step: tile.step, portrait: visible.height > visible.width) else { return nil }
        let x0 = (visible.minX + part.minX * visible.width).rounded(), x1 = (visible.minX + part.maxX * visible.width).rounded()
        let y0 = (visible.minY + part.minY * visible.height).rounded(), y1 = (visible.minY + part.maxY * visible.height).rounded()
        return CGRect(x: x0, y: y0, width: x1 - x0, height: y1 - y0)
    }

    /// The layout a window looks to be in, for one Tilemark didn't place. The tolerance covers
    /// the margins macOS leaves when it tiles.
    static func recognize(_ frame: CGRect, in visible: CGRect) -> Tile? {
        for action in TileAction.allCases where action.part() != nil && action != .almostMaximize {
            for step in 0..<(action.cycles ? TileAction.cycle.count : 1) {
                let tile = Tile(action: action, step: step)
                if let there = self.frame(tile, size: frame.size, in: visible), near(frame, there, 10) { return tile }
            }
        }
        return nil
    }

    static func near(_ a: CGRect, _ b: CGRect, _ tolerance: CGFloat = 2) -> Bool {
        abs(a.minX - b.minX) <= tolerance && abs(a.minY - b.minY) <= tolerance
            && abs(a.maxX - b.maxX) <= tolerance && abs(a.maxY - b.maxY) <= tolerance
    }

    /// The display most of the window is on, or the nearest one.
    static func display(of window: CGRect, among displays: [Display]) -> Int? {
        func overlap(_ d: Display) -> CGFloat {
            let r = d.frame.intersection(window)
            return r.isNull ? 0 : r.width * r.height
        }
        func distance(_ d: Display) -> CGFloat { hypot(d.frame.midX - window.midX, d.frame.midY - window.midY) }
        return displays.indices.max {
            let a = overlap(displays[$0]), b = overlap(displays[$1])
            return a == b ? distance(displays[$0]) > distance(displays[$1]) : a < b
        }
    }

    /// The display after (or before) one, from left to right, then top to bottom, and around
    /// again. nil when there's only one.
    static func neighbour(of index: Int, forward: Bool, among displays: [Display]) -> Int? {
        guard displays.count > 1 else { return nil }
        let order = displays.indices.sorted {
            let a = displays[$0].frame, b = displays[$1].frame
            return a.minX == b.minX ? a.minY < b.minY : a.minX < b.minX
        }
        guard let at = order.firstIndex(of: index) else { return nil }
        return order[(at + (forward ? 1 : order.count - 1)) % order.count]
    }

    /// The same place on another display, for a window in no layout: its own size, made to fit,
    /// with the free space around it divided the same way.
    static func carry(_ frame: CGRect, from: CGRect, to: CGRect) -> CGRect {
        func axis(_ start: CGFloat, _ length: CGFloat, _ a: (CGFloat, CGFloat), _ b: (CGFloat, CGFloat)) -> (CGFloat, CGFloat) {
            let size = min(length, b.1), free = a.1 - length
            let share = free > 0 ? min(max((start - a.0) / free, 0), 1) : 0
            return ((b.0 + share * (b.1 - size)).rounded(), size)
        }
        let (x, w) = axis(frame.minX, frame.width, (from.minX, from.width), (to.minX, to.width))
        let (y, h) = axis(frame.minY, frame.height, (from.minY, from.height), (to.minY, to.height))
        return CGRect(x: x, y: y, width: w, height: h)
    }

    /// Where a window of `size` goes when `asked` was wanted: one that can't be resized sits in
    /// the middle of it, and one that stayed bigger (its smallest size) is kept on the screen.
    static func origin(_ size: CGSize, asked: CGRect, in visible: CGRect, resizable: Bool) -> CGPoint {
        var p = asked.origin
        if !resizable {
            p = CGPoint(x: (asked.midX - size.width / 2).rounded(), y: (asked.midY - size.height / 2).rounded())
        }
        p.x = max(min(p.x, visible.maxX - size.width), visible.minX)
        p.y = max(min(p.y, visible.maxY - size.height), visible.minY)
        return p
    }

    // MARK: - What to do

    /// What Tilemark remembers about a window it placed.
    struct Placed: Equatable {
        /// Before Tilemark first touched it: what Restore goes back to.
        var original: CGRect
        var tile: Tile
        /// Where it was asked to go, and where it ended up (an app may have a smallest size).
        var asked: CGRect
        var got: CGRect

        func isStill(at frame: CGRect) -> Bool { near(frame, got) || near(frame, asked) }
    }

    enum Plan: Equatable {
        /// Move it to `frame`, on the display `visible` is of. `placed` is what to remember
        /// (nil: forget the window).
        case move(CGRect, visible: CGRect, placed: Placed?)
        case onlyOneDisplay
        case nothingToRestore
        case noDisplay
    }

    /// Decides one press. `placed` is what's remembered about the window; it counts only while
    /// the window is still where it was put.
    static func plan(_ action: TileAction, window: CGRect, placed: Placed?, displays: [Display], cycling: Bool) -> Plan {
        guard let here = display(of: window, among: displays) else { return .noDisplay }
        let visible = displays[here].visible
        let placed = placed.flatMap { $0.isStill(at: window) ? $0 : nil }

        func put(_ tile: Tile, original: CGRect, in visible: CGRect, size: CGSize) -> Plan {
            guard let frame = frame(tile, size: size, in: visible) else { return .noDisplay }
            return .move(frame, visible: visible, placed: Placed(original: original, tile: tile, asked: frame, got: frame))
        }

        switch action {
        case .restore:
            guard let placed else { return .nothingToRestore }
            // Its display may have been unplugged since.
            let there = displays.contains { $0.visible.intersects(placed.original) }
            let back = there ? placed.original : carry(placed.original, from: placed.original, to: visible)
            let on = display(of: back, among: displays).map { displays[$0].visible } ?? visible
            return .move(back, visible: on, placed: nil)
        case .nextDisplay, .previousDisplay:
            guard let other = neighbour(of: here, forward: action == .nextDisplay, among: displays) else { return .onlyOneDisplay }
            let target = displays[other].visible
            if let placed {
                // Restore then gives the old size on the display it's on now.
                let from = displays[display(of: placed.original, among: displays) ?? here].visible
                return put(placed.tile, original: carry(placed.original, from: from, to: target), in: target, size: window.size)
            }
            if let tile = recognize(window, in: visible) {
                return put(tile, original: carry(window, from: visible, to: target), in: target, size: window.size)
            }
            return .move(carry(window, from: visible, to: target), visible: target, placed: nil)
        default:
            var tile = Tile(action: action)
            if cycling, action.cycles, let placed, placed.tile.action == action {
                tile.step = (placed.tile.step + 1) % TileAction.cycle.count
            }
            return put(tile, original: placed?.original ?? window, in: visible, size: window.size)
        }
    }
}
