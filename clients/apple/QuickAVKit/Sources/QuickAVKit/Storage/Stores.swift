import Foundation
import Security

/// Stores small secrets (unlock tokens) in the Keychain, per server.
public struct KeychainStore: Sendable {
    /// The Keychain service name.
    public let service: String

    /// Creates a store for a service name.
    public init(service: String = "com.jackalworks.quickav") {
        self.service = service
    }

    /// The query identifying one item.
    private func query(_ account: String) -> [String: Any] {
        [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service, kSecAttrAccount as String: account]
    }

    /// Saves (or replaces) a value; returns whether it worked.
    @discardableResult
    public func set(_ value: String, for account: String) -> Bool {
        SecItemDelete(query(account) as CFDictionary)
        var item = query(account)
        item[kSecValueData as String] = Data(value.utf8)
        item[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlock
        return SecItemAdd(item as CFDictionary, nil) == errSecSuccess
    }

    /// Reads a value.
    public func value(for account: String) -> String? {
        var item = query(account)
        item[kSecReturnData as String] = true
        item[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: CFTypeRef?
        guard SecItemCopyMatching(item as CFDictionary, &result) == errSecSuccess, let data = result as? Data else { return nil }
        return String(data: data, encoding: .utf8)
    }

    /// Removes a value.
    public func remove(_ account: String) {
        SecItemDelete(query(account) as CFDictionary)
    }
}

/// A server the user has connected to.
public struct SavedServer: Codable, Sendable, Equatable, Identifiable, Hashable {
    /// The server's stable ID.
    public var id: String
    /// Its name.
    public var name: String
    /// Its base URL.
    public var url: URL
    /// The profile chosen on this device, if any.
    public var profileID: Int?

    /// Creates a saved server.
    public init(id: String, name: String, url: URL, profileID: Int? = nil) {
        self.id = id
        self.name = name
        self.url = url
        self.profileID = profileID
    }
}

/// Remembers servers and the last one used, in `UserDefaults`.
public struct ServerStore: Sendable {
    /// The defaults suite name (`nil`: standard defaults).
    private let suite: String?
    /// The key of the server list.
    private static let serversKey = "quickav.servers"
    /// The key of the last used server.
    private static let currentKey = "quickav.currentServer"
    /// The App Group suite shared by the tvOS app and its Top Shelf extension.
    public static let appGroup = "group.com.jackalworks.quickav"

    /// Creates a store; tests pass their own suite name.
    public init(suite: String? = nil) {
        self.suite = suite
    }

    /// The defaults in use.
    private var defaults: UserDefaults {
        suite.flatMap(UserDefaults.init(suiteName:)) ?? .standard
    }

    /// All remembered servers.
    public var servers: [SavedServer] {
        guard let data = defaults.data(forKey: Self.serversKey) else { return [] }
        return (try? JSONDecoder().decode([SavedServer].self, from: data)) ?? []
    }

    /// The last used server.
    public var current: SavedServer? {
        let id = defaults.string(forKey: Self.currentKey)
        return servers.first { $0.id == id }
    }

    /// Adds or updates a server and makes it current.
    public func save(_ server: SavedServer) {
        var list = servers.filter { $0.id != server.id }
        list.append(server)
        if let data = try? JSONEncoder().encode(list) {
            defaults.set(data, forKey: Self.serversKey)
        }
        defaults.set(server.id, forKey: Self.currentKey)
    }

    /// Forgets a server.
    public func remove(_ id: String) {
        let list = servers.filter { $0.id != id }
        if let data = try? JSONEncoder().encode(list) {
            defaults.set(data, forKey: Self.serversKey)
        }
        if defaults.string(forKey: Self.currentKey) == id {
            defaults.removeObject(forKey: Self.currentKey)
        }
    }
}
