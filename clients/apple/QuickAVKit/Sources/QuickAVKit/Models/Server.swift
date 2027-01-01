import Foundation
import Network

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
    /// A random ID of this app on this device: what the server learns about playing here is
    /// kept under it.
    public var device: String
    /// The kind of network the device is on.
    public var network = NetworkKind.other

    /// Creates client information.
    public init(name: String, platform: String, appVersion: String, device: String = "") {
        self.name = name
        self.platform = platform
        self.appVersion = appVersion
        self.device = device
    }

    /// The ID of this app on this device, made once and kept in `defaults`.
    public static func deviceID(in defaults: UserDefaults = .standard) -> String {
        let key = "deviceID"
        if let known = defaults.string(forKey: key) { return known }
        let new = UUID().uuidString
        defaults.set(new, forKey: key)
        return new
    }
}

/// The kinds of network a device can be on.
public enum NetworkKind: String, Codable, Sendable {
    /// A cable.
    case wired
    /// Wi-Fi.
    case wifi
    /// A mobile network.
    case mobile
    /// Something else, or none.
    case other

    /// The kind used for a connection made now.
    public static func current() async -> NetworkKind {
        for await path in NWPathMonitor() { return NetworkKind(path.availableInterfaces.map(\.type)) }
        return .other
    }

    /// The first known kind among interfaces, the preferred one first (a VPN is none).
    init(_ interfaces: [NWInterface.InterfaceType]) {
        self = interfaces.lazy.compactMap {
            switch $0 {
            case .wiredEthernet: .wired
            case .wifi: .wifi
            case .cellular: .mobile
            default: nil
            }
        }.first ?? .other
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

/// `POST /api/v1/items/{id}/playback` body: how a video played.
public struct PlaybackReport: Codable, Sendable, Equatable {
    /// Seconds played.
    public var seconds = 0
    /// How often it stopped to wait for data.
    public var stalls = 0
    /// Whether it was played in segments.
    public var segments = false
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
