import AppKit
import Carbon.HIToolbox

/// `Drawer --debug-typemark-checks`: Typemark's logic checked without a keyboard, the clipboard
/// or the real snippets (the Windows app's unit tests, ported, and the Mac's own parts). Prints
/// each failure and a RESULT line.
@MainActor
enum TypemarkChecks {
    private static var failures = 0
    private static var count = 0

    private static func check(_ ok: Bool, _ what: String, line: Int = #line) {
        count += 1
        if !ok { failures += 1; print("FAIL \(what) (line \(line))") }
    }

    private static func eq<T: Equatable>(_ a: T, _ b: T, _ what: String = "", line: Int = #line) {
        check(a == b, "\(what.isEmpty ? "" : what + ": ")got \(a), expected \(b)", line: line)
    }

    static func run() -> Bool {
        matching()
        patterns()
        typing()
        keys()
        variables()
        blanks()
        formatting()
        library()
        importing()
        simulation()
        puttingBack()
        print("RESULT: \(failures == 0 ? "all \(count) checks pass" : "\(failures) of \(count) checks fail")")
        return failures == 0
    }

    private typealias Entry = SnippetMatcher.Entry
    private static let notes = TypingApp(name: "Notes", bundleID: "com.apple.Notes", pid: 1)

    private static func find(_ e: [Entry], _ text: String, _ app: TypingApp? = notes) -> SnippetMatch? {
        SnippetMatcher.find(e, typed: Array(text), app: app)
    }

    private static func matching() {
        let word = [Entry(snippet: 1, abbreviation: "btw", expand: .afterSeparator)]
        check(find(word, "btw") == nil, "not yet")
        eq(find(word, "btw "), SnippetMatch(snippet: 1, chars: 3, separator: " "))
        eq(find(word, "ok btw,")?.separator, ",")
        eq(find(word, "x\nbtw\n")?.separator, "\n")
        check(find(word, "abtw ") == nil, "part of another word")
        eq(find(word, "(btw)")?.chars, 3, "after punctuation")

        let now = [Entry(snippet: 2, abbreviation: ";sig", expand: .immediately)]
        check(find(now, "hello ;si") == nil, "one short")
        eq(find(now, "hello ;sig"), SnippetMatch(snippet: 2, chars: 4))
        eq(find(now, "x;sig")?.snippet, 2, "anywhere")

        let caps = [Entry(snippet: 1, abbreviation: "addr", expand: .afterSeparator), Entry(snippet: 2, abbreviation: "ID", expand: .afterSeparator)]
        eq(find(caps, "Addr ")?.letterCase, .capitalize)
        eq(find(caps, "ADDR ")?.letterCase, .upper)
        eq(find(caps, "ID ")?.snippet, 2)
        check(find(caps, "id ") == nil, "an abbreviation with capitals is typed exactly")
        eq(SnippetCase.capitalize.apply("hello world"), "Hello world")
        eq(SnippetCase.capitalize.apply("(x) ok"), "(X) ok", "the first letter, wherever it is")
        eq(SnippetCase.upper.apply("ok"), "OK")

        var two = [Entry(snippet: 1, abbreviation: "sig", expand: .immediately), Entry(snippet: 2, abbreviation: ";sig", expand: .immediately)]
        eq(find(two, ";sig")?.snippet, 2, "the longest wins")
        two[1].onlyIn = ["mail"]
        eq(find(two, ";sig")?.snippet, 1, "the longer one is only for Mail")
        eq(find(two, ";sig", TypingApp(name: "Mail"))?.snippet, 2)
        two[1].onlyIn = ["com.apple.notes"]
        eq(find(two, ";sig")?.snippet, 2, "by bundle ID")
        two[1].onlyIn = ["mail"]
        eq(find(two, ";sig", nil)?.snippet, 2, "any app: limits don't count")
        eq(find([Entry(snippet: 1, abbreviation: "→é", expand: .immediately)], "a→é")?.chars, 2)
    }

    private static func patterns() {
        let ticket = [Entry(snippet: 9, abbreviation: "", expand: .afterSeparator, pattern: SnippetMatcher.compile(#"#(\d+)"#))]
        let m = find(ticket, "see #123 ")
        eq(m, SnippetMatch(snippet: 9, chars: 4, separator: " ", captures: ["#123", "123"]))
        eq(m?.captureValues["match:1"], "123")
        check(find(ticket, "x#123 ") == nil, "starting a word")
        check(find(ticket, "#12a ") == nil, "up to the separator")
        let now = [Entry(snippet: 9, abbreviation: "", expand: .immediately, pattern: SnippetMatcher.compile(#"(?i):d(\d)"#))]
        eq(find(now, "x:D4")?.captures, [":D4", "4"], "right away, inside a word too")
        check(SnippetMatcher.compile("(") == nil && SnippetMatcher.compile("a*") == nil, "invalid, or matching nothing typed")
        check(SnippetMatcher.compile("a)|(b") == nil, "valid only once wrapped")
        // A pattern that backtracks for ages mustn't hold up the keyboard.
        let slow = [Entry(snippet: 9, abbreviation: "", expand: .immediately, pattern: SnippetMatcher.compile("(a+)+b"))]
        let started = Date()
        _ = find(slow, String(repeating: "a", count: 40) + "c")
        let took = Date().timeIntervalSince(started)
        check(took < 0.25, "a slow pattern is given up on (took \(took) s)")
    }

    private static func typing() {
        var rules = TypingState.Rules(entries: [Entry(snippet: 7, abbreviation: "btw", expand: .afterSeparator)], excluded: ["1password"], app: notes)
        var s = TypingState()
        /// `<` is Backspace, `|` a click.
        func type(_ text: String) -> SnippetMatch? {
            var last: SnippetMatch?
            for ch in text { last = s.key(ch == "<" ? .backspace : ch == "|" ? .reset : .characters(String(ch)), rules: rules) }
            return last
        }
        eq(type("so btw ")?.snippet, 7)
        check(s.typed.isEmpty, "starts over after a match")
        check(type("btx<w ") != nil, "a typo fixed with Backspace")
        check(type("bt|w ") == nil, "a click in between")
        rules.app = TypingApp(name: "1Password", pid: 2)
        check(type("btw ") == nil, "an excluded app")
        rules.app = notes
        check(type("btw ") != nil, "back in an app that isn't excluded")
        _ = type("bt")
        rules.app = TypingApp(name: "Mail", pid: 3)
        check(type("w ") == nil, "half in one app, half in another")
        rules.suspended = true
        check(type("btw ") == nil && s.typed.isEmpty, "suspended, nothing is kept")
        rules.suspended = false
        _ = type(String(repeating: "é", count: 100))
        eq(s.typed.count, TypingState.maxCharacters, "old characters are forgotten")
    }

    /// What key events are to the matcher. The events are made here and never posted.
    private static func keys() {
        func key(_ code: Int, _ text: String? = nil, _ flags: CGEventFlags = []) -> TypingState.Key? {
            guard let event = CGEvent(keyboardEventSource: CGEventSource(stateID: .privateState), virtualKey: CGKeyCode(code), keyDown: true) else { return nil }
            event.flags = flags
            if let text { let u = Array(text.utf16); event.keyboardSetUnicodeString(stringLength: u.count, unicodeString: u) }
            return KeyWatcher.key(event)
        }
        eq(key(kVK_ANSI_A, "a"), .characters("a"))
        eq(key(kVK_ANSI_E, "é", .maskAlternate), .characters("é"), "Option types characters")
        eq(key(kVK_ANSI_V, "v", .maskCommand), .reset)
        eq(key(kVK_ANSI_A, "a", .maskControl), .reset)
        eq(key(kVK_LeftArrow, "\u{F702}"), .reset)
        eq(key(kVK_Escape, "\u{1B}"), .reset)
        eq(key(kVK_ForwardDelete, "\u{F728}"), .reset)
        eq(key(kVK_Delete), .backspace)
        eq(key(kVK_Delete, nil, .maskAlternate), .reset, "a whole word deleted")
        eq(key(kVK_Return), .characters("\n"))
        eq(key(kVK_Tab), .characters("\t"))
    }

    private static let utc = TimeZone(identifier: "UTC")!
    /// Sunday 20 December 2026, 14:05:09 UTC.
    private static let when = Date(timeIntervalSince1970: 1_797_775_509)

    private static func render(_ template: String, _ values: [String: String] = [:]) -> SnippetRenderer.Rendered {
        SnippetRenderer.render(template, now: when, clipboard: { "copied" }, values: values)
    }

    private static func variables() {
        func time(_ f: String) -> String { SnippetRenderer.formatTime(f, when, timeZone: utc) }
        eq(time("dddd, d MMMM yyyy HH:mm:ss"), "Sunday, 20 December 2026 14:05:09")
        eq(time("ddd dd-MMM-yy h:mm tt"), "Sun 20-Dec-26 2:05 PM")
        eq(time("'Week of' d MMM t"), "Week of 20 Dec P")
        eq(SnippetRenderer.formatTime("h tt HH", when.addingTimeInterval(-14 * 3600), timeZone: utc), "12 AM 00", "midnight")
        eq(render("{date}").text, DateFormatter.localizedString(from: when, dateStyle: .short, timeStyle: .none))
        eq(render("Re: {clipboard}").text, "Re: copied")
        let cursor = render("Dear {cursor},\n\nThanks")
        eq(cursor.text, "Dear ,\n\nThanks")
        eq(cursor.cursorBack, 9)
        eq(render("no cursor").cursorBack, 0)
        eq(render("{cursor}x{cursor}y").cursorBack, 2, "the first one counts")
        eq(render("{{date}}").text, "{date}")
        eq(render("{name} and {").text, "{name} and {")
        eq(render("a } b {cursor:x}").text, "a } b {cursor:x}")
        eq(render(SnippetRenderer.escaped("if {x} {date}")).text, "if {x} {date}", "escaped text types as it is")
        var asked = false
        _ = SnippetRenderer.render("plain", clipboard: { asked = true; return nil })
        check(!asked, "the clipboard is read only when used")
        eq(render("Ticket {match:1} ({match:0}) {match:7}{match:x}", ["match:0": "#12", "match:1": "12"]).text, "Ticket 12 (#12) {match:x}")
    }

    private static func blanks() {
        let found = SnippetRenderer.fields("Hi {ask:Name},\n{ask: Order no } is {ask:Status=sent|ready | late}. {ASK:name=x} {ask:} {ask:Who=Sir}")
        eq(found.map(\.name), ["Name", "Order no", "Status", "Who"], "each name once, empty names skipped")
        eq(found[2].choices, ["sent", "ready", "late"])
        eq(found[2].initial, "sent")
        eq(found[3].initial, "Sir")
        check(SnippetRenderer.fields("{{ask:Name}} {date}").isEmpty, "escaped")
        let out = render("Hi {ask:Name}, {ask:Status=sent|late}. {cursor}Bye {ask:NAME}{ask:}", ["name": "Ana {date}"])
        eq(out.text, "Hi Ana {date}, sent. Bye Ana {date}{ask:}", "values are typed as they are")
        eq(out.cursorBack, "Bye Ana {date}{ask:}".count)

        let lookup = { (a: String) -> String? in [";sig": "Best, {ask:Me=Ana} {{x}}", ";loop": "again {snippet:;loop}"][a] }
        eq(SnippetRenderer.inlineSnippets("Hi {snippet: ;sig }", lookup: lookup), "Hi Best, {ask:Me=Ana} {{x}}")
        eq(SnippetRenderer.inlineSnippets("{snippet:;nope}", lookup: lookup), "{snippet:;nope}")
        eq(SnippetRenderer.inlineSnippets("{snippet:;loop}", lookup: lookup).components(separatedBy: "again").count - 1, 5, "a loop stops")

        let status = "{ask:Status=sent|late}{if:status=late}Sorry. {else}Good news! {end}Bye"
        eq(render(status).text, "sentGood news! Bye", "the first choice counts")
        eq(render(status, ["status": "LATE"]).text, "LATESorry. Bye", "any case")
        let nested = "{if:Name}Dear {ask:Name}{if:Name!=sir}!{end}{else}Hello{end}"
        eq(render(nested, ["name": "Ana"]).text, "Dear Ana!")
        eq(render(nested, ["name": "Sir"]).text, "Dear Sir")
        eq(render(nested, ["name": " "]).text, "Hello")
        eq(render("{end} {else} {if:x}never").text, "{end} {else} ", "stray ones are typed")
        eq(render("{if:x}{cursor}{end}a{cursor}b"), .init(text: "ab", cursorBack: 1), "a cursor in a part not used")
    }

    private static func formatting() {
        func f(_ text: String, _ c: SnippetCase = .asIs) -> FormattedSnippet { FormattedSnippet(render(text), letterCase: c) }
        let all = f("# Hi *there*\nThanks for **your order**: [the page](https://x.com/a?b=1&c).\n\n- one\n- `two <b>`\n1. first\n2. second\nA_b_c and _it_ ~~old~~")
        eq(all.plain, "Hi there\nThanks for your order: the page (https://x.com/a?b=1&c).\n\n• one\n• two <b>\n1. first\n2. second\nA_b_c and it old")
        let html = all.html
        check(html.contains("<h1>Hi <i>there</i></h1><div>Thanks for <b>your order</b>: <a href=\"https://x.com/a?b=1&amp;c\">the page</a>.</div><div><br></div>"), html)
        check(html.contains("<ul><li>one</li><li><code>two &lt;b&gt;</code></li></ul><ol><li>first</li><li>second</li></ol>"), html)
        check(html.hasSuffix("<div>A_b_c and <i>it</i> <s>old</s></div>"), html)
        eq(f("2 * 3 * 4 and **open").plain, "2 * 3 * 4 and **open", "markers with no partner stay")
        eq(f(#"2 \* 3"#).plain, "2 * 3")
        eq(f("**bold *both* bold**").html, "<meta charset=\"utf-8\"><div><b>bold </b><b><i>both</i></b><b> bold</b></div>")
        eq(f("[site](https://a.com/x)", .upper).plain, "SITE (https://a.com/x)", "capitals leave the address alone")
        eq(f("**hi** you", .capitalize).plain, "Hi you")
        let cursor = f("Hi {cursor}**you**\n[site](https://a.com)")
        eq(cursor.cursorBack, "you\nsite".count, "counted as an editor shows it")
        check(!cursor.plain.contains(FormattedSnippet.cursorMark), "the mark is gone")
        if let rtf = all.rtf, let read = NSAttributedString(rtf: rtf, documentAttributes: nil) {
            check(read.string.contains("your order: the page."), read.string)
            let bold = read.attribute(.font, at: (read.string as NSString).range(of: "your").location, effectiveRange: nil) as? NSFont
            check(bold?.fontDescriptor.symbolicTraits.contains(.bold) == true, "bold in RTF")
            check(read.attribute(.link, at: (read.string as NSString).range(of: "the page").location, effectiveRange: nil) != nil, "a link in RTF")
        } else {
            check(false, "RTF is made")
        }
    }

    private static func library() {
        var lib = SnippetLibrary()
        let s = lib.addSnippet(to: 99)
        eq(lib.groups.count, 1, "a group is made for the first snippet")
        let first = lib.groups[0].id, other = lib.addGroup("Work")
        check(Set([s, first, other]).count == 3, "fresh ids")
        lib.moveSnippet(s, to: other)
        eq(lib.groupOf(s), other)
        lib.deleteGroup(other)
        check(lib.snippet(s) == nil, "a group's snippets go with it")

        let a = lib.addSnippet(to: first), b = lib.addSnippet(to: first)
        func name(_ id: Int, _ text: String) { lib.updateSnippet(id) { $0.abbreviation = text } }
        eq(lib.problem(a), nil, "no abbreviation: only kept")
        name(a, "my addr"); eq(lib.problem(a), .hasSpaces)
        name(a, ";addr"); name(b, ";ADDR"); eq(lib.problem(a), .duplicate)
        eq(SnippetMatcher.entries(lib, expand: .immediately).count, 1, "the first of two wins")
        lib.moveSnippet(b, to: lib.addGroup("Off"))
        lib.updateGroup(lib.groupOf(b)!) { $0.enabled = false }
        eq(lib.problem(a), nil, "the other one is in a group that's off")
        lib.updateSnippet(a) { $0.pattern = true; $0.abbreviation = "(" }
        eq(lib.problem(a), .badPattern)
        name(a, "x*"); eq(lib.problem(a), .patternMatchesNothing)

        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("typemark-checks-\(ProcessInfo.processInfo.processIdentifier)")
        defer { try? FileManager.default.removeItem(at: dir) }
        let url = dir.appendingPathComponent("snippets.json")
        do {
            var starter = try SnippetLibrary.load(url)
            eq(starter, .starter(), "no file: the examples")
            check(starter.all.allSatisfy { starter.problem($0.snippet.id) == nil }, "the examples all work")
            starter.updateSnippet(starter.all[0].snippet.id) { $0.expand = .immediately }
            try starter.save(url)
            eq(try SnippetLibrary.load(url), starter)
            let json = try String(contentsOf: url, encoding: .utf8)
            check(json.contains("\"onlyIn\"") && json.contains("\"expand\" : \"immediately\"") && !json.contains("\"pattern\""), "the Windows app's format")
            try Data(#"{"groups":[{"id":1,"name":"A","snippets":[{"id":2,"abbreviation":"x","text":"y","extra":1}]}]}"#.utf8).write(to: url)
            let old = try SnippetLibrary.load(url)
            check(old.groups[0].enabled && old.snippet(2)?.text == "y", "missing values get defaults")
            try Data("{ nope".utf8).write(to: url)
            eq(try SnippetLibrary.load(url), SnippetLibrary())
            check(try FileManager.default.contentsOfDirectory(atPath: dir.path).contains { $0.hasPrefix("snippets-unreadable-") }, "what was typed isn't lost")
        } catch {
            check(false, "the file: \(error)")
        }
    }

    private static func importing() {
        let mac: [[String: Any]] = [["on": 1, "replace": "omw", "with": "On my {way}!"], ["on": 0, "replace": "off", "with": "x"], ["replace": "a b", "with": "c"]]
        var lib = SnippetLibrary()
        let result = lib.add(SnippetImport.macOS(mac), source: "macOS")
        eq(result.added, 2)
        eq(lib.groups.map(\.name), ["macOS"])
        eq(lib.snippet(abbreviation: "omw").map { TypemarkController.preview($0, in: lib) }, "On my {way}!", "types as it did")
        eq(lib.add(SnippetImport.macOS(mac), source: "macOS").skipped, 2, "again: already there")
        do {
            let starter = SnippetLibrary.starter()
            var back = SnippetLibrary()
            _ = back.add(try SnippetImport.csv(SnippetImport.toCSV(starter)), source: "x")
            eq(back.all.map(\.snippet.text), starter.all.map(\.snippet.text), "CSV and back")
            eq(back.groups.map(\.name), ["Examples"])
            let found = try SnippetImport.csv("btw,\"by the way, \"\"really\"\"\",Work\r\n;addr,1 Main St\n,empty")
            eq(found.groups.map(\.name), ["Work", ""])
            eq(found.groups[0].snippets[0].text, "by the way, \"really\"")

            // Snippets without an abbreviation go by their text, and come in once.
            var forms = SnippetImport.Found()
            for text in ["🔵 Claim form\nName:", "Another", "Another", ""] { forms.add("", text, group: "Forms") }
            var kept = SnippetLibrary()
            check(kept.add(forms, source: "x") == (2, 2), "one of each, and no empty one")
            check(kept.add(forms, source: "x") == (0, 4), "again: they're here")
            check(kept.all.allSatisfy { kept.problem($0.snippet.id) == nil }, "nothing wrong with them")
            eq(kept.snippet(abbreviation: ""), nil, "an empty abbreviation finds none")
            check(SnippetMatcher.entries(kept, expand: .immediately).isEmpty, "and they never expand")
            var again = SnippetLibrary()
            check(again.add(try SnippetImport.csv(SnippetImport.toCSV(kept)), source: "x") == (2, 0), "CSV and back without abbreviations")
            eq(SnippetSearchModel(library: kept).results.count, 2, "the search has them")
        } catch {
            check(false, "CSV: \(error)")
        }
        check((try? SnippetImport.csv("only one column")) == nil, "one column")
    }

    /// On a pasteboard of its own, never the real clipboard.
    private static func puttingBack() {
        let board = NSPasteboard.withUniqueName()
        defer { board.releaseGlobally() }
        func copy(_ marker: NSPasteboard.PasteboardType?) -> [[NSPasteboard.PasteboardType: Data]] {
            // The older call: one of the markers isn't a name an NSPasteboardItem takes.
            board.declareTypes([.string] + (marker.map { [$0] } ?? []), owner: nil)
            board.setString("text", forType: .string)
            if let marker { board.setData(Data(), forType: marker) }
            return TypemarkController.copyToPutBack(board)
        }
        eq(copy(nil).first?[.string], Data("text".utf8), "an ordinary copy is put back")
        for marker in ClipboardIO.privateMarkers { check(copy(marker).isEmpty, "a copy marked \(marker.rawValue) isn't") }
    }

    private static func simulation() {
        let lib = SnippetLibrary.starter()
        let shrug = "¯\\_(ツ)_/¯"
        eq(TypemarkController.simulate("well ;shrug. ok", library: lib, expand: .afterSeparator), "well \(shrug). ok")
        eq(TypemarkController.simulate("well;shrug ok", library: lib, expand: .immediately), "well\(shrug) ok")
        check(TypemarkController.simulate(";reply ", library: lib, expand: .afterSeparator).hasPrefix("Hi ‹Name›,"), "blanks show their names")
    }
}
