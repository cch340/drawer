import Foundation

/// `Drawer --debug-welcome-checks`: who gets the welcome window, its steps and what it says about
/// permissions, without UI. Prints each failure and a RESULT line.
@MainActor
enum WelcomeChecks {
    private static var failures = 0
    private static var count = 0

    private static func eq<T: Equatable>(_ a: T, _ b: T, _ what: String, line: Int = #line) {
        count += 1
        if a != b { failures += 1; print("FAIL \(what): got \(a), expected \(b) (WelcomeChecks.swift:\(line))") }
    }

    static func run() -> Bool {
        whoIsNew()
        steps()
        permissions()
        model()
        syncing()
        print("RESULT: \(failures == 0 ? "all \(count) checks pass" : "\(failures) of \(count) checks fail")")
        return failures == 0
    }

    private static func whoIsNew() {
        eq(Welcome.isNew(settings: [], hasData: false), true, "nothing here")
        eq(Welcome.isNew(settings: ["NSWindow Frame x", "AppleLanguages", "com.apple.something"], hasData: false), true, "only macOS's own settings")
        eq(Welcome.isNew(settings: ["askedForScreenRecording"], hasData: false), false, "Cropmark.app was used, before Drawer")
        eq(Welcome.isNew(settings: ["SUHasLaunchedBefore"], hasData: false), false, "Drawer ran")
        eq(Welcome.isNew(settings: [], hasData: true), false, "there's a history")
        eq(WelcomeStep.allCases.map(\.rawValue), ["welcome", "tools", "permissions", "ready"], "names, which are saved")
    }

    private static func steps() {
        let all = WelcomeStep.shown(permissions: true), few = WelcomeStep.shown(permissions: false)
        eq(all, [.welcome, .tools, .permissions, .ready], "every step")
        eq(few, [.welcome, .tools, .ready], "no permissions to ask for")
        eq(WelcomeStep.welcome.beside(forward: false, in: all), nil, "before the first")
        eq(WelcomeStep.ready.beside(forward: true, in: all), nil, "after the last")
        eq(WelcomeStep.tools.beside(forward: true, in: all), .permissions, "tools, then permissions")
        eq(WelcomeStep.tools.beside(forward: true, in: few), .ready, "or straight to the last")
        eq(WelcomeStep.ready.beside(forward: false, in: few), .tools, "and back")
        // Every tool switched off in Settings while on the permissions step.
        eq(WelcomeStep.permissions.beside(forward: true, in: few), .ready, "on from a step that's gone")
        eq(WelcomeStep.permissions.beside(forward: false, in: few), .tools, "back from a step that's gone")
        eq(all.map { $0.number(in: all) }, [1, 2, 3, 4], "numbers")
        eq(few.map { $0.number(in: few) }, [1, 2, 3], "numbers without permissions")
    }

    private static func permissions() {
        eq(Welcome.uses(.accessibility, Set(DrawerTool.allCases)), "For pasting, abbreviations, moving windows, and full page capture.", "every tool")
        eq(Welcome.uses(.screenRecording, [.cropmark, .screenmark]), "For screenshots and recordings.", "two tools")
        eq(Welcome.uses(.screenRecording, [.clipmark, .typemark]), "", "tools that don't see the screen")
        // The same as Settings and the menu go by.
        for bits in 0..<(1 << DrawerTool.allCases.count) {
            let on = Set(DrawerTool.allCases.enumerated().filter { bits & (1 << $0.offset) != 0 }.map(\.element))
            let needed = Permission.needed(cropmark: on.contains(.cropmark), clipmark: on.contains(.clipmark), typemark: on.contains(.typemark),
                                           tilemark: on.contains(.tilemark), screenmark: on.contains(.screenmark))
            eq(Welcome.needed(on), needed, "permissions for \(on.map(\.rawValue).sorted())")
        }
    }

    private static func syncing() {
        func at(_ state: String) -> WelcomeModel { WelcomeModel(step: .welcome, live: false, sync: SyncController.pretend(state, .starter()), syncing: true) }
        for (state, title) in [("waiting", nil), ("found", "Start Syncing"), ("on", "Continue"), ("off", "Continue"), ("again", "Continue")] as [(String, String?)] {
            let model = at(state)
            model.followSync()
            eq(model.syncing, !["off", "again"].contains(state), "\(state): a sign-in that ended goes back to the choices")
            eq(model.goOnTitle, title, "\(state): the button")
        }
        for state in ["waiting", "found"] {
            let back = at(state), closed = at(state)
            back.goBack()
            closed.finish()
            // (The pretend one was connected before, so it asks for a new sign-in.)
            eq([back.sync.view, closed.sync.view], [.signIn, .signIn], "\(state): Back and closing stop it")
            eq(back.step, .welcome, "\(state): Back shows the choices")
        }
        let on = at("on")
        on.goOn()
        eq(on.step, .tools, "then the tools")
        on.goBack()
        on.goOn()
        eq([on.step == .welcome, on.syncing, on.sync.view == .on(busy: false)], [true, true, true], "Back, then Continue, doesn't sign in again")
        on.goBack()
        eq(on.sync.view, .on(busy: false), "and Back doesn't disconnect")
    }

    private static func model() {
        let before = Preferences.shared.welcome
        let model = WelcomeModel(step: .welcome, live: false)
        var closed = false
        model.onDone = { closed = true }
        model.goBack()
        eq(model.step, .welcome, "nothing before the first")
        model.start = .file
        model.imported("Imported the settings.")
        eq(model.step, .tools, "an import goes on to the tools")
        eq(model.notice?.text, "Imported the settings.", "and says what it did")
        eq(model.start, .new, "going back doesn't import again")
        model.goBack()
        eq(model.step, .welcome, "back")
        eq(model.notice == nil, true, "what an import did is said once")
        for _ in 1..<model.steps.count { model.goOn() }
        eq(model.step, .ready, "to the last")
        eq(closed, false, "still open")
        model.goOn()
        eq(closed, true, "Done closes it")
        eq(Preferences.shared.welcome, before, "the harness saves no step")
    }
}
