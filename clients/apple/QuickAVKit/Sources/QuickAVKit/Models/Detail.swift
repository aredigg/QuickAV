import Foundation

/// One track of an item.
public struct Track: Codable, Sendable, Equatable, Identifiable {
    /// Track ID.
    public let id: Int
    /// `video`, `audio` or `subtitle`.
    public let kind: String
    /// RFC 6381 codec string.
    public let codec: String
    /// Dolby Vision codec string.
    public let dolbyVisionCodec: String?
    /// Language tag.
    public let language: String?
    /// Track name.
    public let title: String?
    /// Enabled by default.
    public let enabled: Bool
    /// Alternate group.
    public let alternateGroup: Int
    /// Video width.
    public let width: Int?
    /// Video height.
    public let height: Int?
    /// Frames per second.
    public let frameRate: Double?
    /// Bit depth.
    public let bitDepth: Int?
    /// `sdr`, `hdr10` or `hlg`.
    public let dynamicRange: String?
    /// Audio channels.
    public let channels: Int?
    /// Audio sample rate.
    public let sampleRate: Int?
    /// Dolby Atmos.
    public let atmos: Bool?
    /// Forced subtitles.
    public let forced: Bool?
    /// Average bitrate in bits per second.
    public let bitrate: Int?
}

/// A chapter marker.
public struct Chapter: Codable, Sendable, Equatable {
    /// Start in seconds.
    public let startSeconds: Double
    /// Title.
    public let title: String
}

/// Descriptive metadata.
public struct Metadata: Codable, Sendable, Equatable {
    /// Short description.
    public let description: String?
    /// Long description.
    public let longDescription: String?
    /// Show or channel description.
    public let showDescription: String?
    /// Genre.
    public let genre: String?
    /// Release date as tagged.
    public let date: String?
    /// Network.
    public let network: String?
    /// Episode ID.
    public let episodeId: String?
    /// Keywords.
    public let keywords: String?
    /// `explicit` or `clean`.
    public let advisory: String?
    /// Composer.
    public let composer: String?
    /// Copyright.
    public let copyright: String?
    /// Freeform tags (e.g. ViDL's `VIDEO_URL`).
    public let extra: [String: String]?
}

/// An embedded cover image.
public struct Artwork: Codable, Sendable, Equatable {
    /// Index for the artwork endpoint.
    public let index: Int
    /// The image type.
    public let mimeType: String
}

/// Why a track is not playable.
public enum Unplayable: Codable, Sendable, Equatable {
    /// The device cannot decode the codec.
    case codec(String)
    /// The picture is larger than the device can show.
    case resolution(width: Int, height: Int)
    /// The frame rate is too high.
    case frameRate(Double)
    /// A reason this client does not know (newer server).
    case other(String)

    /// The JSON keys of the tagged representation.
    private enum CodingKeys: String, CodingKey {
        /// The tag.
        case reason
        /// Codec string.
        case codec
        /// Picture width.
        case width
        /// Picture height.
        case height
        /// Frames per second.
        case fps
    }

    /// Decodes `{"reason": "...", ...}`.
    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        let reason = try container.decode(String.self, forKey: .reason)
        switch reason {
        case "codec": self = .codec(try container.decode(String.self, forKey: .codec))
        case "resolution":
            self = .resolution(width: try container.decode(Int.self, forKey: .width), height: try container.decode(Int.self, forKey: .height))
        case "frameRate": self = .frameRate(try container.decode(Double.self, forKey: .fps))
        default: self = .other(reason)
        }
    }

    /// Encodes the tagged representation.
    public func encode(to encoder: any Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .codec(let codec):
            try container.encode("codec", forKey: .reason)
            try container.encode(codec, forKey: .codec)
        case .resolution(let width, let height):
            try container.encode("resolution", forKey: .reason)
            try container.encode(width, forKey: .width)
            try container.encode(height, forKey: .height)
        case .frameRate(let fps):
            try container.encode("frameRate", forKey: .reason)
            try container.encode(fps, forKey: .fps)
        case .other(let reason):
            try container.encode(reason, forKey: .reason)
        }
    }
}

/// The playability of one track.
public struct TrackPlayability: Codable, Sendable, Equatable {
    /// The track ID.
    public let trackId: Int
    /// Whether it plays.
    public let playable: Bool
    /// Whether it plays as Dolby Vision.
    public let dolbyVision: Bool?
    /// Why not.
    public let reasons: [Unplayable]?
}

/// The playability of an item for this client.
public struct Playability: Codable, Sendable, Equatable {
    /// Whether the item plays.
    public let playable: Bool
    /// Per-track details.
    public let tracks: [TrackPlayability]
}

/// `GET /api/v1/items/{id}`: an item with everything known about it.
public struct ItemDetail: Decodable, Sendable, Equatable {
    /// The list fields (decoded from the same JSON object).
    public let item: Item
    /// File size in bytes.
    public let size: Int
    /// Tracks.
    public let tracks: [Track]
    /// Chapters.
    public let chapters: [Chapter]
    /// Metadata.
    public let metadata: Metadata
    /// Cover images.
    public let artwork: [Artwork]
    /// Playability for this client (with a session).
    public let playability: Playability?

    /// The detail-only JSON keys.
    private enum CodingKeys: String, CodingKey {
        /// File size.
        case size
        /// Tracks.
        case tracks
        /// Chapters.
        case chapters
        /// Metadata.
        case metadata
        /// Artwork.
        case artwork
        /// Playability.
        case playability
    }

    /// Decodes the flattened object: list fields plus details.
    public init(from decoder: any Decoder) throws {
        item = try Item(from: decoder)
        let container = try decoder.container(keyedBy: CodingKeys.self)
        size = try container.decode(Int.self, forKey: .size)
        tracks = try container.decode([Track].self, forKey: .tracks)
        chapters = try container.decode([Chapter].self, forKey: .chapters)
        metadata = try container.decode(Metadata.self, forKey: .metadata)
        artwork = try container.decode([Artwork].self, forKey: .artwork)
        playability = try container.decodeIfPresent(Playability.self, forKey: .playability)
    }

    /// The video tracks.
    public var videoTracks: [Track] { tracks.filter { $0.kind == "video" } }
    /// The audio tracks.
    public var audioTracks: [Track] { tracks.filter { $0.kind == "audio" } }
    /// The subtitle tracks.
    public var subtitleTracks: [Track] { tracks.filter { $0.kind == "subtitle" } }
}
