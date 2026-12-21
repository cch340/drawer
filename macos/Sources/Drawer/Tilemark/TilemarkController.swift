import AppKit

/// Tilemark: moves and resizes the window in front with a shortcut. `TileLayout` decides where
/// it goes, `TargetWindow` moves it, and this remembers where it was.
@MainActor
final class TilemarkController {
    /// Windows Tilemark has placed, the latest last. In memory only: Restore works until
    /// Drawer quits.
    private var placed: [(window: TargetWindow, placed: TileLayout.Placed)] = []
    private static let remembered = 50

    /// When Tilemark is switched on, or used without the permission.
    static func askForPermission() {
        RunLoop.main.perform { // once the click or key that needed it is dealt with
            MainActor.assumeIsolated {
                Permission.askForAccessibility("Tilemark moves and resizes other apps' windows, which macOS allows only with this permission.")
            }
        }
    }

    func run(_ action: TileAction) {
        guard AXIsProcessTrusted() else { return Self.askForPermission() }
        do {
            try run(action, on: TargetWindow.inFront())
        } catch {
            switch error {
            case .noWindow: Toast.show("No window to move", symbol: "macwindow")
            case .fullScreen: Toast.show("This window is in full screen", detail: "Leave full screen to move it.", symbol: "macwindow")
            case .notAnswering: Toast.show("The app isn't answering", detail: "Its window can't be moved right now.", symbol: "macwindow")
            case .cannotMove: Toast.show("This window can't be moved", symbol: "macwindow")
            }
        }
    }

    func run(_ action: TileAction, on window: TargetWindow) throws(TargetWindow.Problem) {
        if window.isFullScreen { throw .fullScreen }
        guard let now = window.frame else { throw .notAnswering }
        let before = placed.first { $0.window.isSame(as: window) }?.placed

        switch TileLayout.plan(action, window: now, placed: before, displays: TargetWindow.displays, cycling: Preferences.shared.tilemarkCycles) {
        case .noDisplay: throw .noWindow
        case .onlyOneDisplay: Toast.show("There's only one display", symbol: "display")
        case .nothingToRestore: Toast.show("Nothing to restore", detail: "Tilemark hasn't moved this window.", symbol: "macwindow")
        case let .move(frame, visible, remember):
            let resizable = window.isResizable
            let got = try window.move(to: frame, in: visible)
            guard var remember else { return forget(window) }
            remember.got = got
            self.remember(window, remember)
            settle(window, remember, in: visible, resizable: resizable)
        }
    }

    /// Some apps answer before they've finished resizing: look again shortly, unless the window
    /// has been given another place by then.
    private func settle(_ window: TargetWindow, _ was: TileLayout.Placed, in visible: CGRect, resizable: Bool) {
        Task {
            try? await Task.sleep(for: .milliseconds(200))
            guard let at = placed.firstIndex(where: { $0.window.isSame(as: window) }), placed[at].placed == was,
                  let now = window.frame, !TileLayout.near(now, was.got),
                  // Dragged away meanwhile: that's the person's.
                  NSEvent.pressedMouseButtons == 0 else { return }
            window.keepOnScreen(asked: was.asked, in: visible, resizable: resizable)
            placed[at].placed.got = window.frame ?? now
        }
    }

    private func remember(_ window: TargetWindow, _ what: TileLayout.Placed) {
        forget(window)
        placed.append((window, what))
        if placed.count > Self.remembered { placed.removeFirst(placed.count - Self.remembered) }
    }

    private func forget(_ window: TargetWindow) {
        placed.removeAll { $0.window.isSame(as: window) }
    }
}
