import Foundation

/// A link into the app: `quickav://item/<id>[?server=<server id>][&play=1]`.
///
/// The tvOS Top Shelf opens these (`play=1` for its play button). The server ID lets the
/// app ignore a link meant for a server it is no longer connected to.
public struct DeepLink: Equatable, Sendable {
    /// The URL scheme registered by the app.
    public static let scheme = "quickav"

    /// The item to open.
    public var item: Int
    /// The ID of the server the item belongs to, if known.
    public var server: String?
    /// Start playback right away (instead of showing the details).
    public var play: Bool

    /// Creates a link.
    public init(item: Int, server: String?, play: Bool) {
        self.item = item
        self.server = server
        self.play = play
    }

    /// Parses a link; `nil` for anything that is not a well-formed item link.
    public init?(url: URL) {
        guard url.scheme == Self.scheme, url.host() == "item",
              let components = URLComponents(url: url, resolvingAgainstBaseURL: false) else { return nil }
        let path = components.path.split(separator: "/", omittingEmptySubsequences: false).dropFirst()
        guard path.count == 1, let first = path.first, let item = Int(first) else { return nil }
        let query = components.queryItems ?? []
        self.item = item
        self.server = query.first { $0.name == "server" }?.value
        self.play = query.first { $0.name == "play" }?.value == "1"
    }

    /// The link as a URL.
    public var url: URL {
        var components = URLComponents()
        components.scheme = Self.scheme
        components.host = "item"
        components.path = "/\(item)"
        var query: [URLQueryItem] = []
        if let server { query.append(URLQueryItem(name: "server", value: server)) }
        if play { query.append(URLQueryItem(name: "play", value: "1")) }
        components.queryItems = query.isEmpty ? nil : query
        // Built from validated parts, so this cannot fail.
        return components.url ?? URL(fileURLWithPath: "/")
    }
}
