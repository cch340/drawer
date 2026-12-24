import Foundation

/// `Drawer --debug-action-checks`: Text actions without UI, the clipboard or other apps (the
/// Windows app's tests in `clipmark/src/actions.rs`, `actions_panel.rs` and `app/selection.rs`,
/// ported). Prints each failure and a RESULT line.
@MainActor
enum TextActionChecks {
    private static var failures = 0
    private static var count = 0

    private static func check(_ ok: Bool, _ what: String, line: Int = #line) {
        count += 1
        if !ok { failures += 1; print("FAIL \(what) (TextActionChecks.swift:\(line))") }
    }

    private static func eq<T: Equatable>(_ a: T, _ b: T, _ what: String = "", line: Int = #line) {
        check(a == b, "\(what.isEmpty ? "" : what + ": ")got \(a), expected \(b)", line: line)
    }

    static func run() -> Bool {
        actions()
        timestamps()
        choosing()
        doing()
        print("RESULT: \(failures == 0 ? "all \(count) checks pass" : "\(failures) of \(count) checks fail")")
        return failures == 0
    }

    /// Eight hours ahead, all year.
    private static let kl: TextAction.Offset = { _ in 8 * 3600 }

    private static func made(_ action: TextAction, _ text: String) -> String? { action.apply(text, offset: kl)?.text }

    private static func has(_ action: TextAction, _ text: String, _ expected: String?, line: Int = #line) {
        eq(made(action, text), expected, "\(action) of \(text.debugDescription)", line: line)
    }

    private static func actions() {
        has(.upper, "Hello, wörld", "HELLO, WÖRLD")
        has(.lower, "Hello, WÖRLD", "hello, wörld")
        has(.title, "the NASA report isn't well-known (yet)", "The NASA Report Isn't Well-Known (Yet)")
        has(.title, "THE WHOLE LINE", "The Whole Line")
        has(.title, "3rd time\nlucky", "3rd Time\nLucky")
        has(.upper, "ABC 123", nil)

        has(.joinLines, "copied from\n  a PDF\n\n\nnext paragraph\nhere\n", "copied from a PDF\n\nnext paragraph here")
        has(.joinLines, "a well-\nknown thing - \nreally", "a well-known thing - really")
        has(.joinLines, "你好\n世界\nhello", "你好世界 hello")
        has(.joinLines, "one line\n", nil)

        has(.trimSpaces, "\n  a   b\u{a0} c  \n\n\n\nd\n\n", "a b c\n\nd\n")
        has(.trimSpaces, "a\t\tb\n\tc", nil) // a table's columns stay
        has(.uniqueLines, "b\na\n\nb  \na\n\nc", "b\na\n\n\nc")
        has(.uniqueLines, "a\nA", nil)

        // JSON keeps its order, numbers and strings.
        has(.tidyJson, #" {"b":1.10,"a":[1,2,{}],"long":12345678901234567890123,"s":"a: {b,  \"c\"}\\","e":[ ]} "#,
            "{\n  \"b\": 1.10,\n  \"a\": [\n    1,\n    2,\n    {}\n  ],\n  \"long\": 12345678901234567890123,\n  \"s\": \"a: {b,  \\\"c\\\"}\\\\\",\n  \"e\": []\n}")
        has(.tidyJson, "[[],[1]]", "[\n  [],\n  [\n    1\n  ]\n]")
        for not in ["{\"a\":1", "{a:1}", "\"text\"", "12", "[1,]", "{\"a\":[1 , ]}", "", "{'a':1}", "[1] x", "[01]"] { has(.tidyJson, not, nil) }
        if let tidy = made(.tidyJson, "[1,2]") { has(.tidyJson, tidy, nil) }

        has(.cleanLinks, "https://a.com/p?utm_source=x&id=7&fbclid=abc#top", "https://a.com/p?id=7#top")
        has(.cleanLinks, "See https://a.com/?UTM_Medium=mail. Then (http://b.com/x?gclid=1), ok?", "See https://a.com/. Then (http://b.com/x), ok?")
        has(.cleanLinks, "https://youtu.be/abc?si=xyz&t=30", "https://youtu.be/abc?t=30")
        has(.cleanLinks, "https://x.com/u/status/1?s=20&t=q", "https://x.com/u/status/1")
        has(.cleanLinks, "看这个https://m.youtube.com/watch?v=a&si=b，谢谢", "看这个https://m.youtube.com/watch?v=a，谢谢")
        has(.cleanLinks, "https://www.amazon.com/dp/B0?ref_=x&pd_rd_w=1&th=1", "https://www.amazon.com/dp/B0?th=1")
        has(.cleanLinks, "HTTPS://A.com/?utm_id=1\nhttp://b.com?gclid=2", "HTTPS://A.com/\nhttp://b.com")
        for same in ["https://shop.com/?s=shoes&t=1&si=2&ref=home", "https://notx.com/?s=1", "https://a.com/?q=a%20b&&x", "http is a protocol", "utm_source=x"] {
            has(.cleanLinks, same, nil)
        }

        has(.sum, "1,200.00\n3,480.50\n915.00", "5,595.50")
        has(.sum, "0.1 0.2", "0.3")
        has(.sum, "RM12.00 and -$2 and (3.50)", "6.50")
        has(.sum, "1,2,3", "6")
        has(.sum, "1+2+3", "6")
        has(.sum, "-5\n2", "-3")
        has(.sum, "5 -5.00", "0.00")
        has(.sum, "0.000000000000000001 1", "1.000000000000000001")
        has(.sum, "1. Milk 3.50\n2. Bread 4.20", "7.70")
        has(.sum, "INV-1041\tAcme\t1,200.00\nINV-1042\tBolt\t800.00\n2026-12-24 10:30 007", "2,000.00")
        has(.sum, "just 5", nil)
        has(.sum, "170141183460469231731687303715884105727 1", nil)
        has(.sum, "99999999999999999999999999999999999999 0.55", nil) // too long to add up exactly
        let sum = TextAction.sum.apply("5 -2 1.5", offset: kl)
        check(sum?.copyOnly == true && sum?.fits == true, "a total is copied")
        eq(sum?.note, "3 numbers: 5 - 2 + 1.5")
        eq(TextAction.sum.apply("we sold 5 apples and 6 pears on the first day", offset: kl)?.fits, false)
    }

    private static func timestamps() {
        for days in stride(from: -200_000, to: 200_000, by: 37) {
            let (y, m, d) = TextAction.date(fromDays: days)
            if TextAction.days(from: y, m, d) != days { check(false, "day \(days)") }
        }
        check(TextAction.date(fromDays: 0) == (1970, 1, 1) && TextAction.date(fromDays: 11_016) == (2000, 2, 29), "dates count right")
        has(.timestamp, "1766534400", "2025-12-24 08:00:00 +08:00")
        has(.timestamp, " 1766534400123\n", "2025-12-24 08:00:00.123 +08:00")
        has(.timestamp, "1766534400000001", "2025-12-24 08:00:00.000001 +08:00")
        eq(TextAction.timestamp.apply("1766534400", offset: kl)?.note, "2025-12-24 00:00:00 in UTC")
        for same in ["2025-12-24 08:00", "2025-12-24T08:00:00", "2025/12/24 08:00:00 +08:00", "2025-12-24T00:00:00Z", "2025-12-23 19:00 -0500"] {
            has(.timestamp, same, "1766534400")
        }
        has(.timestamp, "2025-12-24T00:00:00.5Z", "1766534400500")
        has(.timestamp, "2025-12-24", "1766505600")
        for not in ["12345", "2025-02-30", "2025-13-01", "2025-12-24 25:00", "2025-12-24 08:00 soon", "24/12/2025", "", "2025-1é-01", "2025-12/24"] {
            has(.timestamp, not, nil)
        }
        // Clocks go forward an hour at 1,000,000 (UTC): a date uses the offset of its own day.
        let zone: TextAction.Offset = { $0 < 1_000_000 ? 0 : 3600 }
        for utc in [999_999, 1_000_000, 5_000_000] {
            eq(TextAction.timestamp.apply(TextAction.dateTime(utc + zone(utc)), offset: zone)?.text, "\(utc)")
        }
    }

    private static func choosing() {
        func order(_ text: String) -> [TextAction] { TextAction.entries(text, offset: kl).map(\.action) }
        eq(order(#"{"a":1}"#).first, .tidyJson, "what fits comes first")
        eq(order("1766534400").first, .timestamp)
        eq(order("10\n20\n30").first, .sum)
        let plain = TextAction.entries("Hello there", offset: kl)
        eq(plain.prefix(4).map(\.action), [.search, .upper, .lower, .title])
        check(plain.dropFirst(4).allSatisfy { $0.outcome == nil } && plain.count == 11, "what does nothing comes last")

        eq(TextAction.searchTerm("INV-1041"), "INV-1041")
        eq(TextAction.searchTerm("\n\n  Acme Ltd,  \nsecond line"), "Acme Ltd")
        eq(TextAction.searchTerm("..."), "...", "nothing but full stops")
        eq(TextAction.searchTerm(" \n\t"), nil)
        eq(TextAction.searchTerm(String(repeating: "é", count: 5_000))?.count, TextAction.maxSearch)

        func found(_ q: String) -> [TextAction] { TextAction.allCases.filter { $0.matches(q) } }
        eq(found("pretty json"), [.tidyJson])
        eq(found("TOTAL"), [.sum])
        eq(found("utm"), [.cleanLinks])
        eq(found("").count, 11)
        eq(found("nonsense"), [])
        eq(TextAction.normalized("a\r\nb\rc\n"), "a\nb\nc\n")

        for action in TextAction.allCases {
            eq(action.command.textAction, action, "\(action) has a command")
            eq(action.command.defaultShortcut, nil, "and no shortcut until one is set")
        }
        eq(CommandID.allCases.filter { $0.textAction != nil }.count, 11)
    }

    private static func doing() {
        typealias C = TextActionsController
        let field = TextSource.selection(editable: true), page = TextSource.selection(editable: false)
        func over(_ action: TextAction, _ source: TextSource, _ text: String) -> C.Doing { C.doing(action, source, text, offset: kl) }
        eq(over(.upper, field, "abc"), .replace("ABC"))
        if case let .copy(text, title, detail) = over(.upper, page, "abc") {
            check(text == "ABC" && title == "Copied" && detail.contains("can't be changed"), "a page can't be changed")
        } else { check(false, "a page can't be changed") }
        if case let .copy(_, _, detail) = over(.upper, .clipboard, "abc") {
            check(detail.contains("Nothing was selected"), "nothing to replace")
        } else { check(false, "nothing to replace") }
        eq(over(.sum, field, "1\r\n2"), .copy("3", title: "3", detail: "Copied"), "the total shows")
        eq(over(.tidyJson, field, "abc"), .say(TextAction.tidyJson.nothing))
        eq(over(.upper, .nothing("why"), ""), .say("why"))
        eq(over(.search, page, "INV-1041\r\n"), .search("INV-1041"))
        eq(over(.search, .clipboard, "copied before"), .search(""), "nothing selected: the whole history")
        eq(over(.search, .nothing("why"), ""), .search(""))

        // What's searched for is taken as it is, until the search is changed.
        let popup = ClipmarkPopupModel()
        popup.load(clips: [Clip(id: 1, kind: .text, text: "see type:text here", source: ""), Clip(id: 2, kind: .text, text: "other", source: "")], collections: [])
        popup.searchFor("type:text")
        eq(popup.matches.count, 1, "no filter in a selection")
        popup.query = "type:text "
        eq(popup.matches.count, 2, "typed, it's a filter")

        let long = String(repeating: "a", count: TextAction.maxCharacters)
        func source(_ s: TextSource, _ text: String) -> TextSource { TextActionsModel(s, text).source }
        check(source(.clipboard, " \r\n").why != nil && source(field, "").why != nil, "nothing to work on says why")
        check(source(field, long + "a").why != nil, "too long")
        eq(source(field, "abc"), field)
        check(TextActionsModel(.nothing("why"), "text").entries.isEmpty, "nothing to list")

        eq(TextActionsModel.shown("a\nb"), "a\nb")
        check(TextActionsModel.shown(String(repeating: "x\n", count: 1000)).split(separator: "\n").count <= TextActionsModel.shownLines + 1, "long results are cut")
        let cut = TextActionsModel.shown(String(repeating: "é", count: 50_000))
        check(cut.count <= TextActionsModel.shownCharacters + 1 && cut.hasSuffix("…"), "and long lines")

        var asked = C.Asked(app: 7, text: nil, until: Date(timeIntervalSince1970: 10))
        let now = Date(timeIntervalSince1970: 9)
        check(asked.explains(app: 7, "late", now: now), "a late copy")
        asked.text = "selected"
        check(asked.explains(app: 7, "selected", now: now), "a copy written twice")
        check(!asked.explains(app: 7, "something else", now: now), "the person copied that")
        check(!asked.explains(app: 8, "selected", now: now) && !asked.explains(app: 7, "selected", now: asked.until), "another app, or later")

        check(C.isTerminal("com.apple.Terminal") && C.isTerminal("COM.GOOGLECODE.ITERM2") && !C.isTerminal("com.apple.TextEdit"), "terminals")
    }
}
