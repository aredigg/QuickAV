import AVFoundation

/// An item's stream: its address, and the cookies the server needs to send it (the unlock
/// token for locked media).
public struct MediaStream: Sendable {
    /// The address.
    public let url: URL
    /// The cookies sent with every request for it.
    public let cookies: [HTTPCookie]
    /// The chapters, for the player when it gets segments: it does not find them there.
    public var chapters: [Chapter] = []
    /// The address of the file itself, to play when this stream cannot start. Apple's player
    /// refuses HDR10 in segments, but not from the file, when the screen is not showing HDR.
    public var file: URL?
    /// The address of the same video in segments, to go on with when this stream stalls: the
    /// player keeps much more of those ahead.
    public var segments: URL?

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

    /// The file to play when this stream cannot start.
    var fallback: MediaStream? {
        file.map { MediaStream(url: $0, cookies: cookies) }
    }

    /// The segments to go on with when this stream stalls; the file again if they cannot start.
    var afterStall: MediaStream? {
        guard let segments else { return nil }
        var stream = MediaStream(url: segments, cookies: cookies)
        stream.file = url
        stream.chapters = chapters
        return stream
    }

    /// Whether this is a video in segments.
    var isSegments: Bool { file != nil }

    /// A stream at `url` with the cookies of another.
    private init(url: URL, cookies: [HTTPCookie]) {
        self.url = url
        self.cookies = cookies
    }

    /// The stream for AVFoundation. Players accept cookies for their requests, but have no
    /// public way to add a header.
    public func asset() -> AVURLAsset {
        AVURLAsset(url: url, options: cookies.isEmpty ? nil : [AVURLAssetHTTPCookiesKey: cookies])
    }
}

extension Chapter {
    /// Chapters as the player's own kind: each lasts until the next, the last until `end`.
    static func markers(_ chapters: [Chapter], until end: Double) -> [AVTimedMetadataGroup] {
        let ends = chapters.dropFirst().map(\.startSeconds) + [end]
        return zip(chapters, ends).filter { $0.startSeconds < $1 }.map { chapter, end in
            let title = AVMutableMetadataItem()
            title.identifier = .commonIdentifierTitle
            title.value = chapter.title as NSString
            title.extendedLanguageTag = "und"
            let range = CMTimeRange(
                start: CMTime(seconds: chapter.startSeconds, preferredTimescale: 600),
                end: CMTime(seconds: end, preferredTimescale: 600)
            )
            return AVTimedMetadataGroup(items: [title], timeRange: range)
        }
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
