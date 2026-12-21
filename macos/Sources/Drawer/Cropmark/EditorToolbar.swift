import AppKit
import SwiftUI

/// What the editor's toolbar shows, kept current by `EditorWindowController`.
@MainActor
final class EditorBarModel: ObservableObject {
    /// Editing a Clipmark image: Update Clip leads the bar, and Split Rows is gone.
    let forClip: Bool
    @Published var canUndo = false
    @Published var canRedo = false
    /// "Undo Box" and "Redo Box", for the tooltips.
    @Published var undoTitle = "Undo"
    @Published var redoTitle = "Redo"
    /// Just copied: Copy says so for a moment.
    @Published var copied = false

    init(forClip: Bool) { self.forClip = forClip }
}

/// The editor's toolbar, in the same order as on Windows: Undo and Redo; Copy (the one accent
/// button), Save, Drag, Pin, Copy Text and Split Rows; zoom on the right.
///
/// It isn't an `NSToolbar`, which moves buttons into an overflow menu when the window is narrow.
/// Here nothing can shrink, so the bar's fitting size is the width it needs, and the window is
/// kept at least that wide (`EditorWindowController.updateMinWidth`).
struct EditorToolbar: View {
    static let height: CGFloat = 44

    enum Action { case undo, redo, updateClip, copy, save, pin, copyText, splitRows }

    @ObservedObject var model: EditorBarModel
    /// Redraws the accent button when the accent changes in Settings.
    @ObservedObject private var prefs = Preferences.shared
    let zoomControl: NSView
    let dragImage: () -> (CGImage, CGFloat)?
    let onAction: (Action) -> Void
    /// The width of what's in the bar changed.
    let onWidthChange: () -> Void

    var body: some View {
        HStack(spacing: 0) {
            buttons
                .fixedSize()
                .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { _ in onWidthChange() }
            Spacer(minLength: 16)
            ViewHost(view: zoomControl)
                .fixedSize()
                .help("Zoom out (⌘−), zoom presets, zoom in (⌘+). Pinch or ⌘-scroll also zooms.")
        }
        .padding(.horizontal, 12)
        .frame(height: Self.height)
    }

    private var buttons: some View {
        HStack(spacing: 4) {
            icon("arrow.uturn.backward", "\(model.undoTitle) (⌘Z)", .undo).disabled(!model.canUndo)
            icon("arrow.uturn.forward", "\(model.redoTitle) (⇧⌘Z)", .redo).disabled(!model.canRedo)
            Divider().frame(height: 20).padding(.horizontal, 4)
            if model.forClip {
                button("Update Clip", "checkmark", "Replace the clip in Clipmark with this picture, and close", .updateClip, prominent: true)
            }
            copyButton
            button("Save", "square.and.arrow.down", "Save as PNG (⌘S)", .save)
            ButtonLabel(title: "Drag", symbol: "hand.draw")
                .padding(.horizontal, 9)
                .frame(minHeight: 28)
                .overlay(DragHandle(image: dragImage))
                .help("Drag the image into another app")
            button("Pin", "pin", "Pin: float this screenshot above all windows", .pin)
            button("Copy Text", "text.viewfinder", "Copy the text in this screenshot", .copyText)
            if !model.forClip {
                button("Split Rows", "tablecells", "Cut a table into one image per row, for Clipmark", .splitRows)
            }
        }
    }

    /// As wide as "Copied" from the start, so the buttons after it don't move when it's pressed.
    private var copyButton: some View {
        Button { onAction(.copy) } label: {
            ZStack {
                ButtonLabel(title: "Copied", symbol: "doc.on.doc").hidden()
                ButtonLabel(title: model.copied ? "Copied" : "Copy", symbol: model.copied ? "checkmark" : "doc.on.doc")
            }
        }
        .buttonStyle(FlatButtonStyle(prominent: !model.forClip))
        .help("Copy to clipboard (⌘C)")
    }

    private func button(_ title: String, _ symbol: String, _ tip: String, _ action: Action, prominent: Bool = false) -> some View {
        Button { onAction(action) } label: { ButtonLabel(title: title, symbol: symbol) }
            .buttonStyle(FlatButtonStyle(prominent: prominent))
            .help(tip)
    }

    private func icon(_ symbol: String, _ tip: String, _ action: Action) -> some View {
        Button { onAction(action) } label: { Image(systemName: symbol).font(.system(size: 13, weight: .medium)) }
            .buttonStyle(FlatButtonStyle())
            .help(tip)
            .accessibilityLabel(action == .undo ? "Undo" : "Redo")
    }
}

/// An AppKit view that the window controller owns.
private struct ViewHost: NSViewRepresentable {
    let view: NSView
    func makeNSView(context: Context) -> NSView { view }
    func updateNSView(_ view: NSView, context: Context) {}
}

/// Lies over the Drag label: press and move to drag the finished image out.
private struct DragHandle: NSViewRepresentable {
    let image: () -> (CGImage, CGFloat)?

    func makeNSView(context: Context) -> DragSourceView {
        let view = DragSourceView()
        view.imageProvider = image
        return view
    }

    func updateNSView(_ view: DragSourceView, context: Context) {
        view.imageProvider = image
    }
}
