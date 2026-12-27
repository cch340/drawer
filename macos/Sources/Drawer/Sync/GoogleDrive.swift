import CryptoKit
import Foundation
import os

// Signing in to Google in the browser, and Drawer's hidden folder in Google Drive. A port of the
// Windows app's `sync/google.rs`.
//
// The browser comes back to a port on this Mac (Google's way for desktop apps), with a code that
// only this Drawer can use (PKCE). Drawer asks for its own folder and nothing else.
//
// **Never call Google's `revoke` for one device:** it signs out all of the person's devices.

/// Why something didn't work.
enum SyncTrouble: Error, Equatable {
    /// Google wants the person to sign in again.
    case signIn
    /// Another device has a newer Drawer, whose file this one can't read.
    case newer
    /// The person cancelled.
    case cancelled
    /// What happened, to finish "Couldn't …: ".
    case other(String)

    fileprivate static let nonsense = SyncTrouble.other("Google's answer made no sense")
}

/// Google's addresses, and Drawer's registration there.
struct GoogleService: Sendable {
    var signIn = "https://accounts.google.com/o/oauth2/v2/auth"
    var token = "https://oauth2.googleapis.com/token"
    var api = "https://www.googleapis.com"
    var id: String
    var secret: String

    static let scope = "https://www.googleapis.com/auth/drive.appdata"

    /// The registration `build.sh` puts in the app; nil for a copy built without it. It's never in
    /// the source: the repo is public, and Google's terms don't allow it there.
    static func inApp() -> GoogleService? {
        guard let url = Bundle.main.url(forResource: "google-client", withExtension: "json"), let data = try? Data(contentsOf: url),
              let client = (try? JSONDecoder().decode(JSONValue.self, from: data))?["installed"],
              let id = client["client_id"]?.asString, let secret = client["client_secret"]?.asString else { return nil }
        return GoogleService(id: id, secret: secret)
    }

    // MARK: - Asking

    private final class NoRedirects: NSObject, URLSessionTaskDelegate {
        func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
                        newRequest request: URLRequest) async -> URLRequest? { nil }
    }

    /// Without cookies or anything kept on disk.
    private static let web: URLSession = {
        let config = URLSessionConfiguration.ephemeral
        config.httpShouldSetCookies = false
        config.httpCookieAcceptPolicy = .never
        config.urlCache = nil
        config.timeoutIntervalForRequest = 30
        config.timeoutIntervalForResource = 5 * 60
        return URLSession(configuration: config, delegate: NoRedirects(), delegateQueue: nil)
    }()

    static func send(_ method: String, _ address: String, headers: [String: String] = [:], body: Data? = nil) async throws -> (status: Int, body: Data) {
        guard let url = URL(string: address) else { throw SyncTrouble.nonsense }
        var request = URLRequest(url: url)
        request.httpMethod = method
        request.httpBody = body
        for (name, value) in headers { request.setValue(value, forHTTPHeaderField: name) }
        do {
            let (data, response) = try await web.data(for: request)
            return ((response as? HTTPURLResponse)?.statusCode ?? 0, data)
        } catch let error as URLError {
            switch error.code {
            case .cancelled: throw SyncTrouble.cancelled
            case .notConnectedToInternet, .networkConnectionLost, .cannotFindHost, .cannotConnectToHost, .dnsLookupFailed:
                throw SyncTrouble.other("there's no connection to Google")
            case .timedOut: throw SyncTrouble.other("Google took too long to answer")
            default: throw SyncTrouble.other("the connection to Google failed (\(error.code.rawValue))")
            }
        } catch {
            throw SyncTrouble.cancelled
        }
    }

    /// `text` for a web address.
    static func escape(_ text: String) -> String {
        text.addingPercentEncoding(withAllowedCharacters: CharacterSet(charactersIn: "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~")) ?? ""
    }

    static func query(_ fields: KeyValuePairs<String, String>) -> String {
        fields.map { "\($0.key)=\(escape($0.value))" }.joined(separator: "&")
    }

    /// Bytes as text that fits in a web address.
    static func forAddress(_ bytes: some Sequence<UInt8>) -> String {
        Data(bytes).base64EncodedString().replacingOccurrences(of: "+", with: "-").replacingOccurrences(of: "/", with: "_").replacingOccurrences(of: "=", with: "")
    }

    /// Random text for a web address (`SystemRandomNumberGenerator` is fit for keys).
    static func random() -> String { forAddress((0..<32).map { _ in UInt8.random(in: .min ... .max) }) }

    fileprivate func askForToken(_ fields: KeyValuePairs<String, String>) async throws -> JSONValue {
        let (status, body) = try await Self.send("POST", token, headers: ["Content-Type": "application/x-www-form-urlencoded"], body: Data(Self.query(fields).utf8))
        let answer = (try? JSONDecoder().decode(JSONValue.self, from: body)) ?? .null
        if status == 200 { return answer }
        let error = answer["error"]?.asString
        if error == "invalid_grant" { throw SyncTrouble.signIn }
        throw SyncTrouble.other("Google answered \(status)" + (error.map { " (\($0))" } ?? ""))
    }
}

/// A sign-in that waits for the browser.
final class GoogleSignIn: Sendable {
    /// To open in the browser.
    let address: String
    private let service: GoogleService
    private let server: LocalServer
    private let backTo: String
    private let state = GoogleService.random()
    private let verifier = GoogleService.random()
    /// How long the browser is waited for.
    private static let patience: TimeInterval = 15 * 60

    init(_ service: GoogleService) throws {
        self.service = service
        server = try LocalServer()
        backTo = "http://127.0.0.1:\(server.port)"
        address = service.signIn + "?" + GoogleService.query([
            "client_id": service.id, "redirect_uri": backTo, "response_type": "code", "scope": GoogleService.scope, "state": state,
            "code_challenge": GoogleService.forAddress(SHA256.hash(data: Data(verifier.utf8))), "code_challenge_method": "S256",
            "access_type": "offline", "prompt": "consent",
        ])
    }

    /// Waits until the person has chosen Allow, or this task is cancelled.
    func wait() async throws -> GoogleSession {
        let until = Date().addingTimeInterval(Self.patience)
        while Date() < until {
            if Task.isCancelled { throw SyncTrouble.cancelled }
            let request = await withCheckedContinuation { done in
                DispatchQueue.global(qos: .userInitiated).async { [server] in done.resume(returning: server.next(milliseconds: 200)) }
            }
            if let request, let session = try await answer(request) { return session }
        }
        throw SyncTrouble.other("nobody signed in for 15 minutes")
    }

    /// Handles one visit. nil: it wasn't Google's answer (browsers also ask for an icon).
    private func answer(_ request: LocalServer.Request) async throws -> GoogleSession? {
        let query = request.target.split(separator: "?", maxSplits: 1).dropFirst().first ?? ""
        var fields: [String: String] = [:]
        for pair in query.split(separator: "&") {
            let parts = pair.split(separator: "=", maxSplits: 1)
            if parts.count == 2 { fields[String(parts[0])] = parts[1].replacingOccurrences(of: "+", with: " ").removingPercentEncoding }
        }
        guard request.method == "GET", fields["state"] == state else {
            request.answer("404 Not Found", Self.page("Nothing here", "This page is only for signing in to Drawer."))
            return nil
        }
        do {
            guard let code = fields["code"] else {
                let error = fields["error"] ?? "access_denied"
                throw error == "access_denied" ? SyncTrouble.cancelled : .other("Google said “\(error)”")
            }
            let session = try await exchange(code)
            request.answer("200 OK", Self.page("Drawer is connected", "You can close this tab and go back to Drawer."))
            return session
        } catch {
            let cancelled = error as? SyncTrouble == .cancelled
            request.answer("200 OK", Self.page("Drawer isn't connected", cancelled ? "Nothing was changed. You can close this tab." : "Go back to Drawer to see why, and try again."))
            throw error
        }
    }

    private func exchange(_ code: String) async throws -> GoogleSession {
        let answer = try await service.askForToken([
            "client_id": service.id, "client_secret": service.secret, "code": code, "code_verifier": verifier,
            "grant_type": "authorization_code", "redirect_uri": backTo,
        ])
        // Google lets people leave a box unticked.
        guard (answer["scope"]?.asString ?? "").split(separator: " ").contains(where: { $0 == GoogleService.scope }) else {
            throw SyncTrouble.other("Google Drive wasn't allowed. Try again, and tick its box if Google shows one")
        }
        guard let refresh = answer["refresh_token"]?.asString, let access = answer["access_token"]?.asString else { throw SyncTrouble.nonsense }
        return GoogleSession(service, refresh: refresh, access: access)
    }

    private static func page(_ title: String, _ body: String) -> Data {
        Data("""
        <!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>\(title)</title><style>:root{color-scheme:light dark}body{font:16px/1.5 system-ui,sans-serif;min-height:90vh;display:grid;place-content:center;text-align:center;margin:0 24px}h1{font-size:28px;font-weight:600;margin:12px 0 8px}p{margin:0;opacity:.75}</style></head><body><div><svg width="64" height="64" viewBox="0 0 64 64" aria-hidden="true"><rect width="64" height="64" rx="14" fill="#2b2b3a"/><rect x="9" y="10" width="46" height="18" rx="3" fill="#fff"/><rect x="12" y="34" width="40" height="17" rx="3" fill="#fff"/><rect x="24" y="17" width="16" height="4" rx="2" fill="#e3208b"/><rect x="24" y="40" width="16" height="4" rx="2" fill="#0098da"/></svg></div><h1>\(title)</h1><p>\(body)</p></body></html>
        """.utf8)
    }
}

/// Signed in: `refresh` is what's kept, encrypted, between starts.
final class GoogleSession: Sendable {
    let refresh: String
    private let service: GoogleService
    private let access: OSAllocatedUnfairLock<String?>

    /// A device's file in Drive.
    struct Place: Codable, Equatable, Sendable {
        var id: String
        /// Google's time of its last change.
        var modified: String
    }

    /// What's in the folder.
    struct Fetched: Sendable {
        var present: [Place] = []
        /// Those that changed since they were last read.
        var files: [(place: Place, file: SyncFile)] = []
    }

    init(_ service: GoogleService, refresh: String, access: String? = nil) {
        self.service = service
        self.refresh = refresh
        self.access = OSAllocatedUnfairLock(initialState: access)
    }

    private func renew() async throws -> String {
        let answer = try await service.askForToken(["client_id": service.id, "client_secret": service.secret, "grant_type": "refresh_token", "refresh_token": refresh])
        guard let new = answer["access_token"]?.asString else { throw SyncTrouble.nonsense }
        access.withLock { $0 = new }
        return new
    }

    /// Asks Drive something. An answer of 404 comes back as nil.
    private func ask(_ method: String, _ path: String, type: String = "application/json", _ body: Data? = nil) async throws -> Data? {
        let current = access.withLock { $0 }
        let key: String
        if let current { key = current } else { key = try await renew() }
        func send(_ key: String) async throws -> (status: Int, body: Data) {
            try await GoogleService.send(method, service.api + path, headers: ["Authorization": "Bearer \(key)", "Content-Type": type], body: body)
        }
        var answer = try await send(key)
        if answer.status == 401, current != nil { answer = try await send(try await renew()) }
        switch answer.status {
        case 200...299: return answer.body
        case 401: throw SyncTrouble.signIn
        case 404: return nil
        default:
            let json = try? JSONDecoder().decode(JSONValue.self, from: answer.body)
            switch json?["error"]?["errors"]?.asArray?.first?["reason"]?.asString {
            case "insufficientPermissions": throw SyncTrouble.signIn
            case "storageQuotaExceeded": throw SyncTrouble.other("your Google storage is full")
            default: throw SyncTrouble.other("Google Drive answered \(answer.status)")
            }
        }
    }

    private func json(_ path: String) async throws -> JSONValue {
        guard let data = try await ask("GET", path), let json = try? JSONDecoder().decode(JSONValue.self, from: data) else { throw SyncTrouble.nonsense }
        return json
    }

    /// The Google account's address, to show.
    func account() async throws -> String {
        try await json("/drive/v3/about?fields=user(emailAddress)")["user"]?["emailAddress"]?.asString ?? "Google Drive"
    }

    private func list() async throws -> [Place] {
        var places: [Place] = [], more = ""
        while true {
            let page = try await json("/drive/v3/files?spaces=appDataFolder&pageSize=100&fields=nextPageToken,files(id,modifiedTime)\(more)")
            for f in page["files"]?.asArray ?? [] {
                if let id = f["id"]?.asString, let modified = f["modifiedTime"]?.asString { places.append(Place(id: id, modified: modified)) }
            }
            guard let next = page["nextPageToken"]?.asString, places.count < 1000 else { return places }
            more = "&pageToken=\(GoogleService.escape(next))"
        }
    }

    /// The files that aren't in `known`. A damaged one is left out: its device writes it again.
    func fetch(known: [Place]) async throws -> Fetched {
        var fetched = Fetched(present: try await list())
        for place in fetched.present where !known.contains(place) {
            guard let data = try await ask("GET", "/drive/v3/files/\(GoogleService.escape(place.id))?alt=media") else { continue }
            do {
                fetched.files.append((place, try SyncFile.decode(data)))
            } catch SyncFile.Unreadable.newer {
                throw SyncTrouble.newer
            } catch {}
        }
        return fetched
    }

    /// Writes this device's file: over `place`, or a new one if that's gone.
    func write(_ file: SyncFile, over place: Place?) async throws -> Place {
        guard let data = try? file.encoded() else { throw SyncTrouble.other("the snippets couldn't be written as JSON") }
        var answer: Data?
        if let place {
            answer = try await ask("PATCH", "/upload/drive/v3/files/\(GoogleService.escape(place.id))?uploadType=media&fields=id,modifiedTime", data)
        }
        if answer == nil {
            let about = JSONValue.object(["name": .string("\(file.device.id).json"), "parents": .array([.string("appDataFolder")])])
            let between = GoogleService.random()
            let part = "Content-Type: application/json; charset=UTF-8\r\n\r\n"
            var body = Data("--\(between)\r\n\(part)".utf8)
            body.append((try? JSONEncoder().encode(about)) ?? Data())
            body.append(Data("\r\n--\(between)\r\n\(part)".utf8))
            body.append(data)
            body.append(Data("\r\n--\(between)--\r\n".utf8))
            answer = try await ask("POST", "/upload/drive/v3/files?uploadType=multipart&fields=id,modifiedTime", type: "multipart/related; boundary=\(between)", body)
        }
        guard let answer else { throw SyncTrouble.other("Google Drive answered 404") }
        guard let json = try? JSONDecoder().decode(JSONValue.self, from: answer), let id = json["id"]?.asString,
              let modified = json["modifiedTime"]?.asString else { throw SyncTrouble.nonsense }
        return Place(id: id, modified: modified)
    }

    /// Deletes everything in Drawer's folder.
    func deleteAll() async throws {
        for place in try await list() { _ = try await ask("DELETE", "/drive/v3/files/\(GoogleService.escape(place.id))") }
    }
}
