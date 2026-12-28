import AppKit
@preconcurrency import AVFoundation
import SwiftUI

/// The editor's window: cut the ends off a recording, zoom into it, put it on a background, and
/// save it as a video or a GIF.
final class RecordingEditorController: NSWindowController, NSWindowDelegate {
    var onClose: ((RecordingEditorController) -> Void)?
    var onExported: ((FinishedRecording) -> Void)?
    let model: RecordingEditorModel

    static func open(_ url: URL) async throws -> RecordingEditorController {
        RecordingEditorController(try await RecordingEditorModel(url: url))
    }

    private init(_ model: RecordingEditorModel) {
        self.model = model
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1120, height: 720),
                              styleMask: [.titled, .closable, .miniaturizable, .resizable], backing: .buffered, defer: false)
        window.title = "Screenmark — \(model.url.lastPathComponent)"
        window.isReleasedWhenClosed = false
        super.init(window: window)
        window.delegate = self
        let host = NSHostingView(rootView: RecordingEditorView(model: model))
        host.sizingOptions = []
        window.contentView = host
        window.contentMinSize = NSSize(width: 820, height: 560)
        if let visible = (NSScreen.underMouse ?? NSScreen.main)?.visibleFrame {
            window.setContentSize(NSSize(width: min(1120, visible.width - 40), height: min(720, visible.height - 60)))
        }
        window.center()
        model.onExported = { [weak self] made in self?.onExported?(made) }
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    /// `quietly`: without taking the keyboard (the harness).
    func present(quietly: Bool = false) {
        if quietly { window?.orderFrontRegardless(); return }
        if let window { DockPresence.track(window) } // in the Dock and ⌘Tab while open
        NSApp.comeForward()
        window?.makeKeyAndOrderFront(nil)
    }

    /// File › Save (⌘S).
    @objc func saveDocument(_ sender: Any?) { model.save() }

    func windowWillClose(_ notification: Notification) {
        model.close()
        onClose?(self)
    }
}

private struct RecordingEditorView: View {
    @ObservedObject var model: RecordingEditorModel

    var body: some View {
        HStack(spacing: 0) {
            VStack(spacing: 10) {
                PlayerView(player: model.player)
                    .background(Color(nsColor: .underPageBackgroundColor))
                    .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
                    .onTapGesture { model.togglePlay() }
                controls
                RecordingTimelineView(model: model)
            }
            .padding(EdgeInsets(top: 14, leading: 16, bottom: 14, trailing: 12))
            .disabled(model.exported != nil)
            Divider()
            RecordingEditorSide(model: model).frame(width: 288)
        }
        .tint(Brand.accent)
    }

    private var controls: some View {
        HStack(spacing: 8) {
            Button { model.togglePlay() } label: { Image(systemName: model.playing ? "pause.fill" : "play.fill") }
                .keyboardShortcut(.space, modifiers: [])
                .buttonStyle(FlatButtonStyle(filled: true))
                .help(model.playing ? "Pause (Space)" : "Play (Space)")
                .accessibilityLabel(model.playing ? "Pause" : "Play")
            Text("\(Self.tenths(model.position - model.start)) / \(Self.tenths(model.end - model.start))")
                .font(.system(size: 13)).monospacedDigit()
            Spacer()
            if model.track != nil {
                Button { model.addZoom() } label: { ButtonLabel(title: "Zoom here", symbol: "plus") }
                    .buttonStyle(FlatButtonStyle(filled: true))
            }
            if model.isCut {
                Button { model.undoCut() } label: { ButtonLabel(title: "Undo cut") }
                    .buttonStyle(FlatButtonStyle(filled: true))
                    .help("Bring back the ends")
            }
        }
        .background {
            Button("Remove Zoom") { model.removeZoom() }
                .keyboardShortcut(.delete, modifiers: [])
                .disabled(model.zoom == nil)
                .opacity(0)
                .accessibilityHidden(true)
        }
    }

    /// "0:07.3".
    private static func tenths(_ ms: Double) -> String {
        let tenths = Int(max(ms, 0) / 100)
        return "\(RecordingFiles.clock(Double(tenths / 10))).\(tenths % 10)"
    }
}

/// The video, without a player's own controls.
private struct PlayerView: NSViewRepresentable {
    let player: AVPlayer

    final class View: NSView {
        override init(frame: NSRect) {
            super.init(frame: frame)
            layer = AVPlayerLayer()
            wantsLayer = true
        }
        required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }
    }

    func makeNSView(context: Context) -> View {
        let view = View()
        (view.layer as? AVPlayerLayer)?.player = player
        return view
    }

    func updateNSView(_ view: View, context: Context) {}
}

/// The recording from end to end, with handles that cut it, and its zooms underneath.
private struct RecordingTimelineView: View {
    @ObservedObject var model: RecordingEditorModel
    @State private var holding = false
    private static let edge = 10.0, bar = 40.0, lane = 28.0, gap = 6.0

    private var hasLane: Bool { model.track != nil }

    var body: some View {
        GeometryReader { space in
            let width = max(space.size.width - 2 * Self.edge, 1)
            Canvas { ctx, size in draw(ctx, width, size.height) }
                .contentShape(Rectangle())
                .gesture(DragGesture(minimumDistance: 0)
                    .onChanged { drag in
                        if !holding {
                            holding = true
                            model.take(hold(at: drag.startLocation, width))
                        }
                        model.drag(to: ms(drag.location.x, width))
                    }
                    .onEnded { _ in
                        holding = false
                        model.letGo()
                    })
                .onContinuousHover { phase in
                    guard case .active(let at) = phase, !holding else { return }
                    switch hold(at: at, width) {
                    case .start, .end, .zoomStart, .zoomEnd: NSCursor.resizeLeftRight.set()
                    case .zoom: NSCursor.openHand.set()
                    case .play: NSCursor.arrow.set()
                    }
                }
                .onHover { if !$0 { NSCursor.arrow.set() } }
        }
        .frame(height: hasLane ? Self.bar + Self.gap + Self.lane : Self.bar + 4)
        .accessibilityElement()
        .accessibilityLabel("Timeline")
        .accessibilityValue(RecordingFiles.clock(model.position / 1000))
        .accessibilityAdjustableAction { model.seek(model.position + ($0 == .increment ? 1000 : -1000)) }
    }

    private func x(_ ms: Double, _ width: Double) -> Double { Self.edge + ms / model.length * width }
    private func ms(_ x: Double, _ width: Double) -> Double { min(max((x - Self.edge) / width, 0), 1) * model.length }

    private func hold(at p: CGPoint, _ width: Double) -> RecordingEditorModel.Hold {
        if hasLane, p.y > Self.bar + 2 {
            for (i, z) in model.look.zooms.enumerated().reversed() {
                let l = x(z.from, width), r = x(z.to, width)
                guard p.x >= l - 4, p.x <= r + 4 else { continue }
                let edge = min(8, (r - l) / 3)
                if p.x < l + edge { return .zoomStart(i) }
                if p.x > r - edge { return .zoomEnd(i) }
                return .zoom(i, ms(p.x, width) - z.from)
            }
        }
        let toStart = abs(p.x - x(model.start, width)), toEnd = abs(p.x - x(model.end, width))
        if min(toStart, toEnd) < 9 { return toStart <= toEnd ? .start : .end }
        return .play
    }

    private func draw(_ ctx: GraphicsContext, _ width: Double, _ height: Double) {
        func round(_ rect: CGRect, _ radius: Double) -> Path { Path(roundedRect: rect, cornerRadius: radius, style: .continuous) }
        let accent = Brand.accent, middle = Self.bar / 2
        ctx.fill(round(CGRect(x: Self.edge, y: 0, width: width, height: Self.bar), 7), with: .color(.primary.opacity(0.07)))
        let left = x(model.start, width), right = x(model.end, width)
        let kept = CGRect(x: left, y: 0, width: right - left, height: Self.bar)
        ctx.fill(round(kept, 7), with: .color(accent.opacity(0.16)))
        for click in model.track?.clicks ?? [] {
            ctx.fill(Path(ellipseIn: CGRect(x: x(click.time, width) - 3, y: middle - 3, width: 6, height: 6)), with: .color(.secondary))
        }
        ctx.stroke(round(kept.insetBy(dx: 1, dy: 1), 6), with: .color(accent), lineWidth: 2)
        for at in [left, right] {
            ctx.fill(round(CGRect(x: at - 5, y: 0, width: 10, height: Self.bar), 4), with: .color(accent))
            ctx.fill(round(CGRect(x: at - 1, y: middle - 7, width: 2, height: 14), 1), with: .color(.white))
        }
        if hasLane {
            let lane = CGRect(x: Self.edge, y: Self.bar + Self.gap, width: width, height: Self.lane)
            ctx.fill(round(lane, 7), with: .color(.primary.opacity(0.05)))
            for (i, z) in model.look.zooms.enumerated() {
                let block = CGRect(x: x(z.from, width) + 1, y: lane.minY + 2, width: max(x(z.to, width) - x(z.from, width) - 2, 2), height: lane.height - 4)
                ctx.fill(round(block, 5), with: .color(accent.opacity(model.zoom == i ? 1 : 0.55)))
                if block.width > 44 {
                    ctx.draw(Text(String(format: "%.1f×", z.scale)).font(.system(size: 12, weight: .medium)).foregroundStyle(.white), at: CGPoint(x: block.midX, y: block.midY))
                }
            }
            if model.look.zooms.isEmpty {
                ctx.draw(Text("No zooms: “Zoom here” adds one").font(.system(size: 12)).foregroundStyle(.secondary), at: CGPoint(x: lane.midX, y: lane.midY))
            }
        }
        ctx.fill(Path(CGRect(x: x(model.position, width) - 1, y: 0, width: 2, height: height)), with: .color(.primary))
    }
}

/// The choices at the side, and Save.
private struct RecordingEditorSide: View {
    @ObservedObject var model: RecordingEditorModel

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    shape
                    background
                    if let track = model.track {
                        zoom(track)
                        pointer(track)
                    } else {
                        note("To zoom and to change the pointer afterwards, turn on “Zoom and polish afterwards” in the bar before recording.")
                    }
                }
                .padding(16)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .disabled(model.exported != nil)
            Divider()
            save.padding(16)
        }
    }

    private func heading(_ text: String) -> some View { Text(text).font(.system(size: 13, weight: .semibold)) }

    private func note(_ text: String) -> some View {
        Text(text).font(.system(size: 12)).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
    }

    private func chip(_ title: String, _ chosen: Bool, _ action: @escaping () -> Void) -> some View {
        Button(action: action) { ButtonLabel(title: title) }
            .buttonStyle(FlatButtonStyle(prominent: chosen, filled: true))
            .accessibilityAddTraits(chosen ? .isSelected : [])
    }

    private func slider(_ title: String, _ value: Binding<Double>, _ range: ClosedRange<Double>, _ text: String) -> some View {
        VStack(spacing: 2) {
            HStack {
                Text(title).font(.system(size: 12.5))
                Spacer()
                Text(text).font(.system(size: 12)).monospacedDigit().foregroundStyle(.secondary)
            }
            Slider(value: value, in: range).controlSize(.small).accessibilityLabel(title)
        }
    }

    private func toggle(_ title: String, _ on: Binding<Bool>) -> some View {
        Toggle(isOn: on) { Text(title).font(.system(size: 12.5)).frame(maxWidth: .infinity, alignment: .leading) }
            .toggleStyle(.switch)
            .controlSize(.small)
    }

    private var shape: some View {
        VStack(alignment: .leading, spacing: 8) {
            heading("Shape")
            HStack(spacing: 5) {
                ForEach(RecordingLook.Shape.allCases, id: \.self) { shape in
                    chip(shape.title, model.look.shape == shape) { model.look.shape = shape }
                }
            }
        }
    }

    private var background: some View {
        VStack(alignment: .leading, spacing: 8) {
            heading("Background")
            LazyVGrid(columns: Array(repeating: GridItem(.fixed(44), spacing: 8), count: 5), alignment: .leading, spacing: 8) {
                swatch(nil)
                ForEach(RecordingLook.backgrounds.indices, id: \.self) { swatch($0) }
            }
            if model.look.background != nil {
                slider("Space around", $model.look.padding, 0...0.2, "\(Int((model.look.padding * 100).rounded()))%")
            }
        }
    }

    private func swatch(_ index: Int?) -> some View {
        let chosen = model.look.background == index
        let name = index.map { RecordingLook.backgrounds[$0].name } ?? "None"
        let shape = RoundedRectangle(cornerRadius: 7, style: .continuous)
        return Button { model.look.background = index } label: {
            ZStack {
                if let index {
                    let colors = [RecordingLook.backgrounds[index].from, RecordingLook.backgrounds[index].to].map { Color(cgColor: RecordingLook.color($0)) }
                    shape.fill(LinearGradient(colors: colors, startPoint: .topLeading, endPoint: .bottomTrailing))
                } else {
                    shape.fill(Color.primary.opacity(0.07))
                    Text("None").font(.system(size: 11, weight: .medium))
                }
                shape.strokeBorder(Color.primary.opacity(0.15), lineWidth: 0.5)
            }
            .frame(width: 38, height: 28)
            .padding(3)
            .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(chosen ? Brand.accent : .clear, lineWidth: 2))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(name)
        .accessibilityLabel(name)
        .accessibilityAddTraits(chosen ? .isSelected : [])
    }

    private func zoom(_ track: RecordingTrack) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            heading("Zoom")
            if let i = model.zoom, model.look.zooms.indices.contains(i) {
                slider("Amount", Binding(get: { model.look.zooms.indices.contains(i) ? model.look.zooms[i].scale : 1.2 },
                                         set: { if model.look.zooms.indices.contains(i) { model.look.zooms[i].scale = $0 } }),
                       1.2...4, String(format: "%.1f×", model.look.zooms[i].scale))
                Button { model.removeZoom() } label: { ButtonLabel(title: "Remove this zoom", symbol: "trash") }
                    .buttonStyle(FlatButtonStyle(filled: true))
                    .help("Remove (Delete)")
            } else {
                note("Click a zoom under the timeline to change it. Drag it to move it, or its ends to make it longer.")
                HStack(spacing: 6) {
                    if !track.clicks.isEmpty {
                        chip("Around clicks", false) { model.look.zooms = RecordingZoom.automatic(track.clicks, length: model.length) }
                            .help("Zoom in wherever something was clicked")
                    }
                    if !model.look.zooms.isEmpty { chip("Remove all", false) { model.look.zooms = [] } }
                }
            }
        }
    }

    private func pointer(_ track: RecordingTrack) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            heading("Pointer")
            slider("Size", $model.look.pointer, 0.5...4, String(format: "%.1f×", model.look.pointer))
            toggle("Steady movement", $model.look.smooth)
            toggle("Rings around clicks", $model.look.clicks)
            if !track.keys.isEmpty { toggle("Shortcuts pressed", $model.look.keys) }
        }
    }

    @ViewBuilder private var save: some View {
        if let part = model.exported {
            VStack(alignment: .leading, spacing: 8) {
                Text("Saving… \(Int(part * 100))%").font(.system(size: 13, weight: .medium)).monospacedDigit()
                ProgressView(value: part)
                chip("Cancel", false) { model.cancelSave() }
            }
        } else {
            VStack(alignment: .leading, spacing: 10) {
                heading("Save as")
                HStack(spacing: 5) {
                    chip("Video", model.kind == .video) { model.kind = .video }
                    chip("GIF", model.kind == .gif) { model.kind = .gif }
                }
                if model.kind == .gif {
                    HStack(spacing: 5) {
                        ForEach(RecordingExport.GifSize.sides, id: \.self) { side in
                            chip("\(side)", model.gif.side == side) { model.gif.side = side }.help("At most \(side) pixels wide or high")
                        }
                    }
                    HStack(spacing: 5) {
                        ForEach(RecordingExport.GifSize.speeds, id: \.self) { fps in chip("\(fps) fps", model.gif.fps == fps) { model.gif.fps = fps } }
                    }
                    note(guess)
                }
                Button { model.save() } label: { ButtonLabel(title: model.kind == .gif ? "Save GIF" : "Save Video").frame(maxWidth: .infinity) }
                    .buttonStyle(FlatButtonStyle(prominent: true))
                    .help("Saved next to the recording, which stays as it is (⌘S)")
            }
        }
    }

    private var guess: String {
        switch model.guess {
        case .working: "Working out the size…"
        case .bytes(let bytes): "About \(RecordingFiles.size(bytes))"
        case .unknown: "The size can't be worked out"
        }
    }
}
