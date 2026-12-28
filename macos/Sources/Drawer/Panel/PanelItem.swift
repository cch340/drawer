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
    /// Put into the app behind, after its form if it has blanks. While snippets are on in Settings.
    case snippet(PanelSnippet)
    /// Pasted into the app behind. While clips are on in Settings.
    case clip(PanelClip)
    /// Opens the clipboard history with that search. While clips are off.
    case searchClips(String)
    case search(String, WebSearch)
    /// An address that was typed.
    case open(URL, typed: String)
    /// Has macOS ask about Desktop, Documents and Downloads. Until it has.
    case allowFiles

    /// Also its name in `PanelUse`: a feature's key, or an app's or file's path. Never changes. The rest,
    /// which starts with "=", isn't kept there.
    var id: String {
        switch self {
        case .feature(let entry): entry.id
        case .app(let app): app.path
        case .file(let file): file.path
        case .answer: "=answer"
        case .snippet(let snippet): "=snippet:\(snippet.id)"
        case .clip(let clip): "=clip:\(clip.id)"
        case .searchClips: "=searchClips"
        case .search: "=search"
        case .open: "=open"
        case .allowFiles: "=allowFiles"
        }
    }

    /// The feature, if it's one.
    var entry: Launcher.Entry? {
        if case .feature(let entry) = self { entry } else { nil }
    }

    /// A piece of text, whose start says more than its end.
    var isText: Bool {
        switch self {
        case .snippet, .clip: true
        default: false
        }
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
        case .snippet(let snippet): snippet.abbreviation.isEmpty ? snippet.text : "\(snippet.abbreviation)  \(snippet.text)"
        case .clip(let clip): clip.line
        case .searchClips(let text): "Search clips for “\(text)”"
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
        case .snippet: "Snippet"
        case .clip: "Clip"
        case .searchClips: "Clipmark"
        case .search, .open: "Web"
        case .allowFiles: "Allow"
        }
    }
}
