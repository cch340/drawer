import AppKit
import SwiftUI

/// Where a recording is, for the bar and the menu.
enum RecordingStage: Equatable {
    /// An area is chosen; the bar shows what will be recorded.
    case ready
    /// Seconds to go.
    case counting(Int)
    case starting, recording, saving
}

@MainActor
final class RecordingBarModel: ObservableObject {
    @Published var stage = RecordingStage.ready
    @Published var timeline: RecordingTimeline?
    /// The shortcut that stops it, for the Stop button's tip.
    @Published var stopKeys: String?

    var isPaused: Bool { timeline?.isPaused ?? false }

    var onRecord: () -> Void = {}
    var onCancel: () -> Void = {}
    var onChangeArea: () -> Void = {}
    var onPause: () -> Void = {}
    var onStop: () -> Void = {}
    var onDelete: () -> Void = {}
}

/// The bar under the area: first what to record and the Record button, then the time with Pause
/// and Stop. It's never in the recording.
struct RecordingBar: View {
    @ObservedObject var model: RecordingBarModel
    @ObservedObject private var settings = ScreenmarkSettings.shared
    /// Delete was pressed: it asks before throwing the recording away.
    @State private var asking = false

    /// Where a bar of this size goes for `area`: under it, or above, or (a full screen) inside it
    /// at the bottom, and always within `visible`. All in AppKit's points, from the bottom left.
    static func place(_ size: CGSize, for area: NSRect, visible: NSRect, gap: Double) -> NSPoint {
        let x = max(min(area.midX - size.width / 2, visible.maxX - size.width), visible.minX)
        let below = area.minY - gap - size.height, above = area.maxY + gap
        if below >= visible.minY, below + size.height <= visible.maxY { return NSPoint(x: x, y: below) }
        if above + size.height <= visible.maxY, above >= visible.minY { return NSPoint(x: x, y: above) }
        return NSPoint(x: x, y: min(max(area.minY, visible.minY) + gap, visible.maxY - size.height))
    }

    var body: some View {
        HStack(spacing: 8) {
            switch model.stage {
            case .ready: ready
            case .counting, .starting:
                Text("Starting…").font(.system(size: 13, weight: .medium)).padding(.trailing, 60)
                Button("Cancel", action: model.onCancel).keyboardShortcut(.cancelAction).buttonStyle(FlatButtonStyle(filled: true))
            case .recording: recording
            case .saving:
                ProgressView().controlSize(.small)
                Text("Saving…").font(.system(size: 13, weight: .medium)).padding(.trailing, 60)
            }
        }
        .padding(.horizontal, 14)
        .frame(height: 48)
        .fixedSize()
        .glass(in: Capsule())
        .shadow(color: .black.opacity(0.18), radius: 10, y: 3)
        .padding(16)
    }

    @ViewBuilder private var ready: some View {
        toggle("Computer sound", "speaker.wave.2.fill", $settings.computerSound)
        toggle("Microphone", "mic.fill", $settings.microphone)
        toggle("Mouse pointer", "cursorarrow", $settings.pointer)
        toggle("Rings around clicks", "cursorarrow.click.2", $settings.clicks)
        toggle("Shortcuts you press (never what you type)", "command", $settings.keys)
        toggle("Camera", "person.crop.circle", $settings.camera)
        toggle("Zoom and polish afterwards (the editor adds the pointer)", "plus.magnifyingglass", $settings.polish)
        divider
        Button { settings.fps = settings.fps == 60 ? 30 : 60 } label: { Text("\(settings.fps) fps").font(.system(size: 12.5)).monospacedDigit() }
            .buttonStyle(FlatButtonStyle())
            .help("Frames per second: 60 is smoother, 30 makes smaller files")
        Button {
            let all = ScreenmarkSettings.countdownChoices
            settings.countdown = all[((all.firstIndex(of: settings.countdown) ?? -1) + 1) % all.count]
        } label: {
            HStack(spacing: 4) {
                Image(systemName: "timer").font(.system(size: 12))
                Text(settings.countdown == 0 ? "Off" : "\(settings.countdown) s").font(.system(size: 12.5)).monospacedDigit()
            }
        }
        .buttonStyle(FlatButtonStyle())
        .help("Countdown before recording")
        divider
        Button(action: model.onChangeArea) { Image(systemName: "crop") }
            .buttonStyle(FlatButtonStyle())
            .help("Choose another area")
        Button("Cancel", action: model.onCancel)
            .keyboardShortcut(.cancelAction)
            .buttonStyle(FlatButtonStyle(filled: true))
            .help("Cancel (Esc)")
        Button(action: model.onRecord) { ButtonLabel(title: "Record", symbol: "record.circle") }
            .keyboardShortcut(.defaultAction)
            .buttonStyle(FlatButtonStyle(prominent: true))
            .help("Start recording (Return)")
    }

    @ViewBuilder private var recording: some View {
        if asking {
            Text("Delete this recording?").font(.system(size: 13, weight: .medium))
            Button("Delete") { asking = false; model.onDelete() }.buttonStyle(FlatButtonStyle(filled: true))
            Button("Keep") { asking = false }.buttonStyle(FlatButtonStyle(filled: true))
        } else {
            Circle()
                .strokeBorder(model.isPaused ? Color.secondary : .clear, lineWidth: 2)
                .background(Circle().fill(model.isPaused ? Color.clear : .red))
                .frame(width: 11, height: 11)
            TimelineView(.periodic(from: .now, by: model.isPaused ? 60 : 0.2)) { _ in
                Text(RecordingFiles.clock(model.timeline?.elapsed(at: HostClock.now) ?? 0))
                    .font(.system(size: 15, weight: .medium))
                    .monospacedDigit()
            }
            .frame(minWidth: 44, alignment: .leading)
            Text("Paused").font(.system(size: 11.5)).foregroundStyle(.secondary).opacity(model.isPaused ? 1 : 0)
            Button(action: model.onPause) { Image(systemName: model.isPaused ? "play.fill" : "pause.fill") }
                .buttonStyle(FlatButtonStyle(filled: true))
                .help(model.isPaused ? "Go on recording" : "Pause")
            Button(action: model.onStop) { ButtonLabel(title: "Stop", symbol: "stop.fill") }
                .buttonStyle(FlatButtonStyle(prominent: true))
                .help(model.stopKeys.map { "Stop and save (\($0))" } ?? "Stop and save")
            Button { asking = true } label: { Image(systemName: "trash") }
                .buttonStyle(FlatButtonStyle())
                .help("Delete this recording")
        }
    }

    private var divider: some View { Divider().frame(height: 20) }

    /// An icon that's lit while its thing is recorded, with a line through it while it isn't.
    private func toggle(_ name: String, _ symbol: String, _ on: Binding<Bool>) -> some View {
        Button { on.wrappedValue.toggle() } label: {
            Image(systemName: symbol)
                .font(.system(size: 14, weight: .medium))
                .frame(width: 32, height: 28)
                .foregroundStyle(on.wrappedValue ? Color.primary : .secondary)
                .overlay {
                    if !on.wrappedValue {
                        Capsule().fill(Color.secondary).frame(width: 24, height: 1.5).rotationEffect(.degrees(-45))
                    }
                }
                .background(RoundedRectangle(cornerRadius: 7, style: .continuous).fill(on.wrappedValue ? Brand.accent.opacity(0.2) : .clear))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help("\(name): \(on.wrappedValue ? "on" : "off")")
        .accessibilityLabel(name)
        .accessibilityValue(on.wrappedValue ? "On" : "Off")
    }
}

/// The seconds to go, over the middle of the area.
struct RecordingCountdown: View {
    @ObservedObject var model: RecordingBarModel

    var body: some View {
        if case .counting(let seconds) = model.stage {
            Text("\(seconds)")
                .font(.system(size: 60, weight: .semibold))
                .monospacedDigit()
                .foregroundStyle(.white)
                .frame(width: 120, height: 120)
                .background(Circle().fill(.black.opacity(0.8)))
        }
    }
}

/// The finished recording, in the corner of the screen: play it, copy it, drag it into an app,
/// find it in its folder, or delete it.
struct RecordingPanel: View {
    let finished: FinishedRecording
    let onCopy: () -> Void
    let onEdit: () -> Void
    let onPlay: () -> Void
    let onShow: () -> Void
    let onDelete: () -> Void
    let onClose: () -> Void
    @State private var hovered = false

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text(finished.title).font(.system(size: 13, weight: .semibold))
                Spacer()
                Button(action: onClose) { Image(systemName: "xmark").font(.system(size: 11, weight: .semibold)) }
                    .buttonStyle(FlatButtonStyle())
                    .help("Close (the recording is kept)")
            }
            picture
            VStack(alignment: .leading, spacing: 2) {
                Text(finished.url.lastPathComponent).font(.system(size: 12)).lineLimit(1).truncationMode(.middle).help(finished.url.path)
                Text(verbatim: "\(Int(finished.size.width)) × \(Int(finished.size.height))  ·  \(RecordingFiles.size(finished.bytes))\(shrunk)")
                    .font(.system(size: 11.5)).foregroundStyle(.secondary).monospacedDigit()
            }
            HStack(spacing: 6) {
                Button(action: onCopy) { ButtonLabel(title: "Copy", symbol: "doc.on.doc") }
                    .buttonStyle(FlatButtonStyle(prominent: true))
                    .help("Copy the file, to paste into a chat, an email or a folder")
                if !finished.isGif {
                    Button(action: onEdit) { ButtonLabel(title: "Edit", symbol: "scissors") }
                        .buttonStyle(FlatButtonStyle(filled: true))
                        .help("Cut the ends, zoom, add a background, or make a GIF")
                }
                Button(action: onShow) { ButtonLabel(title: "Folder", symbol: "folder") }
                    .buttonStyle(FlatButtonStyle(filled: true))
                    .help("Show it in Finder")
                Spacer(minLength: 0)
                Button(action: onDelete) { Image(systemName: "trash") }
                    .buttonStyle(FlatButtonStyle())
                    .help("Move to the Trash")
            }
        }
        .padding(12)
        .frame(width: 330)
        .glass(in: RoundedRectangle(cornerRadius: 18, style: .continuous))
        .shadow(color: .black.opacity(0.18), radius: 12, y: 4)
        .padding(16)
    }

    private var shrunk: String {
        finished.was.map { ", was \(RecordingFiles.size($0))  ·  \(RecordingFiles.shrunk($0, finished.bytes))" } ?? ""
    }

    /// The first frame: a click plays it, a drag takes the file out.
    private var picture: some View {
        ZStack {
            Color(red: 0.07, green: 0.07, blue: 0.08)
            if let image = finished.picture {
                Image(decorative: image, scale: 1).resizable().interpolation(.high).aspectRatio(contentMode: .fit)
            }
            Image(systemName: "play.fill")
                .font(.system(size: 17))
                .foregroundStyle(.white)
                .frame(width: 44, height: 44)
                .background(Circle().fill(.black.opacity(hovered ? 0.78 : 0.55)))
        }
        .frame(height: 160)
        .overlay(alignment: .bottomTrailing) {
            Text(RecordingFiles.clock(finished.seconds))
                .font(.system(size: 11.5)).monospacedDigit().foregroundStyle(.white)
                .padding(.horizontal, 6).padding(.vertical, 3)
                .background(RoundedRectangle(cornerRadius: 4).fill(.black.opacity(0.66)))
                .padding(6)
        }
        .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
        .contentShape(Rectangle())
        .onHover { hovered = $0 }
        .onTapGesture(perform: onPlay)
        .onDrag { NSItemProvider(object: finished.url as NSURL) }
        .help("Click to play it, or drag it into an app")
        .accessibilityLabel("Play")
        .accessibilityAddTraits(.isButton)
    }
}
