import AppKit
import SwiftUI

/// Scrolling capture: after the user picks an area, show a dashed border around it
/// and a small panel, then grab that area about 10 times a second while the user
/// scrolls, stitching the frames into one tall image.
/// Full page capture (`auto`) is the same session, but Cropmark does the scrolling
/// (`FullPageCapture`).
@MainActor
final class ScrollingCaptureSession {
    private let displayID: CGDirectDisplayID
    private let rect: CGRect          // points, top-left origin, relative to the display
    private let scale: CGFloat
    private let auto: Bool
    private let onFinish: (CGImage?, CGFloat) -> Void
    private var page: ScreenPage?

    private let stitcher = ScrollStitcher()
    private var loop: Task<Void, Never>?
    private var border: NSWindow?
    private var panel: NSPanel?
    private let status = ScrollStatus()
    private var finished = false

    init(displayID: CGDirectDisplayID, rect: CGRect, scale: CGFloat, auto: Bool = false,
         onFinish: @escaping (CGImage?, CGFloat) -> Void) {
        self.displayID = displayID
        self.rect = rect
        self.scale = scale
        self.auto = auto
        self.onFinish = onFinish
        status.auto = auto
    }

    func start() {
        showChrome()
        loop = Task { [weak self] in await self?.run() }
    }

    private func run() async {
        let capturer: RegionCapturer
        do {
            capturer = try await RegionCapturer.make(displayID: displayID, rect: rect, scale: scale, own: CaptureVisibility.windows)
        } catch {
            status.problem = "Couldn't start: \(error.localizedDescription)"
            return
        }
        if auto { return await runAuto(capturer) }
        while !Task.isCancelled, !finished {
            do {
                let frame = try await capturer.capture()
                let outcome = await stitcher.add(frame)
                let height = await stitcher.height
                show(outcome, height: height)
                if case .full = outcome {
                    finish(keep: true)
                    return
                }
            } catch {
                status.problem = "Capture failed: \(error.localizedDescription)"
            }
            try? await Task.sleep(for: .milliseconds(100))
        }
    }

    /// Cropmark scrolls: to the top, then down to the end, then the result goes out as if Done was pressed.
    private func runAuto(_ capturer: RegionCapturer) async {
        let page = ScreenPage(capturer: capturer, displayID: displayID, rect: rect)
        self.page = page
        let completed = await FullPageCapture.run(
            page: page, stitcher: stitcher,
            isStopped: { [weak self] in Task.isCancelled || self?.finished ?? true },
            report: { [weak self] progress in
                guard let self else { return }
                switch progress {
                case .rewinding: status.rewinding = true
                case .step(let outcome, let height):
                    status.rewinding = false
                    show(outcome, height: height)
                case .problem(let message): status.problem = message
                case .finished: break
                }
            },
            wait: { try? await Task.sleep(for: $0) })
        if completed { finish(keep: true) }
    }

    private func show(_ outcome: ScrollStitcher.Outcome, height: Int) {
        status.pixels = height
        status.problem = nil
        if case .lostTrack = outcome { status.lostTrack = true }
        if case .added = outcome { status.lostTrack = false }
    }

    private func finish(keep: Bool) {
        guard !finished else { return }
        finished = true
        loop?.cancel()
        page?.restorePointer()
        page = nil
        border?.orderOut(nil)
        panel?.orderOut(nil)
        border = nil
        panel = nil
        guard keep else { return onFinish(nil, scale) }
        Task {
            let image = await stitcher.compose()
            onFinish(image?.cgImage, scale)
        }
    }

    // MARK: - Border and panel

    private func showChrome() {
        guard let screen = NSScreen.screens.first(where: { $0.displayID == displayID }) else { return }
        // Display-local top-left points → global AppKit coordinates (bottom-left origin).
        let global = NSRect(x: screen.frame.minX + rect.minX, y: screen.frame.maxY - rect.maxY,
                            width: rect.width, height: rect.height)

        // The border sits just outside the area (and our windows are left out of captures anyway).
        let border = NSWindow(contentRect: global.insetBy(dx: -CaptureAreaView.margin, dy: -CaptureAreaView.margin), styleMask: .borderless,
                              backing: .buffered, defer: false)
        border.isOpaque = false
        border.backgroundColor = .clear
        border.ignoresMouseEvents = true // scrolling passes through to the app underneath
        border.hasShadow = false
        border.level = .floating
        border.isReleasedWhenClosed = false
        border.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        border.contentView = CaptureAreaView()
        border.orderFrontRegardless()
        self.border = border

        let panel = makePanel()
        let size = panel.frame.size
        let visible = screen.visibleFrame
        var origin = NSPoint(x: global.midX - size.width / 2, y: global.minY - size.height - 24)
        if origin.y < visible.minY + 8 { origin.y = global.maxY + 24 }                     // no room below: go above
        if origin.y + size.height > visible.maxY - 8 { origin.y = global.minY + 16 }       // no room above: inside, at the bottom
        origin.x = min(max(origin.x, visible.minX + 8), visible.maxX - size.width - 8)
        panel.setFrameOrigin(origin)
        panel.orderFrontRegardless()
        panel.makeKey()
        self.panel = panel
    }

    private func makePanel() -> NSPanel {
        let view = ScrollPanel(status: status,
                               onDone: { [weak self] in self?.finish(keep: true) },
                               onCancel: { [weak self] in self?.finish(keep: false) })
        let host = NSHostingView(rootView: view)
        let size = host.fittingSize
        host.frame = NSRect(origin: .zero, size: size)

        let panel = KeyablePanel(contentRect: NSRect(origin: .zero, size: size),
                                 styleMask: [.borderless], backing: .buffered, defer: false)
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = false
        panel.level = .floating
        panel.isReleasedWhenClosed = false
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        panel.contentView = host
        return panel
    }
}

/// Live progress for the scrolling panel.
@MainActor
final class ScrollStatus: ObservableObject {
    @Published var pixels = 0
    @Published var lostTrack = false
    @Published var problem: String?
    /// Full page capture: Cropmark scrolls, not the user.
    @Published var auto = false
    @Published var rewinding = false
}

private struct ScrollPanel: View {
    @ObservedObject var status: ScrollStatus
    let onDone: () -> Void
    let onCancel: () -> Void

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: status.problem != nil || (status.lostTrack && !status.auto)
                  ? "exclamationmark.triangle.fill" : (status.rewinding ? "arrow.up.circle.fill" : "arrow.down.circle.fill"))
                .font(.system(size: 18, weight: .semibold))
                .foregroundStyle(status.problem != nil || (status.lostTrack && !status.auto) ? Color.orange : Brand.accent)
            VStack(alignment: .leading, spacing: 1) {
                Text(title)
                    .font(.system(size: 13, weight: .semibold))
                Text(detail)
                    .font(.system(size: 11.5))
                    .foregroundStyle(.secondary)
                    .monospacedDigit()
                    .lineLimit(1)
            }
            .frame(width: 220, alignment: .leading)
            Button("Cancel", action: onCancel)
                .keyboardShortcut(.cancelAction)
                .glassButtonStyle()
            Button("Done", action: onDone)
                .keyboardShortcut(.defaultAction)
                .glassButtonStyle(prominent: true)
                .tint(Brand.accent)
        }
        .controlSize(.large)
        .padding(.leading, 16)
        .padding(.trailing, 10)
        .padding(.vertical, 10)
        .glass(in: Capsule())
        .shadow(color: .black.opacity(0.18), radius: 12, y: 4)
        .padding(16)
    }

    private var title: String {
        if status.problem != nil { return "Can't capture" }
        if status.auto { return status.rewinding ? "Going to the top…" : "Capturing the page…" }
        return status.lostTrack ? "Lost track" : "Scroll down slowly"
    }

    private var detail: String {
        if let problem = status.problem { return problem }
        if status.auto {
            return status.rewinding ? "Leave the mouse alone" : "\(status.pixels.formatted()) px · Done stops here"
        }
        if status.lostTrack { return "Scroll back a little, then go slower" }
        return "\(status.pixels.formatted()) px captured"
    }
}

/// Borderless panels can't take key status by default; this one needs it for Return / Esc.
final class KeyablePanel: NSPanel {
    override var canBecomeKey: Bool { true }
}

/// Crop marks around the area being captured (or recorded, by Screenmark), drawn just outside it.
final class CaptureAreaView: NSView {
    static let margin: CGFloat = 28

    override func draw(_ dirtyRect: NSRect) {
        let area = bounds.insetBy(dx: Self.margin, dy: Self.margin)
        let edge = NSBezierPath(rect: area.insetBy(dx: -1.5, dy: -1.5))
        edge.lineWidth = 1
        edge.setLineDash([5, 4], count: 2, phase: 0)
        Brand.accentColor.withAlphaComponent(0.8).setStroke()
        edge.stroke()
        CropMarks.draw(around: area, color: Brand.accentColor, lineWidth: 2.5, length: 16, gap: 6)
    }
}
