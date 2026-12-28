import Foundation

/// An app Drawer's panel can open.
struct PanelApp: Equatable, Sendable {
    let path: String
    /// As Finder shows it, in the person's language, without ".app".
    let name: String

    /// The file's own name, which finds it too when the shown one is in another language.
    var fileName: String { ((path as NSString).lastPathComponent as NSString).deletingPathExtension }
}

/// A row of Drawer's panel. The table in `docs/modules/app-shell.md` says what each does.
enum PanelItem: Identifiable, Equatable {
    case feature(Launcher.Entry)
    case app(PanelApp)
    case file(PanelFile)
    /// A sum or a conversion: what was typed, the answer as it's shown, and as it's copied.
    case answer(typed: String, shown: String, copied: String)
    case search(String, WebSearch)
    /// An address that was typed.
    case open(URL, typed: String)
    /// Has macOS ask about Desktop, Documents and Downloads. Until it has.
    case allowFiles

    /// Also its name in `PanelUse`: a feature's key, or an app's or file's path. Never changes.
    var id: String {
        switch self {
        case .feature(let entry): entry.id
        case .app(let app): app.path
        case .file(let file): file.path
        case .answer: "=answer"
        case .search: "=search"
        case .open: "=open"
        case .allowFiles: "=allowFiles"
        }
    }

    /// The feature, if it's one.
    var entry: Launcher.Entry? {
        if case .feature(let entry) = self { entry } else { nil }
    }

    /// The app or file it is, which Finder can show.
    var path: String? {
        switch self {
        case .app(let app): app.path
        case .file(let file): file.path
        default: nil
        }
    }

    var name: String {
        switch self {
        case .feature(let entry): entry.name
        case .app(let app): app.name
        case .file(let file): file.name
        case .answer(_, let shown, _): shown
        case .search(let text, let engine): "Search \(engine.title) for “\(text)”"
        case .open(_, let typed): "Open \(typed)"
        case .allowFiles: "Find files in Desktop, Documents and Downloads too…"
        }
    }

    /// On the right: a feature's shortcut, or what the thing is.
    var detail: String {
        switch self {
        case .feature(let entry): entry.keys ?? entry.tool?.title ?? "Drawer"
        case .app: "App"
        case .file(let file): file.folder
        case .answer: "Copy"
        case .search, .open: "Web"
        case .allowFiles: "Allow"
        }
    }
}
