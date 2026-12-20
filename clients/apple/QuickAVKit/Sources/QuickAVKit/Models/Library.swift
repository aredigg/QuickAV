import Foundation

/// The five library categories.
public enum Category: String, Codable, Sendable, CaseIterable, Identifiable {
    /// Movies.
    case movies
    /// TV shows with seasons.
    case shows
    /// ViDL downloads (YouTube channels).
    case channels
    /// Home videos and other untagged video.
    case standalone
    /// Music and music videos.
    case music

    /// The identifier used in paths; also `Identifiable` conformance.
    public var id: String { rawValue }
}

/// A category with its item count (`GET /api/v1/categories`).
public struct CategoryEntry: Codable, Sendable, Equatable, Identifiable {
    /// The category identifier as sent by the server.
    public let id: String
    /// The display name.
    public let title: String
    /// Number of visible items.
    public let count: Int

    /// The category, when the identifier is known to this client.
    public var category: Category? { Category(rawValue: id) }
}

/// A profile's state for an item.
public struct ItemState: Codable, Sendable, Equatable {
    /// Resume position in seconds.
    public var positionSeconds: Double
    /// Watched to the end.
    public var watched: Bool
    /// Favourite.
    public var favorite: Bool
    /// Last change, seconds since 1970 (0: never).
    public var updatedAt: Int
}

/// A change to an item's state; `nil` fields stay unchanged.
public struct StateChange: Codable, Sendable, Equatable {
    /// New resume position in seconds.
    public var positionSeconds: Double?
    /// New watched flag.
    public var watched: Bool?
    /// New favourite flag.
    public var favorite: Bool?

    /// Creates a change.
    public init(positionSeconds: Double? = nil, watched: Bool? = nil, favorite: Bool? = nil) {
        self.positionSeconds = positionSeconds
        self.watched = watched
        self.favorite = favorite
    }
}

/// A media item in a list.
public struct Item: Codable, Sendable, Equatable, Identifiable, Hashable {
    /// The stable item ID.
    public let id: Int
    /// The category identifier.
    public let category: String
    /// Display title.
    public let title: String
    /// Release year.
    public let year: Int?
    /// Duration in seconds.
    public let durationSeconds: Double?
    /// Show or channel name.
    public let show: String?
    /// Season number.
    public let season: Int?
    /// Episode number.
    public let episode: Int?
    /// Grouping (channels).
    public let grouping: String?
    /// Track artist.
    public let artist: String?
    /// Album artist.
    public let albumArtist: String?
    /// Album.
    public let album: String?
    /// Disc number.
    public let disc: Int?
    /// Track number.
    public let track: Int?
    /// When added, seconds since 1970.
    public let addedAt: Int
    /// Hidden as a duplicate (only in the duplicates list).
    public let hidden: Bool?
    /// The genre, when tagged.
    public let genre: String?
    /// Whether the item is tagged explicit (absent when not).
    public let explicit: Bool?
    /// The work (`©wrk`), when tagged.
    public let work: String?
    /// The movement name (`©mvn`), when tagged.
    public let movement: String?
    /// The movement number (`©mvi`), when tagged.
    public let movementNumber: Int?
    /// The number of movements (`©mvc`), when tagged.
    public let movementCount: Int?
    /// Show the work and movement instead of the title (`shwm`; absent when not).
    public let showMovement: Bool?
    /// The composer (`©wrt`), when tagged.
    public let composer: String?
    /// Whether this client can play it (with a session).
    public let playable: Bool?
    /// The requested profile's state.
    public let state: ItemState?

    /// Whether the item is tagged explicit.
    public var isExplicit: Bool { explicit == true }

    /// Compares by ID and title only (for `Hashable` in navigation).
    public func hash(into hasher: inout Hasher) {
        hasher.combine(id)
    }
}

/// A browsable group: show, season, channel, grouping or artist.
public struct Group: Codable, Sendable, Equatable, Identifiable, Hashable {
    /// The key used in follow-up paths.
    public let key: String
    /// Display title.
    public let title: String
    /// Number of items.
    public let count: Int
    /// Newest year.
    public let year: Int?
    /// An item whose artwork represents the group.
    public let representative: Int
    /// The genre (shows and channels), when tagged.
    public let genre: String?

    /// `Identifiable` conformance: the key.
    public var id: String { key }
}

/// An album.
public struct Album: Codable, Sendable, Equatable, Identifiable, Hashable {
    /// Album artist.
    public let artist: String
    /// Album title.
    public let title: String
    /// Number of tracks.
    public let tracks: Int
    /// Newest year.
    public let year: Int?
    /// A track whose artwork represents the album.
    public let representative: Int
    /// Whether any track is explicit (the server leaves it out when none is).
    public let explicit: Bool
    /// The total length in seconds.
    public let durationSeconds: Double?
    /// Genre.
    public let genre: String?

    /// `Identifiable` conformance: artist and title.
    public var id: String { "\(artist)\u{1F}\(title)" }

    /// The JSON keys.
    private enum CodingKeys: String, CodingKey {
        /// Album artist.
        case artist
        /// Album title.
        case title
        /// Number of tracks.
        case tracks
        /// Newest year.
        case year
        /// Representative track.
        case representative
        /// Explicit.
        case explicit
        /// Total length.
        case durationSeconds
        /// Genre.
        case genre
    }

    /// Decodes an album; a missing `explicit` means not explicit.
    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        artist = try container.decode(String.self, forKey: .artist)
        title = try container.decode(String.self, forKey: .title)
        tracks = try container.decode(Int.self, forKey: .tracks)
        year = try container.decodeIfPresent(Int.self, forKey: .year)
        representative = try container.decode(Int.self, forKey: .representative)
        explicit = try container.decodeIfPresent(Bool.self, forKey: .explicit) ?? false
        durationSeconds = try container.decodeIfPresent(Double.self, forKey: .durationSeconds)
        genre = try container.decodeIfPresent(String.self, forKey: .genre)
    }
}

/// What a category can be filtered by (`GET /categories/{id}/filters`).
public struct FilterChoices: Codable, Sendable, Equatable {
    /// The genres, alphabetically.
    public let genres: [String]
    /// The decades by their first year, oldest first.
    public let decades: [Int]
    /// The people credited, alphabetically.
    public let people: [String]
    /// Whether any item is 4K or larger.
    public let uhd: Bool
    /// Whether any item is HDR.
    public let hdr: Bool
}

/// A profile.
public struct Profile: Codable, Sendable, Equatable, Identifiable, Hashable {
    /// The profile ID.
    public let id: Int
    /// The name.
    public let name: String
    /// The profile's emoji (`nil` from servers before it existed).
    public let emoji: String?
    /// Creation time, seconds since 1970.
    public let createdAt: Int
}
