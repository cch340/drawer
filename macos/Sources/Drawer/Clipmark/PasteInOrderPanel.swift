import SwiftUI

/// Where paste in order is: which collection, and which row is on the clipboard.
@MainActor
final class PasteInOrderStatus: ObservableObject {
    @Published var collection = ""
    @Published var row = 0
    /// 0 while paste in order isn't running.
    @Published var total = 0

    /// What the panel says about `row` of `total`.
    static func line(row: Int, total: Int) -> String {
        "Row \(row) of \(total) is on the clipboard · ⌘V pastes it · Esc stops"
    }
}

/// The panel shown while pasting in order. It floats at the bottom of the screen without
/// taking the focus, so the app being pasted into keeps it. (The Windows app's
/// `clipmark/src/queue_panel.rs`.)
struct PasteInOrderPanel: View {
    @ObservedObject var status: PasteInOrderStatus
    @ObservedObject private var prefs = Preferences.shared
    let onStop: () -> Void

    static let size = CGSize(width: 540, height: 64)

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: "list.number")
                .font(.system(size: 16, weight: .semibold))
                .foregroundStyle(Brand.accent)
                .frame(width: 34, height: 34)
                .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(Brand.accent.opacity(0.15)))
            VStack(alignment: .leading, spacing: 2) {
                Text("Pasting in order · \(status.collection)")
                    .font(.system(size: 13, weight: .semibold))
                    .lineLimit(1)
                Text(PasteInOrderStatus.line(row: status.row, total: status.total))
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .monospacedDigit()
            }
            Spacer(minLength: 8)
            Button("Stop", action: onStop)
                .glassButtonStyle()
        }
        .padding(.horizontal, 14)
        .frame(width: Self.size.width, height: Self.size.height)
        .glass(in: RoundedRectangle(cornerRadius: 16, style: .continuous))
        .tint(Brand.accent)
    }
}
