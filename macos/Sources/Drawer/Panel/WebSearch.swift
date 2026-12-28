import Foundation

/// Where Drawer's panel searches the web (Settings › General › Drawer's panel). Its name is in
/// `.drawer` files and synced: don't rename one.
enum WebSearch: String, CaseIterable, Identifiable {
    case google, duckduckgo, bing

    var id: Self { self }

    var title: String {
        switch self {
        case .google: "Google"
        case .duckduckgo: "DuckDuckGo"
        case .bing: "Bing"
        }
    }

    func url(for text: String) -> URL {
        let base = switch self {
        case .google: "https://www.google.com/search"
        case .duckduckgo: "https://duckduckgo.com/"
        case .bing: "https://www.bing.com/search"
        }
        // Not `URLQueryItem`: it leaves a + as it is, which a search reads as a space ("c++").
        let plain = CharacterSet(charactersIn: "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-._~")
        return URL(string: base + "?q=" + (text.addingPercentEncoding(withAllowedCharacters: plain) ?? ""))!
    }

    /// The address `text` is, if it's one: `github.com/cch340`, `https://…`, `localhost:3000`.
    /// `readme.md` and `main.rs` are files, though some countries have those endings.
    static func address(_ text: String) -> URL? {
        let text = text.trimmingCharacters(in: .whitespaces)
        guard !text.contains(where: \.isWhitespace) else { return nil }
        func matches(_ pattern: String) -> Bool { text.range(of: "^(\(pattern))$", options: [.regularExpression, .caseInsensitive]) != nil }
        if matches(#"https?://[^\s/]+\S*"#) { return URL(string: text) }
        let end = #"(:\d{1,5})?([/?#]\S*)?"#
        if matches(#"(localhost|\d{1,3}(\.\d{1,3}){3})"# + end) { return URL(string: "http://" + text) }
        guard matches(#"([a-z0-9]([a-z0-9-]*[a-z0-9])?\.)+[a-z]{2,}"# + end) else { return nil }
        let host = text.prefix { !":/?#".contains($0) }.lowercased()
        let ending = host.split(separator: ".").last.map(String.init) ?? ""
        let isKnown = ending.count == 2 ? !files.contains(ending) : endings.contains(ending)
        return isKnown || host.hasPrefix("www.") ? URL(string: "https://" + text) : nil
    }

    private static let endings: Set = ["com", "org", "net", "edu", "gov", "mil", "int", "info", "biz", "app", "dev", "cloud", "site", "online", "store", "shop", "blog", "tech", "page", "wiki", "xyz"]
    private static let files: Set = ["md", "rs", "py", "sh", "pl", "ps", "cc", "so", "js", "ts", "go", "kt", "hs", "ml", "mm", "rb", "vb", "cs", "db", "gz", "xz", "bz"]
}
