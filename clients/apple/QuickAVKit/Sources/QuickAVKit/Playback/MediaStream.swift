import AVFoundation

/// An item's stream: its address, and the cookies the server needs to send it (the unlock
/// token for locked media).
public struct MediaStream: Sendable {
    /// The address.
    public let url: URL
    /// The cookies sent with every request for it.
    public let cookies: [HTTPCookie]

    /// A stream at `url`, unlocked with `unlockToken` when there is one.
    public init(url: URL, unlockToken: String? = nil) {
        self.url = url
        guard let unlockToken, let host = url.host(), let cookie = HTTPCookie(properties: [
            .name: "QuickAV-Unlock", .value: unlockToken, .domain: host, .path: "/",
        ]) else {
            cookies = []
            return
        }
        cookies = [cookie]
    }

    /// The stream for AVFoundation. Players accept cookies for their requests, but have no
    /// public way to add a header.
    public func asset() -> AVURLAsset {
        AVURLAsset(url: url, options: cookies.isEmpty ? nil : [AVURLAssetHTTPCookiesKey: cookies])
    }
}

/// Players whose state Swift's Observation follows.
public enum ObservablePlayer {
    /// AVFoundation allows this only before the first player or player item is made.
    private static let enabled: Void = { AVPlayer.isObservationEnabled = true }()

    /// Makes players and player items made from now on observable. Needed only where a
    /// player item is made without a player.
    public static func enable() { enabled }

    /// An observable player. Every player in the app is made here.
    @MainActor public static func make() -> AVPlayer {
        enable()
        return AVPlayer()
    }
}
