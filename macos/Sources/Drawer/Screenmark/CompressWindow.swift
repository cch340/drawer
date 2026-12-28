import AppKit
import SwiftUI

/// What Compress a Video has open: the video, how small to make it, and how far that is.
@MainActor
final class CompressModel: ObservableObject {
    let source: VideoCompressor.Source
    let picture: CGImage?
    @Published private(set) var goal = VideoCompressor.Goal.balanced
    /// The limit chosen last, for when "Size limit" is chosen again.
    @Published private(set) var limit: Int
    /// How far it is; nil when it isn't being made.
    @Published private(set) var part: Double?
    /// Why the last try failed.
    @Published private(set) var failed: String?

    var onMade: (FinishedRecording) -> Void = { _ in }
    private var progress: RecordingExport.Progress?
    private var making: Task<Void, Never>?

    init(_ source: VideoCompressor.Source, picture: CGImage?) {
        self.source = source
        self.picture = picture
        // The biggest file most email takes, or less if it's that small already.
        let megabyte = VideoCompressor.megabyte
        limit = (VideoCompressor.limits.last { $0 <= 25 && $0 * megabyte < source.bytes } ?? VideoCompressor.limits[0]) * megabyte
    }

    var plan: Result<VideoCompressor.Plan, RecordingError> { VideoCompressor.plan(source, goal) }

    var isLimited: Bool { if case .limit = goal { true } else { false } }

    func choose(_ goal: VideoCompressor.Goal) {
        self.goal = goal
        if case .limit(let bytes) = goal { limit = bytes }
        failed = nil
    }

    func start() {
        guard making == nil, case .success(let plan) = plan else { return }
        let progress = RecordingExport.Progress(), source = source
        self.progress = progress
        part = 0
        failed = nil
        let watch = Task {
            while !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(100))
                if part != nil, !Task.isCancelled { part = progress.part }
            }
        }
        making = Task {
            defer {
                watch.cancel()
                (self.progress, making, part) = (nil, nil, nil)
            }
            do {
                let url = try await RecordingFiles.make(beside: source.url, "compressed", "mp4") { to in
                    try await VideoCompressor.make(source, plan, to: to, progress: progress)
                }
                var made = try await RecordingFiles.describe(url, edited: true)
                made.was = source.bytes
                onMade(made)
            } catch {
                if !progress.isCancelled { failed = error.localizedDescription }
            }
        }
    }

    func cancel() { progress?.cancel() }

    /// Ends it and waits until nothing of it is left, for quitting.
    func finish() async {
        cancel()
        await making?.value
    }
}

/// The window that makes a video smaller.
final class CompressController: NSWindowController, NSWindowDelegate {
    var onClose: ((CompressController) -> Void)?
    let model: CompressModel

    static func open(_ url: URL) async throws -> CompressController {
        let source = try await VideoCompressor.open(url)
        return CompressController(CompressModel(source, picture: try? await RecordingFiles.describe(url).picture))
    }

    private init(_ model: CompressModel) {
        self.model = model
        let window = NSWindow(contentRect: .zero, styleMask: [.titled, .closable, .miniaturizable], backing: .buffered, defer: false)
        window.title = "Compress a Video"
        window.isReleasedWhenClosed = false
        super.init(window: window)
        window.delegate = self
        // As high as what's in it, which changes with the choices.
        window.contentViewController = NSHostingController(rootView: CompressView(model: model))
        window.center()
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    /// `quietly`: without taking the keyboard (the harness).
    func present(quietly: Bool = false) {
        if quietly { window?.orderFrontRegardless(); return }
        if let window { DockPresence.track(window) } // in the Dock and ⌘Tab while open
        NSApp.comeForward()
        window?.makeKeyAndOrderFront(nil)
    }

    func windowWillClose(_ notification: Notification) {
        model.cancel()
        onClose?(self)
    }
}

private struct CompressView: View {
    @ObservedObject var model: CompressModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            picture
            VStack(alignment: .leading, spacing: 2) {
                Text(model.source.url.lastPathComponent).font(.system(size: 13, weight: .medium)).lineLimit(1).truncationMode(.middle).help(model.source.url.path)
                note("\(size(model.source.size))  ·  \(RecordingFiles.clock(model.source.seconds))  ·  \(RecordingFiles.size(model.source.bytes))")
            }
            if let part = model.part { making(part) } else { choices }
        }
        .padding(16)
        .frame(width: 460)
        .fixedSize(horizontal: false, vertical: true)
        .tint(Brand.accent)
    }

    private var picture: some View {
        ZStack {
            Color(red: 0.07, green: 0.07, blue: 0.08)
            if let image = model.picture {
                Image(decorative: image, scale: 1).resizable().interpolation(.high).aspectRatio(contentMode: .fit)
            }
        }
        .frame(height: 190)
        .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
    }

    private func size(_ size: CGSize) -> String { "\(Int(size.width)) × \(Int(size.height))" }

    private func note(_ text: String) -> some View {
        Text(verbatim: text).font(.system(size: 12)).monospacedDigit().foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
    }

    private func chip(_ title: String, _ chosen: Bool, _ action: @escaping () -> Void) -> some View {
        Button(action: action) { ButtonLabel(title: title) }
            .buttonStyle(FlatButtonStyle(prominent: chosen, filled: true))
            .accessibilityAddTraits(chosen ? .isSelected : [])
    }

    private func making(_ part: Double) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Compressing… \(Int(part * 100))%").font(.system(size: 13, weight: .medium)).monospacedDigit()
            ProgressView(value: part)
            Button { model.cancel() } label: { ButtonLabel(title: "Cancel") }
                .buttonStyle(FlatButtonStyle(filled: true))
                .keyboardShortcut(.cancelAction)
        }
    }

    @ViewBuilder private var choices: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 5) {
                chip("Best quality", model.goal == .best) { model.choose(.best) }.help("Hard to tell from the original")
                chip("Balanced", model.goal == .balanced) { model.choose(.balanced) }.help("At most 1080p")
                chip("Smaller file", model.goal == .small) { model.choose(.small) }.help("At most 720p and 30 frames a second")
                chip("Size limit", model.isLimited) { model.choose(.limit(model.limit)) }.help("To fit in a chat or an email")
            }
            if model.isLimited {
                HStack(spacing: 5) {
                    ForEach(VideoCompressor.limits, id: \.self) { limit in
                        let bytes = limit * VideoCompressor.megabyte
                        chip("\(limit) MB", model.limit == bytes) { model.choose(.limit(bytes)) }
                    }
                }
            }
        }
        let plan = model.plan
        VStack(alignment: .leading, spacing: 2) {
            switch plan {
            case .success(let plan):
                let bytes = plan.bytes(model.source.seconds)
                Text("About \(RecordingFiles.size(bytes)), \(RecordingFiles.shrunk(model.source.bytes, bytes))").font(.system(size: 14, weight: .semibold)).monospacedDigit()
                note("\(size(plan.size)), \(Int(plan.fps)) frames a second")
            case .failure(let why):
                Text(why.localizedDescription).font(.system(size: 14, weight: .semibold)).fixedSize(horizontal: false, vertical: true)
            }
        }
        if let failed = model.failed {
            Label(failed, systemImage: "exclamationmark.triangle.fill").font(.system(size: 12.5)).fixedSize(horizontal: false, vertical: true)
        }
        VStack(alignment: .leading, spacing: 8) {
            Button { model.start() } label: { ButtonLabel(title: "Compress").frame(maxWidth: .infinity) }
                .buttonStyle(FlatButtonStyle(prominent: true))
                .keyboardShortcut(.defaultAction)
                .disabled((try? plan.get()) == nil)
            note("Saved next to the original, which stays as it is.")
        }
    }
}
