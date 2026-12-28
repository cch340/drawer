import AppKit
import SwiftUI

/// A panel that takes the keys while the app in front stays in front: Typemark's search and form,
/// Text actions, and Drawer's own panel. It opens a little above the middle of the screen the
/// pointer is on, with the focus in its first text field.
@MainActor
final class FloatingPanel {
    private(set) var window: ClipmarkPanel?
    private var monitor: Any?

    /// - keys: gets the keys first; true means it used one.
    /// - onLeave: the panel lost the keys (a click elsewhere).
    init(_ view: some View, sharing: NSWindow.SharingType = .readOnly, events: NSEvent.EventTypeMask = .keyDown,
         keys: @escaping (NSEvent) -> Bool, onLeave: @escaping () -> Void) {
        let host = NSHostingView(rootView: view)
        host.frame = NSRect(origin: .zero, size: host.fittingSize)
        host.autoresizingMask = [.width, .height]
        // Always drawn as active: Drawer isn't the app in front, and an inactive material is flat gray.
        let background = NSVisualEffectView(frame: host.frame)
        background.material = .popover
        background.blendingMode = .behindWindow
        background.state = .active
        background.wantsLayer = true
        background.layer?.cornerRadius = 14
        background.layer?.cornerCurve = .continuous
        background.layer?.masksToBounds = true
        background.addSubview(host)
        let panel = ClipmarkPanel(contentRect: host.frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = true
        panel.level = .popUpMenu
        panel.isReleasedWhenClosed = false
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .transient]
        panel.hidesOnDeactivate = false
        panel.sharingType = sharing
        CaptureVisibility.show(panel)
        panel.contentView = background
        panel.onResignKey = onLeave
        if let visible = (NSScreen.underMouse ?? NSScreen.main)?.visibleFrame {
            panel.setFrameOrigin(NSPoint(x: visible.midX - host.frame.width / 2,
                                         y: max(visible.minY, visible.midY - host.frame.height / 2 + visible.height * 0.08)))
        }
        window = panel
        panel.makeKeyAndOrderFront(nil)
        focusFirstField()
        Task { [weak self] in // SwiftUI makes the field in its first layout
            try? await Task.sleep(for: .milliseconds(50))
            if let self, let window = self.window, !(window.firstResponder is NSTextView) { self.focusFirstField() }
        }
        monitor = NSEvent.addLocalMonitorForEvents(matching: events) { [weak self] event in
            let handled = MainActor.assumeIsolated {
                guard let self, let window = self.window, event.window === window else { return false }
                // Return and Esc belong to an input method while it's writing.
                if (window.firstResponder as? NSTextView)?.hasMarkedText() == true { return false }
                return keys(event)
            }
            return handled ? nil : event
        }
    }

    /// Makes it wider or narrower around its middle, staying on the screen.
    func setWidth(_ width: CGFloat) {
        guard let window else { return }
        var frame = window.frame
        frame.origin.x -= (width - frame.width) / 2
        frame.size.width = width
        if let visible = window.screen?.visibleFrame { frame.origin.x = max(visible.minX, min(frame.minX, visible.maxX - width)) }
        window.setFrame(frame, display: true)
    }

    private func focusFirstField() {
        func field(in view: NSView) -> NSTextField? {
            if let f = view as? NSTextField, f.isEditable { return f }
            for sub in view.subviews { if let f = field(in: sub) { return f } }
            return nil
        }
        guard let window, let view = window.contentView else { return }
        view.layoutSubtreeIfNeeded()
        if let first = field(in: view) { window.makeFirstResponder(first) }
    }

    func close() {
        guard let window else { return }
        self.window = nil
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
        window.onResignKey = nil
        window.orderOut(nil)
    }
}
