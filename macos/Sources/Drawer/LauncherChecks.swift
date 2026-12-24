import Carbon.HIToolbox
import Foundation

/// `Drawer --debug-launcher-checks`: Drawer's panel without UI (the Windows app's tests in
/// `drawer/src/launcher.rs`, ported, plus its keys and Tilemark). Prints each failure and a RESULT line.
@MainActor
enum LauncherChecks {
    private static var failures = 0
    private static var count = 0

    private static func check(_ ok: Bool, _ what: String, line: Int = #line) {
        count += 1
        if !ok { failures += 1; print("FAIL \(what) (LauncherChecks.swift:\(line))") }
    }

    private static func eq<T: Equatable>(_ a: T, _ b: T, _ what: String = "", line: Int = #line) {
        check(a == b, "\(what.isEmpty ? "" : what + ": ")got \(a), expected \(b)", line: line)
    }

    static func run() -> Bool {
        offered()
        starting()
        searching()
        arrows()
        keys()
        print("RESULT: \(failures == 0 ? "all \(count) checks pass" : "\(failures) of \(count) checks fail")")
        return failures == 0
    }

    private static let every = Set(DrawerTool.allCases)

    private static func entries(_ tools: Set<DrawerTool> = every, textActions: Bool = true, recording: Bool? = nil) -> [Launcher.Entry] {
        Launcher.entries(tools: tools, textActions: textActions, shortcuts: Preferences.defaultShortcuts, recording: recording)
    }

    private static func offered() {
        let some = entries([.cropmark, .clipmark]).map(\.feature)
        check(some.contains(.command(.area)) && some.contains(.command(.textActions)), "features of tools that are on")
        check(!some.contains(.command(.searchSnippets)) && !some.contains(.command(.recordArea)) && !some.contains(.command(.leftHalf)), "not of tools that are off")
        eq(some.filter { $0 == .settings }.count, 1, "one Settings")
        check(!entries(textActions: false).map(\.feature).contains(.command(.textActions)), "Text actions have their own switch")
        eq(Launcher.starting(entries([]), recent: []).map(\.feature), [.settings], "with every tool off")

        let keys = Set((entries() + entries(recording: false)).map(\.feature.key))
        eq(keys.count, 6 + 2 + 2 + TileAction.allCases.count + 6 + 1, "names kept in the settings are all different")
        eq(entries().first { $0.feature == .command(.area) }?.keys, Preferences.defaultShortcuts[.area]?.display, "its shortcut shows")
        eq(Launcher.entries(tools: every, textActions: true, shortcuts: [:], recording: nil).compactMap(\.keys), [], "none that doesn't work")
        for tool in DrawerTool.allCases {
            let model = LauncherModel(entries: entries(), recent: [])
            model.show(tool)
            check(!model.shown.isEmpty && model.shown.allSatisfy { $0.tool == tool }, "\(tool)'s tiles")
        }
    }

    private static func starting() {
        let all = entries()
        eq(Launcher.starting(all, recent: []).map(\.feature.key), ["area", "clipboardHistory", "recordArea", "text", "textActions", "searchSnippets"], "suggested")
        var recent = ["goneInThisVersion"]
        for feature in [Feature.command(.clipboardHistory), .command(.recordScreen), .command(.clipboardHistory), .stopRecording, .command(.pauseRecording)] {
            recent = Launcher.remembering(feature, in: recent)
        }
        eq(recent, ["clipboardHistory", "recordScreen", "goneInThisVersion"])
        let list = Launcher.starting(all, recent: recent).map(\.feature)
        eq(Array(list.prefix(3)), [.command(.clipboardHistory), .command(.recordScreen), .command(.area)], "used last, then suggestions")
        eq(list.count, Launcher.recentCount)
        eq(list.filter { $0 == .command(.clipboardHistory) }.count, 1, "once each")
        for id in CommandID.captures + [.leftHalf] { recent = Launcher.remembering(.command(id), in: recent) }
        eq(recent.count, Launcher.recentCount)

        let recording = Launcher.starting(entries(recording: false), recent: ["recordArea"])
        eq(recording.prefix(2).map(\.feature), [.stopRecording, .command(.pauseRecording)], "a recording is stopped first")
        check(recording.count == Launcher.recentCount && !recording.contains { $0.feature == .command(.recordArea) }, "and no other started")
        eq(Launcher.starting(entries(recording: true), recent: [])[1].name, "Resume Recording")
    }

    private static func searching() {
        let all = entries()
        func find(_ typed: String) -> [Feature] { Launcher.found(all, typed).map(\.feature) }
        eq(Array(find("rec").prefix(2)), [.command(.recordArea), .command(.recordScreen)])
        eq(find("ocr"), [.command(.text)])
        eq(find("area rec"), [.command(.recordArea)], "every word, in any order")
        eq(find("  TEXT act "), [.command(.textActions)])
        eq(find("shot").count, CommandID.captures.count, "a part of a word")
        eq(find("left half"), [.command(.leftHalf)])
        for typed in ["setting", "settings", "preferences", "drawer", "theme", "shortcut", "update", "permission", "clipmark set"] {
            eq(find(typed), [.settings], typed)
        }
        eq(find("zzz"), [])
        eq(find("clip"), [.command(.clipboardHistory), .command(.textActions), .settings], "the tool's features before Settings")
    }

    private static func arrows() {
        // Seven tiles: four, then three.
        func go(_ at: Int, _ arrow: Launcher.Arrow) -> Int { Launcher.step(at, of: 7, columns: 4, arrow) }
        eq([go(0, .right), go(6, .right), go(0, .left)], [1, 6, 0])
        eq([go(1, .down), go(3, .down), go(5, .down)], [5, 6, 5])
        eq([go(5, .up), go(2, .up)], [1, 2])
        eq([Launcher.step(0, of: 3, columns: 1, .down), Launcher.step(2, of: 3, columns: 1, .down), Launcher.step(1, of: 3, columns: 1, .right)], [1, 2, 1])
        eq(Launcher.step(0, of: 0, columns: 1, .down), 0)
    }

    private static func keys() {
        let model = LauncherModel(entries: entries(), recent: [])
        var answers: [Feature?] = []
        model.onAnswer = { answers.append($0) }

        check(model.key(kVK_ANSI_D, down: true, repeats: true), "the opening shortcut, still held, isn't typed")
        check(!model.key(kVK_ANSI_D, down: true), "typing goes to the search box")
        check(!model.key(kVK_ANSI_D, down: true, repeats: true), "and may repeat")
        check(!model.key(kVK_LeftArrow, down: true), "so do left and right, in the list")

        _ = model.key(kVK_Return, down: false)
        eq(answers.count, 0, "a Return that went down elsewhere")
        _ = model.key(kVK_DownArrow, down: true)
        _ = model.key(kVK_Return, down: true)
        _ = model.key(kVK_Return, down: true, repeats: true)
        eq(answers.count, 0, "nothing starts while Return is held")
        _ = model.key(kVK_Return, down: false)
        eq(answers, [.command(.clipboardHistory)], "it does when Return is let go")

        answers = []
        var seen: [DrawerTool?] = []
        for _ in 0...DrawerTool.allCases.count { _ = model.key(kVK_Tab, down: true); seen.append(model.tool) }
        eq(seen, DrawerTool.allCases + [nil], "Tab goes round the tools")
        _ = model.key(kVK_Tab, down: true, flags: .shift)
        eq(model.tool, .screenmark, "and back")
        _ = model.key(kVK_RightArrow, down: true)
        eq(model.at, 1, "right, among tiles")
        model.query = "rec"
        check(model.tool == nil && model.at == 0, "typing searches all of Drawer")
        _ = model.key(kVK_Escape, down: true)
        check(model.query.isEmpty && answers.isEmpty, "Esc goes back")
        _ = model.key(kVK_Escape, down: true)
        eq(answers, [nil], "then closes")
    }
}
