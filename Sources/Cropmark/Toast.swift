import AppKit
import SwiftUI

/// A small glass message near the top of the screen that fades away.
/// It never takes focus or blocks clicks.
@MainActor
enum Toast {
    private static var panel: NSPanel?
    private static var hideTask: Task<Void, Never>?

    static func show(_ title: String, detail: String? = nil, symbol: String = "checkmark.circle.fill",
                     duration: TimeInterval = 1.8) {
        hideTask?.cancel()
        panel?.orderOut(nil)

        let host = NSHostingView(rootView: ToastView(title: title, detail: detail, symbol: symbol))
        // Room around the capsule for its shadow.
        let size = host.fittingSize
        host.frame = NSRect(origin: .zero, size: size)

        let panel = NSPanel(contentRect: NSRect(origin: .zero, size: size),
                            styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = false
        panel.level = .statusBar
        panel.ignoresMouseEvents = true
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary]
        panel.contentView = host

        let visible = (NSScreen.underMouse ?? NSScreen.main)?.visibleFrame ?? .zero
        panel.setFrameOrigin(NSPoint(x: visible.midX - size.width / 2, y: visible.maxY - size.height - 36))
        panel.alphaValue = 0
        panel.orderFrontRegardless()
        self.panel = panel

        hideTask = Task {
            await NSAnimationContext.runAnimationGroup { context in
                context.duration = 0.15
                panel.animator().alphaValue = 1
            }
            try? await Task.sleep(for: .seconds(duration))
            guard !Task.isCancelled else { return }
            await NSAnimationContext.runAnimationGroup { context in
                context.duration = 0.3
                panel.animator().alphaValue = 0
            }
            guard !Task.isCancelled else { return }
            panel.orderOut(nil)
        }
    }
}

private struct ToastView: View {
    let title: String
    let detail: String?
    let symbol: String

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: symbol)
                .font(.system(size: 17, weight: .semibold))
                .foregroundStyle(Brand.accent)
                .frame(width: 22)
            VStack(alignment: .leading, spacing: 1) {
                Text(title)
                    .font(.system(size: 13, weight: .semibold))
                if let detail, !detail.isEmpty {
                    Text(detail)
                        .font(.system(size: 11.5))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .truncationMode(.tail)
                }
            }
            .frame(maxWidth: 340, alignment: .leading)
        }
        .padding(.leading, 14)
        .padding(.trailing, 20)
        .padding(.vertical, 10)
        .glass(in: Capsule())
        .shadow(color: .black.opacity(0.18), radius: 12, y: 4)
        .padding(16)
    }
}
