# Tilemark

**Files:** `Tilemark/*.swift`

Moves and resizes the window in front with a shortcut: halves, quarters, thirds, maximize, center, the next display, and back to where it was. Mac only (Windows has Snap), and off until it's switched on in Settings › General (a new install's welcome window has it on).

macOS 15 and later tile windows themselves. Tilemark is for what they don't do: thirds, stepping through sizes, and carrying a layout to another display. Dragging to a screen edge is left to macOS.

## Files

| File | Does |
|---|---|
| `TileAction.swift` | The nineteen actions: title, default shortcut (Rectangle's), the part of the screen each fills, the menu's groups |
| `TileLayout.swift` | Where a window goes. Pure: `plan` takes the window, what's remembered about it and the displays, and returns what to do |
| `WindowMover.swift` | `TargetWindow`: finding the window in front, reading and setting its frame through Accessibility |
| `TilemarkController.swift` | One press: asks for the permission, plans, moves, remembers, and shows a toast when it can't |
| `TileIcon.swift` | The small pictures in the menu and Settings |
| `TilemarkChecks.swift` | The checks, and the live check |

Each `TileAction` is also a `CommandID` with the same raw value (`CommandID.tile`), so shortcuts, clashes and the menu work as for every other command. A check fails if one lacks the other. The menu shows them under **Tilemark**; Settings › Tilemark has their shortcuts.

## Rules

- **Coordinates** are Accessibility's throughout: global points from the top left of the main display. `TargetWindow.flipped` converts from and to AppKit's, in one place.
- **Again for another size:** a half pressed again becomes two thirds, then one third (`tilemarkCycles`), while the window is still where Tilemark put it (within 2 pt).
- **Thirds** go across a wide display and down a tall one.
- **Next display** goes left to right, then top to bottom, and around. A window in a layout gets the same layout there. That includes one macOS or the person tiled (`recognize`, within 10 pt, which covers macOS's margins). Any other window keeps its size, if it fits, and its place in between.
- **Restore** goes back to before the first of a run of Tilemark moves. Moving the window by hand ends the run. After Next Display it restores the old size on the display the window is on now. The last 50 windows are remembered, in memory only.
- **A window that can't be resized** is centered in its part. **One with a smallest size** bigger than its part is kept on the screen.

## Moving a window

1. `AXFocusedWindow` of the frontmost app, else its main window, else its first. A sheet stands for its window. Drawer's own windows are moved directly, not through Accessibility.
2. Full screen windows are left alone, with a toast.
3. `AXEnhancedUserInterface` is switched off around the move if it was on: it makes apps animate, and sizes come out wrong.
4. Size, position, size: macOS limits a size to the display the window is on, so the first size makes room and the second one counts.
5. The frame is read back, and again 200 ms later (`settle`), because some apps answer before they've finished.

Calls to an app time out after 1 s, so a stuck app can't hold Drawer up for long.

It needs Accessibility (`AXIsProcessTrusted`), the permission Clipmark's paste and Typemark use. Switching Tilemark on asks for it.

## Checking changes

- `--debug-tilemark-checks`: the actions and `TileLayout`, on made-up displays. Moves nothing.
- `--debug-tilemark-live`: the real thing, on two windows opened by a second harness process (one resizable, one fixed). It touches no other window. Needs the terminal to have Accessibility.
- `--debug-settings 5`: the Settings tab.

To try by hand, with the real app:

- [ ] Each shortcut in Safari, Finder, Terminal, and a web-based app (Slack, VS Code).
- [ ] Next and previous display with two displays: a half, a maximized and a free window, then Restore. Displays of different sizes, and one above the other.
- [ ] A full screen window: a toast, and nothing moves.
- [ ] Switching it on without the permission shows Drawer's dialog.
- [ ] Raycast or Rectangle with the same shortcuts: turned off there, a window moves once.
