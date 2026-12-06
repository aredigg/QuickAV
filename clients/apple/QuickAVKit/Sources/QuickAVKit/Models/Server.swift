import Foundation

/// `GET /api/v1/server`: who the server is and how current its library is.
public struct ServerInfo: Codable, Sendable, Equatable {
    /// The configured server name.
    public let name: String
    /// A stable identifier of the server installation.
    public let id: String
    /// The server version.
    public let version: String
    /// The API version (1).
    public let apiVersion: Int
    /// The library's update ID; it grows with every change.
    public let updateId: Int
    /// Whether a PIN protects some media.
    public let pinRequired: Bool
    /// Whether the request carried a valid unlock token.
    public let unlocked: Bool
}

/// `GET /api/v1/codecs`: every codec string in the library.
public struct CodecList: Codable, Sendable, Equatable {
    /// RFC 6381 codec strings, including Dolby Vision strings.
    public let codecs: [String]
}

/// The largest picture (and frame rate) a client can show.
public struct VideoLimits: Codable, Sendable, Equatable {
    /// Maximum width in pixels.
    public var maxWidth: Int
    /// Maximum height in pixels.
    public var maxHeight: Int
    /// Maximum frames per second, when limited.
    public var maxFrameRate: Double?

    /// Creates limits.
    public init(maxWidth: Int, maxHeight: Int, maxFrameRate: Double? = nil) {
        self.maxWidth = maxWidth
        self.maxHeight = maxHeight
        self.maxFrameRate = maxFrameRate
    }
}

/// What this client can play, as registered with the server.
public struct Capabilities: Codable, Sendable, Equatable {
    /// Codec strings the platform reported as decodable.
    public var codecs: [String]
    /// Display limits, when any.
    public var videoLimits: VideoLimits?

    /// Creates capabilities.
    public init(codecs: [String], videoLimits: VideoLimits? = nil) {
        self.codecs = codecs
        self.videoLimits = videoLimits
    }
}

/// Who is registering a session (shown in server diagnostics only).
public struct ClientInfo: Codable, Sendable, Equatable {
    /// Device or app name.
    public var name: String
    /// Platform and OS version.
    public var platform: String
    /// App version.
    public var appVersion: String

    /// Creates client information.
    public init(name: String, platform: String, appVersion: String) {
        self.name = name
        self.platform = platform
        self.appVersion = appVersion
    }
}

/// `POST /api/v1/sessions` body.
public struct SessionRequest: Codable, Sendable, Equatable {
    /// Who is registering.
    public var client: ClientInfo
    /// What the client can play.
    public var capabilities: Capabilities

    /// Creates a registration.
    public init(client: ClientInfo, capabilities: Capabilities) {
        self.client = client
        self.capabilities = capabilities
    }
}

/// `POST /api/v1/sessions` answer.
public struct SessionCreated: Codable, Sendable, Equatable {
    /// The session token (sent as `X-QuickAV-Session`).
    public let session: String
    /// Seconds without requests after which the server forgets the session.
    public let idleExpirySeconds: Int
}

/// `POST /api/v1/unlock` answer.
public struct UnlockGranted: Codable, Sendable, Equatable {
    /// The unlock token (sent as `X-QuickAV-Unlock`).
    public let token: String
    /// Seconds until the token expires.
    public let expiresInSeconds: Int
}

/// An error answer of the API: a stable code and a message.
public struct APIErrorBody: Codable, Sendable, Equatable {
    /// The stable code, e.g. `unknown_session`, `wrong_pin`.
    public let error: String
    /// The explanation.
    public let message: String
}
