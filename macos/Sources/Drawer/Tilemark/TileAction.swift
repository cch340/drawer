import Carbon.HIToolbox
import CoreGraphics

/// What Tilemark can do with the window in front. Each is also a `CommandID` with the same raw
/// value, which gives it its shortcut and menu item.
enum TileAction: String, CaseIterable {
    case leftHalf, rightHalf, topHalf, bottomHalf
    case topLeft, topRight, bottomLeft, bottomRight
    case firstThird, centerThird, lastThird, firstTwoThirds, lastTwoThirds
    case maximize, almostMaximize, center
    case nextDisplay, previousDisplay
    case restore

    /// The menu's groups, with a line between them.
    static let groups: [[TileAction]] = [
        [.leftHalf, .rightHalf, .topHalf, .bottomHalf],
        [.topLeft, .topRight, .bottomLeft, .bottomRight],
        [.firstThird, .centerThird, .lastThird, .firstTwoThirds, .lastTwoThirds],
        [.maximize, .almostMaximize, .center, .restore],
        [.nextDisplay, .previousDisplay],
    ]

    var title: String {
        switch self {
        case .leftHalf: "Left Half"
        case .rightHalf: "Right Half"
        case .topHalf: "Top Half"
        case .bottomHalf: "Bottom Half"
        case .topLeft: "Top Left"
        case .topRight: "Top Right"
        case .bottomLeft: "Bottom Left"
        case .bottomRight: "Bottom Right"
        case .firstThird: "First Third"
        case .centerThird: "Center Third"
        case .lastThird: "Last Third"
        case .firstTwoThirds: "First Two Thirds"
        case .lastTwoThirds: "Last Two Thirds"
        case .maximize: "Maximize"
        case .almostMaximize: "Almost Maximize"
        case .center: "Center"
        case .nextDisplay: "Next Display"
        case .previousDisplay: "Previous Display"
        case .restore: "Restore"
        }
    }

    /// Rectangle's defaults, which many people already know.
    var defaultShortcut: Shortcut? {
        let ctrlOpt = controlKey | optionKey
        let key: Int
        switch self {
        case .leftHalf: key = kVK_LeftArrow
        case .rightHalf: key = kVK_RightArrow
        case .topHalf: key = kVK_UpArrow
        case .bottomHalf: key = kVK_DownArrow
        case .topLeft: key = kVK_ANSI_U
        case .topRight: key = kVK_ANSI_I
        case .bottomLeft: key = kVK_ANSI_J
        case .bottomRight: key = kVK_ANSI_K
        case .firstThird: key = kVK_ANSI_D
        case .centerThird: key = kVK_ANSI_F
        case .lastThird: key = kVK_ANSI_G
        case .firstTwoThirds: key = kVK_ANSI_E
        case .lastTwoThirds: key = kVK_ANSI_T
        case .maximize: key = kVK_Return
        case .almostMaximize: return nil
        case .center: key = kVK_ANSI_C
        case .restore: key = kVK_Delete
        case .nextDisplay: return Shortcut(keyCode: kVK_RightArrow, carbonModifiers: ctrlOpt | cmdKey)
        case .previousDisplay: return Shortcut(keyCode: kVK_LeftArrow, carbonModifiers: ctrlOpt | cmdKey)
        }
        return Shortcut(keyCode: key, carbonModifiers: ctrlOpt)
    }

    /// Pressing a half again steps through these sizes.
    static let cycle: [CGFloat] = [1.0 / 2, 2.0 / 3, 1.0 / 3]

    var cycles: Bool {
        switch self {
        case .leftHalf, .rightHalf, .topHalf, .bottomHalf: true
        default: false
        }
    }

    /// The part of the screen it fills, as fractions from the top left. nil for the ones that
    /// depend on the window. Thirds go across a wide screen and down a tall one.
    func part(step: Int = 0, portrait: Bool = false) -> CGRect? {
        let size = Self.cycle[step % Self.cycle.count]
        func third(_ from: CGFloat, _ count: CGFloat) -> CGRect {
            portrait ? CGRect(x: 0, y: from / 3, width: 1, height: count / 3)
                     : CGRect(x: from / 3, y: 0, width: count / 3, height: 1)
        }
        return switch self {
        case .leftHalf: CGRect(x: 0, y: 0, width: size, height: 1)
        case .rightHalf: CGRect(x: 1 - size, y: 0, width: size, height: 1)
        case .topHalf: CGRect(x: 0, y: 0, width: 1, height: size)
        case .bottomHalf: CGRect(x: 0, y: 1 - size, width: 1, height: size)
        case .topLeft: CGRect(x: 0, y: 0, width: 0.5, height: 0.5)
        case .topRight: CGRect(x: 0.5, y: 0, width: 0.5, height: 0.5)
        case .bottomLeft: CGRect(x: 0, y: 0.5, width: 0.5, height: 0.5)
        case .bottomRight: CGRect(x: 0.5, y: 0.5, width: 0.5, height: 0.5)
        case .firstThird: third(0, 1)
        case .centerThird: third(1, 1)
        case .lastThird: third(2, 1)
        case .firstTwoThirds: third(0, 2)
        case .lastTwoThirds: third(1, 2)
        case .maximize: CGRect(x: 0, y: 0, width: 1, height: 1)
        case .almostMaximize: CGRect(x: 0.05, y: 0.05, width: 0.9, height: 0.9)
        case .center, .nextDisplay, .previousDisplay, .restore: nil
        }
    }
}
