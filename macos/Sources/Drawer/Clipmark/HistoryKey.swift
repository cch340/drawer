import CryptoKit
import Foundation
import Security

/// The history's encryption key, kept in the login Keychain (this Mac only).
///
/// Without an Apple Developer ID, macOS lets only the exact build that saved a Keychain item read it
/// without asking for the login password. So each build keeps a copy of its own (`mine`), and an update
/// passes the key on: the old version writes it to a file as it quits, and the new one saves its copy and
/// deletes the file (`handOver`, `takeHandover`). `original` is the first one made, never deleted: a build
/// with neither reads that, which macOS asks about once.
@MainActor
struct HistoryKey {
    var service = "local.cropmark.clipmark"
    var history = ClipStore.defaultURL
    private static let original = "history-key"
    /// A key left longer ago than this isn't used. (An update takes seconds; saving a recording first, minutes.)
    private static let handoverLasts: TimeInterval = 60 * 60

    var handoverURL: URL { history.deletingLastPathComponent().appendingPathComponent(".key-for-update") }

    func load() throws -> SymmetricKey {
        // Only a key that opens the history is taken from the file: anything could have put one there.
        if let key = takeHandover(), ClipStore.opens(history, with: key) == true {
            if saveMine(key) { forgetOtherBuilds() }
            return key
        }
        if let mine = Self.mine, let key = try? read(mine), ClipStore.opens(history, with: key) != false {
            return key
        }
        do {
            let key = try read(Self.original)
            saveMine(key)
            return key
        } catch Problem.status(errSecItemNotFound) {
            let key = SymmetricKey(size: .bits256)
            let added = add(key, Self.original)
            guard added == errSecSuccess else {
                throw ClipStoreError.message("Couldn't save the history's key in the Keychain (\(added)).")
            }
            saveMine(key)
            return key
        } catch Problem.status(let status) {
            throw ClipStoreError.message("Couldn't read the history's key from the Keychain (\(status)).")
        }
    }

    // MARK: - From one version to the next

    /// Leaves the key in a file only this account can read, for the version that opens next.
    func handOver(_ key: SymmetricKey) {
        let path = handoverURL.path
        unlink(path)
        let file = open(path, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, 0o600)
        guard file >= 0 else { return }
        let written = key.withUnsafeBytes { write(file, $0.baseAddress, $0.count) }
        close(file)
        if written != 32 { unlink(path) }
        var url = handoverURL
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? url.setResourceValues(values)
    }

    /// The key the last version left. The file is deleted whatever is in it.
    private func takeHandover() -> SymmetricKey? {
        let path = handoverURL.path
        let file = open(path, O_RDONLY | O_NOFOLLOW)
        defer { unlink(path) }
        guard file >= 0 else { return nil }
        defer { close(file) }
        var info = stat()
        guard fstat(file, &info) == 0, info.st_uid == getuid(), info.st_mode & 0o077 == 0, info.st_size == 32,
              abs(Date().timeIntervalSince1970 - TimeInterval(info.st_mtimespec.tv_sec)) < Self.handoverLasts else { return nil }
        var bytes = [UInt8](repeating: 0, count: 32)
        guard Darwin.read(file, &bytes, 32) == 32 else { return nil }
        return SymmetricKey(data: bytes)
    }

    // MARK: - The Keychain

    private enum Problem: Error { case status(OSStatus) }

    /// This build's own item. macOS knows an app signed by an Apple developer by its team, so all of
    /// that team's builds share one; any other app by the hash of its code.
    static let mine: String? = {
        var code: SecCode?
        var file: SecStaticCode?
        var info: CFDictionary?
        guard SecCodeCopySelf([], &code) == errSecSuccess, let code,
              SecCodeCopyStaticCode(code, [], &file) == errSecSuccess, let file,
              SecCodeCopySigningInformation(file, SecCSFlags(rawValue: kSecCSSigningInformation), &info) == errSecSuccess,
              let info = info as? [String: Any] else { return nil }
        if let team = info[kSecCodeInfoTeamIdentifier as String] as? String { return "\(original).team-\(team)" }
        guard let hash = info[kSecCodeInfoUnique as String] as? Data else { return nil }
        return buildPrefix + hash.map { String(format: "%02x", $0) }.joined()
    }()
    private static let buildPrefix = "\(original).build-"

    private func item(_ account: String) -> [String: Any] {
        [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service, kSecAttrAccount as String: account]
    }

    private func read(_ account: String) throws -> SymmetricKey {
        var query = item(account)
        query[kSecReturnData as String] = true
        var found: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &found)
        guard status == errSecSuccess else { throw Problem.status(status) }
        guard let data = found as? Data, data.count == 32 else { throw Problem.status(errSecDecode) }
        return SymmetricKey(data: data)
    }

    private func add(_ key: SymmetricKey, _ account: String) -> OSStatus {
        var query = item(account)
        query[kSecValueData as String] = key.withUnsafeBytes { Data($0) }
        query[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        query[kSecAttrLabel as String] = "Drawer clipboard history key"
        return SecItemAdd(query as CFDictionary, nil)
    }

    /// Saved by this build, so this build can read it without asking.
    @discardableResult
    private func saveMine(_ key: SymmetricKey) -> Bool {
        guard let mine = Self.mine else { return false }
        SecItemDelete(item(mine) as CFDictionary)
        return add(key, mine) == errSecSuccess
    }

    /// The copies of versions this one replaced. (Not `original`, and not a developer's builds.)
    private func forgetOtherBuilds() {
        let query: [String: Any] = [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service,
                                    kSecReturnAttributes as String: true, kSecMatchLimit as String: kSecMatchLimitAll]
        var found: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &found) == errSecSuccess, let items = found as? [[String: Any]] else { return }
        for account in items.compactMap({ $0[kSecAttrAccount as String] as? String })
        where account.hasPrefix(Self.buildPrefix) && account != Self.mine {
            SecItemDelete(item(account) as CFDictionary)
        }
    }

    #if DEBUG
    /// The accounts there are, for the update check.
    func accounts() -> [String] {
        let query: [String: Any] = [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service,
                                    kSecReturnAttributes as String: true, kSecMatchLimit as String: kSecMatchLimitAll]
        var found: CFTypeRef?
        SecItemCopyMatching(query as CFDictionary, &found)
        return ((found as? [[String: Any]]) ?? []).compactMap { $0[kSecAttrAccount as String] as? String }.sorted()
    }
    #endif
}
