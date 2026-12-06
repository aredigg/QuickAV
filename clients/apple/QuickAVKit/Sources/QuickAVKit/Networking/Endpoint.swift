import Foundation

/// Builds API URLs: `<base>/api/v1/<segments…>?<query>`.
///
/// Every path segment is percent-encoded on its own, including `/`, so a show, album or
/// artist name containing a slash stays one segment (the server decodes after splitting).
public struct Endpoint: Sendable, Equatable {
    /// The path segments after `/api/v1`.
    public let segments: [String]
    /// Query parameters, in order.
    public let query: [(String, String)]

    /// Creates an endpoint.
    public init(_ segments: String..., query: [(String, String)] = []) {
        self.segments = segments
        self.query = query
    }

    /// Creates an endpoint from an array of segments.
    public init(segments: [String], query: [(String, String)] = []) {
        self.segments = segments
        self.query = query
    }

    /// Characters left unencoded in a path segment: RFC 3986 unreserved characters.
    private static let unreserved = CharacterSet(charactersIn: "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~")

    /// Percent-encodes one path segment or query component.
    static func encode(_ text: String) -> String {
        text.addingPercentEncoding(withAllowedCharacters: unreserved) ?? text
    }

    /// The full URL relative to a server base URL (`http://host:port`).
    public func url(base: URL) -> URL {
        var text = base.absoluteString
        while text.hasSuffix("/") { text.removeLast() }
        text += "/api/v1/" + segments.map(Self.encode).joined(separator: "/")
        if !query.isEmpty {
            text += "?" + query.map { "\(Self.encode($0.0))=\(Self.encode($0.1))" }.joined(separator: "&")
        }
        // Every component is percent-encoded, so this is always a valid URL.
        return URL(string: text) ?? base
    }

    /// Compares segments and query.
    public static func == (lhs: Endpoint, rhs: Endpoint) -> Bool {
        lhs.segments == rhs.segments && lhs.query.elementsEqual(rhs.query) { $0 == $1 }
    }
}
