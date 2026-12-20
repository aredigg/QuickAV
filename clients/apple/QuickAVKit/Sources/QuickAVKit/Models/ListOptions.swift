import Foundation

/// How a list is sorted and filtered (Design.md §5.4.1, Q-UX-28; server Q-API-8). The
/// choices are kept per category on the device (``ListOptionsStore``).
public struct ListOptions: Codable, Sendable, Equatable, Hashable {
    /// The order of a list.
    public enum Sort: String, Codable, Sendable, CaseIterable {
        /// The list's own order: title for grids, episode order for episodes.
        case natural
        /// By title.
        case title
        /// By release date.
        case date
    }

    /// The order.
    public var sort: Sort
    /// Reverse the order.
    public var reverse: Bool
    /// Only this genre.
    public var genre: String?
    /// Only 4K and larger.
    public var uhd: Bool
    /// Only HDR (Dolby Vision included).
    public var hdr: Bool
    /// Only items crediting this person.
    public var person: String?
    /// Only this decade (its first year).
    public var decade: Int?
    /// Only items the profile has not watched.
    public var unwatched: Bool
    /// Only the profile's favourites.
    public var favorites: Bool

    /// Creates options; the defaults list everything in the list's own order.
    public init(sort: Sort = .natural, reverse: Bool = false, genre: String? = nil, uhd: Bool = false, hdr: Bool = false, person: String? = nil, decade: Int? = nil, unwatched: Bool = false, favorites: Bool = false) {
        self.sort = sort
        self.reverse = reverse
        self.genre = genre
        self.uhd = uhd
        self.hdr = hdr
        self.person = person
        self.decade = decade
        self.unwatched = unwatched
        self.favorites = favorites
    }

    /// Whether any filter is on (the sort button is shown filled).
    public var isFiltering: Bool {
        genre != nil || uhd || hdr || person != nil || decade != nil || unwatched || favorites
    }

    /// The query parameters; the unwatched and favourites filters need `profile` as well.
    public var query: [(String, String)] {
        var query: [(String, String)] = []
        if sort != .natural { query.append(("sort", sort.rawValue)) }
        if reverse { query.append(("reverse", "1")) }
        if let genre { query.append(("genre", genre)) }
        if uhd { query.append(("uhd", "1")) }
        if hdr { query.append(("hdr", "1")) }
        if let person { query.append(("person", person)) }
        if let decade { query.append(("decade", String(decade))) }
        if unwatched { query.append(("unwatched", "1")) }
        if favorites { query.append(("favorites", "1")) }
        return query
    }
}

/// A list whose sort and filter choices are kept: a category's grid, or the episode lists
/// (every season shares one set of choices; every channel's "All episodes" another).
public enum ListKind: Sendable, Hashable {
    /// A category's grid (Movies, Shows, Channels, Standalone).
    case category(Category)
    /// A season's episodes.
    case seasonEpisodes
    /// A channel's "All episodes".
    case channelEpisodes

    /// The part of the defaults key.
    var key: String {
        switch self {
        case .category(let category): category.rawValue
        case .seasonEpisodes: "seasonEpisodes"
        case .channelEpisodes: "channelEpisodes"
        }
    }
}

/// Keeps each list's sort and filter choices in `UserDefaults`.
public struct ListOptionsStore: Sendable {
    /// The defaults suite name (`nil`: standard defaults).
    private let suite: String?

    /// Creates a store; tests pass their own suite name.
    public init(suite: String? = nil) {
        self.suite = suite
    }

    /// The defaults.
    private var defaults: UserDefaults { suite.flatMap(UserDefaults.init(suiteName:)) ?? .standard }

    /// The key of a list's choices.
    private static func key(_ list: ListKind) -> String { "quickav.listOptions.\(list.key)" }

    /// The saved choices of a list (the defaults when none are saved).
    public func options(for list: ListKind) -> ListOptions {
        guard let data = defaults.data(forKey: Self.key(list)),
              let options = try? JSONDecoder().decode(ListOptions.self, from: data) else { return ListOptions() }
        return options
    }

    /// Saves a list's choices.
    public func save(_ options: ListOptions, for list: ListKind) {
        guard let data = try? JSONEncoder().encode(options) else { return }
        defaults.set(data, forKey: Self.key(list))
    }

    /// The saved choices of a category's grid.
    public func options(for category: Category) -> ListOptions { options(for: .category(category)) }

    /// Saves a category grid's choices.
    public func save(_ options: ListOptions, for category: Category) { save(options, for: .category(category)) }
}
