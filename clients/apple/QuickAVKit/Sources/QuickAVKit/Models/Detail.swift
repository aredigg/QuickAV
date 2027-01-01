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
    /// The values behind the stream's tags (see ``StreamTags``).
    public let tags: TrackTags?
}

/// The values behind a stream's tags, worked out by the server (Design.md §5.5.3). Codes
/// are kept as text so that a newer server's codes do not break decoding.
public struct TrackTags: Codable, Sendable, Equatable {
    /// AR: `vertical`, `square`, `widescreen`, `cinema` or `wideCinema`.
    public let shape: String?
    /// Res: `8K` … `SD`.
    public let resolution: String?
    /// FR: whole frames per second.
    public let frameRate: Int?
    /// HDR: `hdr10`, `hlg` or `dolbyVision`.
    public let hdr: String?
    /// Lang: the language code (`en`, `eng`).
    public let language: String?
    /// The language's country (`US`).
    public let country: String?
    /// Ch: channels.
    public let channels: Int?
    /// SR: kHz as shown (`44.1`).
    public let sampleRate: String?
    /// BIT: bits per sample.
    public let bitDepth: Int?
    /// Spec: `dolbyAtmos`.
    public let special: String?
    /// Codec: `AVC`, `HEVC`, `AV1`, `AAC`, `ALAC`, `AC3` or `EAC3`.
    public let codec: String?

    /// Creates tag values (tests and previews).
    public init(shape: String? = nil, resolution: String? = nil, frameRate: Int? = nil, hdr: String? = nil, language: String? = nil, country: String? = nil, channels: Int? = nil, sampleRate: String? = nil, bitDepth: Int? = nil, special: String? = nil, codec: String? = nil) {
        self.shape = shape
        self.resolution = resolution
        self.frameRate = frameRate
        self.hdr = hdr
        self.language = language
        self.country = country
        self.channels = channels
        self.sampleRate = sampleRate
        self.bitDepth = bitDepth
        self.special = special
        self.codec = codec
    }
}

/// The item's own tags on the video line: grp and Rt.
public struct ItemTags: Codable, Sendable, Equatable {
    /// grp: the grouping.
    public let grouping: String?
    /// Rt: the rating, or `Explicit`.
    public let rating: String?

    /// Creates item tags.
    public init(grouping: String? = nil, rating: String? = nil) {
        self.grouping = grouping
        self.rating = rating
    }
}

/// A person in the cast and crew.
public struct Person: Codable, Sendable, Equatable, Hashable {
    /// `cast`, `director`, `codirector`, `producer` or `screenwriter`.
    public let job: String
    /// The name.
    public let name: String
    /// The character played, when given.
    public let character: String?

    /// Creates a person.
    public init(job: String, name: String, character: String?) {
        self.job = job
        self.name = name
        self.character = character
    }

    /// The role shown above the name: the character when given, otherwise the job
    /// (Design.md §5.5.4).
    public var role: String {
        if let character, !character.isEmpty { return character }
        switch job {
        case "cast": return "Cast"
        case "director": return "Director"
        case "codirector": return "Co-director"
        case "producer": return "Producer"
        case "screenwriter": return "Screenwriter"
        default: return job.prefix(1).uppercased() + job.dropFirst()
        }
    }
}

/// A music credit.
public struct Credit: Codable, Sendable, Equatable, Hashable {
    /// The role or instrument, when given.
    public let role: String?
    /// The name.
    public let name: String

    /// Creates a credit.
    public init(role: String?, name: String) {
        self.role = role
        self.name = name
    }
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
    /// Content rating (`PG-13`).
    public let rating: String?
    /// Work (`©wrk`).
    public let work: String?
    /// Movement name (`©mvn`).
    public let movement: String?
    /// Movement number.
    public let movementNumber: Int?
    /// Number of movements.
    public let movementCount: Int?
    /// Show work and movement instead of the title.
    public let showMovement: Bool?
    /// Cast and crew, in the tag's order.
    public let people: [Person]?
    /// Music credits.
    public let credits: [Credit]?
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
    /// The item's own tags (grp, Rt).
    public let tags: ItemTags
    /// Whether to play it in segments (HTTP Live Streaming) instead of from the file: the
    /// server says so for very long and very heavy videos.
    public let hls: Bool
    /// Whether it can be played in segments, should the file not play smoothly.
    public let hlsPossible: Bool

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
        /// Item tags.
        case tags
        /// Segments.
        case hls
        /// Segments possible.
        case hlsPossible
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
        tags = try container.decodeIfPresent(ItemTags.self, forKey: .tags) ?? ItemTags()
        hls = try container.decodeIfPresent(Bool.self, forKey: .hls) ?? false
        hlsPossible = try container.decodeIfPresent(Bool.self, forKey: .hlsPossible) ?? false
    }

    /// The video tracks.
    public var videoTracks: [Track] { tracks.filter { $0.kind == "video" } }
    /// The audio tracks.
    public var audioTracks: [Track] { tracks.filter { $0.kind == "audio" } }
    /// The subtitle tracks.
    public var subtitleTracks: [Track] { tracks.filter { $0.kind == "subtitle" } }
}
