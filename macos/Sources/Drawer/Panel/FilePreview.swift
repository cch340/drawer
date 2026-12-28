import QuickLookUI
import SwiftUI

/// Quick Look inside Drawer's panel. Not `QLPreviewPanel`: that belongs to the app in front, which Drawer
/// isn't while its panel is open.
struct FilePreview: NSViewRepresentable {
    let file: PanelFile

    func makeNSView(context: Context) -> QLPreviewView {
        let view = QLPreviewView(frame: .zero, style: .normal) ?? QLPreviewView()
        view.autostarts = false // a video doesn't start talking
        view.previewItem = URL(fileURLWithPath: file.path) as NSURL
        return view
    }

    func updateNSView(_ view: QLPreviewView, context: Context) {
        let url = URL(fileURLWithPath: file.path) as NSURL
        if view.previewItem as? NSURL != url { view.previewItem = url }
    }

    static func dismantleNSView(_ view: QLPreviewView, coordinator: ()) { view.close() }
}
