import Foundation
import OSLog

/// The content of the tvOS Top Shelf: Continue Watching and Up Next of the profile last used
/// in the app, on the server last used.
///
/// Used by the Top Shelf extension, which shares the app's `ServerStore` through the App
/// Group. The Top Shelf is visible to everyone in the room, so the feed never sends the
/// app's PIN unlock token: the server leaves locked media out, whether or not the app is
/// unlocked. No capability session is registered either (the extension should stay light),
/// so playability is not checked; items in these rows have normally been played already.
public struct TopShelfFeed: Sendable {
    /// One tile.
    public struct Entry: Sendable, Equatable {
        /// The item ID.
        public var id: Int
        /// The tile title (episodes include the show name).
        public var title: String
        /// How far the profile has watched (0...1), if started.
        public var progress: Double?
        /// The cover image.
        public var imageURL: URL
        /// Opens the item's details.
        public var displayURL: URL
        /// Starts playback.
        public var playURL: URL
    }

    /// A row of tiles.
    public struct Section: Sendable, Equatable {
        /// The row title.
        public var title: String
        /// The tiles.
        public var entries: [Entry]
    }

    /// Where the last server and profile are remembered.
    private let store: ServerStore
    /// The URL session.
    private let urlSession: URLSession
    /// The most tiles per row.
    private let limit: Int
    /// Why the shelf is empty, for `log stream --predicate 'category == "TopShelf"'`.
    private static let log = Logger(subsystem: "com.jackalworks.quickav", category: "TopShelf")

    /// Creates a feed reading `store`.
    public init(store: ServerStore, urlSession: URLSession = .shared, limit: Int = 10) {
        self.store = store
        self.urlSession = urlSession
        self.limit = limit
    }

    /// Loads the rows; empty when there is no server or profile, or the server is offline.
    public func load() async -> [Section] {
        guard let server = store.current, let profile = server.profileID else {
            Self.log.info("no server or profile chosen in the app")
            return []
        }
        let client = APIClient(baseURL: server.url, urlSession: urlSession)
        let watching: [Item]
        do {
            watching = try await client.continueWatching(profile: profile, limit: limit)
        } catch {
            Self.log.error("\(server.url.absoluteString, privacy: .public) unreachable: \(error.localizedDescription, privacy: .public)")
            return []
        }
        let next = (try? await client.upNext(profile: profile, limit: limit)) ?? []
        let seen = Set(watching.map(\.id))

        var sections: [Section] = []
        for (title, items) in [("Continue Watching", watching), ("Up Next", next.filter { !seen.contains($0.id) })] where !items.isEmpty {
            sections.append(Section(title: title, entries: items.map { entry(for: $0, client: client, server: server.id) }))
        }
        return sections
    }

    /// The tile of one item.
    private func entry(for item: Item, client: APIClient, server: String) -> Entry {
        Entry(
            id: item.id,
            title: item.show.map { "\($0): \(item.title)" } ?? item.title,
            progress: progress(of: item),
            imageURL: client.artworkURL(item: item.id),
            displayURL: DeepLink(item: item.id, server: server, play: false).url,
            playURL: DeepLink(item: item.id, server: server, play: true).url
        )
    }

    /// The watched share of an item, when started and its duration is known.
    private func progress(of item: Item) -> Double? {
        guard let position = item.state?.positionSeconds, position > 0,
              let duration = item.durationSeconds, duration > 0 else { return nil }
        return Swift.min(position / duration, 1)
    }
}
