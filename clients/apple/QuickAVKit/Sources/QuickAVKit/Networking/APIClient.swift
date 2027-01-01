import Foundation

/// Supplies what to register when a session is (re)created: who the client is and what it
/// can play. Called again whenever the server forgets the session or the codec list changes.
public protocol SessionProvider: Sendable {
    /// Returns the registration, given the server's current codec list.
    func registration(for codecs: [String]) async -> SessionRequest
    /// The network the device is on now. The server keeps what it learns about playing per
    /// network, so the client registers again when this changes.
    func network() async -> NetworkKind
}

extension SessionProvider {
    /// Not known.
    public func network() async -> NetworkKind { .other }
}

/// Talks to one `quickavd` server.
///
/// Sends the capability session (`X-QuickAV-Session`) and the PIN unlock token
/// (`X-QuickAV-Unlock`) with every request. When the server answers `unknown_session`
/// (it restarted or the session idled out), the client registers again and retries the
/// request once — callers never see that error.
public actor APIClient {
    /// The server's base URL (`http://host:port`).
    public nonisolated let baseURL: URL
    /// The URL session used for all requests.
    private let urlSession: URLSession
    /// What to register.
    private let provider: (any SessionProvider)?
    /// The current session token.
    private var sessionToken: String?
    /// The network the session was registered on.
    private var sessionNetwork: NetworkKind?
    /// The current unlock token.
    private var unlockToken: String?
    /// How long a request may take (the URL session's default is 60 s).
    private let timeout: TimeInterval
    /// Whether every item list leaves out what this client cannot play (Design.md
    /// Q-UX-15: unplayable items are always hidden in the app).
    private let hidesUnplayable: Bool
    /// JSON decoder.
    private let decoder = JSONDecoder()
    /// JSON encoder.
    private let encoder = JSONEncoder()

    /// Creates a client. Without a `provider`, no session is registered and lists carry no
    /// playability. With `hidesUnplayable`, every item list asks for `playable=only`.
    public init(
        baseURL: URL,
        provider: (any SessionProvider)? = nil,
        unlockToken: String? = nil,
        urlSession: URLSession = .shared,
        timeout: TimeInterval = 30,
        hidesUnplayable: Bool = false
    ) {
        self.hidesUnplayable = hidesUnplayable
        self.baseURL = baseURL
        self.provider = provider
        self.unlockToken = unlockToken
        self.urlSession = urlSession
        self.timeout = timeout
    }

    /// The unlock token currently in use (for storing across launches).
    public var currentUnlockToken: String? { unlockToken }

    /// Uses (or forgets) an unlock token.
    public func setUnlockToken(_ token: String?) {
        unlockToken = token
    }

    /// The URL of an item's original file, for `AVPlayer`.
    public nonisolated func streamURL(item: Int) -> URL {
        Endpoint("items", String(item), "stream").url(base: baseURL)
    }

    /// What a background image is looked up for (`GET /items/{id}/background?for=`).
    public enum BackgroundScope: String, Sendable {
        /// The item itself (its own image, then its folder's).
        case item
        /// The show the item belongs to.
        case show
        /// The channel the item belongs to.
        case channel
        /// The album the track belongs to.
        case album
        /// The artist of the track.
        case artist
    }

    /// The URL of the background image behind an item, show, channel, album or artist
    /// (Design.md §3.4); the server answers 404 when there is none.
    public nonisolated func backgroundURL(item: Int, for scope: BackgroundScope = .item) -> URL {
        Endpoint("items", String(item), "background", query: [("for", scope.rawValue)]).url(base: baseURL)
    }

    /// The URL of an item's embedded cover image (`index` for items with several images).
    public nonisolated func artworkURL(item: Int, index: Int = 0) -> URL {
        Endpoint("items", String(item), "artwork", query: index == 0 ? [] : [("index", String(index))]).url(base: baseURL)
    }

    /// An item's file, for playing music or taking pictures from a video.
    public func stream(item: Int) -> MediaStream {
        MediaStream(url: streamURL(item: item), unlockToken: unlockToken)
    }

    /// A video in segments (HTTP Live Streaming), or from the file when those cannot start.
    public func segments(item: Int) -> MediaStream {
        var stream = MediaStream(url: Endpoint("items", String(item), "hls", "main.m3u8").url(base: baseURL), unlockToken: unlockToken)
        stream.file = streamURL(item: item)
        return stream
    }

    /// The best stream for watching a video: in segments where the server says so, or else
    /// the file (going on in segments if that stalls).
    public func video(item: Int) async -> MediaStream {
        if let provider, let sessionNetwork, await provider.network() != sessionNetwork { sessionToken = nil }
        var stream = stream(item: item)
        guard let detail = try? await self.item(item), detail.hls || detail.hlsPossible else { return stream }
        var inSegments = segments(item: item)
        inSegments.chapters = detail.chapters
        if detail.hls { return inSegments }
        stream.segments = inSegments.url
        stream.chapters = detail.chapters
        return stream
    }

    /// `POST /items/{id}/playback`: tells the server how a video played on this device.
    public func report(_ playback: PlaybackReport, item: Int) async throws {
        try await writeIgnoringResult(Endpoint("items", String(item), "playback"), method: "POST", body: playback)
    }

    /// The headers for loading pictures (unlock token).
    public func pictureHeaders() -> [String: String] {
        unlockToken.map { ["X-QuickAV-Unlock": $0] } ?? [:]
    }

    // MARK: Requests

    /// Performs a request, renewing the session once on `unknown_session`.
    private func send(_ endpoint: Endpoint, method: String = "GET", body: Data? = nil) async throws -> Data {
        if sessionToken == nil, provider != nil {
            try await registerSession()
        }
        do {
            return try await perform(endpoint, method: method, body: body)
        } catch APIError.unknownSession where provider != nil {
            try await registerSession()
            return try await perform(endpoint, method: method, body: body)
        }
    }

    /// Performs one HTTP request and maps errors.
    private func perform(_ endpoint: Endpoint, method: String, body: Data?) async throws -> Data {
        var request = URLRequest(url: endpoint.url(base: baseURL))
        request.timeoutInterval = timeout
        request.httpMethod = method
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        if let body {
            request.httpBody = body
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }
        if let sessionToken {
            request.setValue(sessionToken, forHTTPHeaderField: "X-QuickAV-Session")
        }
        if let unlockToken {
            request.setValue(unlockToken, forHTTPHeaderField: "X-QuickAV-Unlock")
        }
        let data: Data
        let response: URLResponse
        do {
            (data, response) = try await urlSession.data(for: request)
        } catch {
            throw APIError.transport(error.localizedDescription)
        }
        guard let http = response as? HTTPURLResponse else {
            throw APIError.invalidResponse("not HTTP")
        }
        guard (200..<300).contains(http.statusCode) else {
            throw APIError.from(status: http.statusCode, body: try? decoder.decode(APIErrorBody.self, from: data))
        }
        return data
    }

    /// Decodes a response.
    private func decode<T: Decodable>(_ type: T.Type, from data: Data) throws -> T {
        do {
            return try decoder.decode(type, from: data)
        } catch {
            throw APIError.invalidResponse(String(describing: error))
        }
    }

    /// GETs and decodes.
    private func get<T: Decodable>(_ endpoint: Endpoint, as type: T.Type = T.self) async throws -> T {
        try decode(type, from: try await send(endpoint))
    }

    /// Sends a JSON body and decodes the answer.
    private func write<Body: Encodable, T: Decodable>(_ endpoint: Endpoint, method: String, body: Body, as type: T.Type = T.self) async throws -> T {
        try decode(type, from: try await send(endpoint, method: method, body: try encoder.encode(body)))
    }

    /// Sends a JSON body and ignores the (empty) answer.
    private func writeIgnoringResult<Body: Encodable>(_ endpoint: Endpoint, method: String, body: Body?) async throws {
        _ = try await send(endpoint, method: method, body: try body.map { try encoder.encode($0) })
    }

    /// Registers a new capability session.
    public func registerSession() async throws {
        guard let provider else { return }
        let codecs = try decode(CodecList.self, from: try await perform(Endpoint("codecs"), method: "GET", body: nil)).codecs
        let registration = await provider.registration(for: codecs)
        let data = try await perform(Endpoint("sessions"), method: "POST", body: try encoder.encode(registration))
        sessionToken = try decode(SessionCreated.self, from: data).session
        sessionNetwork = registration.client.network
    }

    // MARK: Server

    /// `GET /server`.
    public func serverInfo() async throws -> ServerInfo { try await get(Endpoint("server")) }

    /// `GET /codecs`.
    public func codecs() async throws -> [String] { try await get(Endpoint("codecs"), as: CodecList.self).codecs }

    /// `POST /unlock`; on success the token is used from now on and returned for storage.
    public func unlock(pin: String) async throws -> UnlockGranted {
        struct PIN: Encodable { let pin: String }
        let granted: UnlockGranted = try await write(Endpoint("unlock"), method: "POST", body: PIN(pin: pin))
        unlockToken = granted.token
        // The server offers only the codecs of media this client may see, so a session
        // registered while locked may claim too few; the next request registers a new one.
        sessionToken = nil
        return granted
    }

    // MARK: Browsing

    /// Builds the common list query: profile state and playable-only filter.
    private func listQuery(profile: Int?, playableOnly: Bool, extra: [(String, String)] = []) -> [(String, String)] {
        var query = extra
        if let profile { query.append(("profile", String(profile))) }
        if playableOnly || hidesUnplayable { query.append(("playable", "only")) }
        return query
    }

    /// `GET /categories`.
    public func categories() async throws -> [CategoryEntry] { try await get(Endpoint("categories")) }

    /// `GET /categories/{category}/items`, sorted and filtered (filters apply before paging).
    public func items(in category: Category, options: ListOptions = ListOptions(), offset: Int = 0, limit: Int = 100, profile: Int? = nil, playableOnly: Bool = false) async throws -> [Item] {
        let query = options.query + listQuery(profile: profile, playableOnly: playableOnly, extra: [("offset", String(offset)), ("limit", String(limit))])
        return try await get(Endpoint(segments: ["categories", category.rawValue, "items"], query: query))
    }

    /// `GET /categories/{category}/filters`: what a category can be filtered by.
    public func filters(for category: Category) async throws -> FilterChoices {
        try await get(Endpoint("categories", category.rawValue, "filters"))
    }

    /// `GET /shows`, sorted and filtered (a show matches when any episode does).
    public func shows(options: ListOptions = ListOptions(), profile: Int? = nil) async throws -> [Group] {
        try await get(Endpoint(segments: ["shows"], query: options.query + listQuery(profile: profile, playableOnly: false)))
    }

    /// `GET /shows/{show}/seasons`.
    public func seasons(show: String) async throws -> [Group] { try await get(Endpoint("shows", show, "seasons")) }

    /// `GET /shows/{show}/seasons/{season}/episodes`, in episode order unless sorted.
    public func episodes(show: String, season: Int, options: ListOptions = ListOptions(), profile: Int? = nil) async throws -> [Item] {
        try await get(Endpoint(segments: ["shows", show, "seasons", String(season), "episodes"], query: options.query + listQuery(profile: profile, playableOnly: false)))
    }

    /// `GET /shows/{show}/episodes`: every episode of a show across its seasons (regular
    /// seasons first, then specials, each in episode order unless sorted), for the show page.
    public func showEpisodes(show: String, options: ListOptions = ListOptions(), profile: Int? = nil) async throws -> [Item] {
        try await get(Endpoint(segments: ["shows", show, "episodes"], query: options.query + listQuery(profile: profile, playableOnly: false)))
    }

    /// `GET /channels`, sorted and filtered like shows.
    public func channels(options: ListOptions = ListOptions(), profile: Int? = nil) async throws -> [Group] {
        try await get(Endpoint(segments: ["channels"], query: options.query + listQuery(profile: profile, playableOnly: false)))
    }

    /// `GET /channels/{channel}/groupings`.
    public func groupings(channel: String) async throws -> [Group] { try await get(Endpoint("channels", channel, "groupings")) }

    /// `GET /channels/{channel}/episodes`.
    public func channelEpisodes(channel: String, grouping: String? = nil, options: ListOptions = ListOptions(), offset: Int = 0, limit: Int = 100, profile: Int? = nil) async throws -> [Item] {
        var extra = [("offset", String(offset)), ("limit", String(limit))]
        if let grouping { extra.append(("grouping", grouping)) }
        return try await get(Endpoint(segments: ["channels", channel, "episodes"], query: options.query + listQuery(profile: profile, playableOnly: false, extra: extra)))
    }

    /// `GET /albums`.
    public func albums(offset: Int = 0, limit: Int = 1000) async throws -> [Album] {
        try await get(Endpoint(segments: ["albums"], query: [("offset", String(offset)), ("limit", String(limit))]))
    }

    /// `GET /albums/{artist}/{album}/tracks`.
    public func tracks(artist: String, album: String, profile: Int? = nil) async throws -> [Item] {
        try await get(Endpoint(segments: ["albums", artist, album, "tracks"], query: listQuery(profile: profile, playableOnly: false)))
    }

    /// `GET /artists`.
    public func artists() async throws -> [Group] { try await get(Endpoint("artists")) }

    /// `GET /artists/{artist}/videos`.
    public func musicVideos(artist: String) async throws -> [Item] { try await get(Endpoint("artists", artist, "videos")) }

    /// `GET /recent`.
    public func recent(category: Category? = nil, limit: Int = 30, profile: Int? = nil) async throws -> [Item] {
        var extra = [("limit", String(limit))]
        if let category { extra.append(("category", category.rawValue)) }
        return try await get(Endpoint(segments: ["recent"], query: listQuery(profile: profile, playableOnly: false, extra: extra)))
    }

    /// `GET /search`.
    public func search(_ text: String, limit: Int = 100) async throws -> [Item] {
        try await get(Endpoint(segments: ["search"], query: listQuery(profile: nil, playableOnly: false, extra: [("q", text), ("limit", String(limit))])))
    }

    /// `GET /items/{id}`.
    public func item(_ id: Int, profile: Int? = nil) async throws -> ItemDetail {
        try await get(Endpoint(segments: ["items", String(id)], query: listQuery(profile: profile, playableOnly: false)))
    }

    /// `GET /duplicates`.
    public func duplicates() async throws -> [[Item]] { try await get(Endpoint("duplicates")) }

    /// `PUT /items/{id}/hidden`.
    public func setHidden(_ hidden: Bool, item: Int) async throws {
        struct Hidden: Encodable { let hidden: Bool }
        try await writeIgnoringResult(Endpoint("items", String(item), "hidden"), method: "PUT", body: Hidden(hidden: hidden))
    }

    // MARK: Profiles

    /// The JSON body of a profile: name and emoji, either left out when unchanged.
    private struct ProfileBody: Encodable {
        /// The name.
        let name: String?
        /// The emoji.
        let emoji: String?
    }

    /// `GET /profiles`.
    public func profiles() async throws -> [Profile] { try await get(Endpoint("profiles")) }

    /// `POST /profiles`; without an emoji the server picks one at random.
    public func createProfile(named name: String, emoji: String? = nil) async throws -> Profile {
        try await write(Endpoint("profiles"), method: "POST", body: ProfileBody(name: name, emoji: emoji))
    }

    /// `PATCH /profiles/{id}`: changes the name, the emoji or both, all or nothing.
    public func updateProfile(_ id: Int, name: String? = nil, emoji: String? = nil) async throws {
        try await writeIgnoringResult(Endpoint("profiles", String(id)), method: "PATCH", body: ProfileBody(name: name, emoji: emoji))
    }

    /// `PATCH /profiles/{id}` with a new name.
    public func renameProfile(_ id: Int, to name: String) async throws {
        try await updateProfile(id, name: name)
    }

    /// `DELETE /profiles/{id}`.
    public func deleteProfile(_ id: Int) async throws {
        try await writeIgnoringResult(Endpoint("profiles", String(id)), method: "DELETE", body: Optional<ProfileBody>.none)
    }

    /// `GET /profiles/{id}/continue`.
    public func continueWatching(profile: Int, limit: Int = 20) async throws -> [Item] {
        try await get(Endpoint(segments: ["profiles", String(profile), "continue"], query: listQuery(profile: nil, playableOnly: false, extra: [("limit", String(limit))])))
    }

    /// `GET /profiles/{id}/up-next`.
    public func upNext(profile: Int, limit: Int = 20) async throws -> [Item] {
        try await get(Endpoint(segments: ["profiles", String(profile), "up-next"], query: listQuery(profile: profile, playableOnly: false, extra: [("limit", String(limit))])))
    }

    /// `GET /profiles/{id}/favorites`.
    public func favorites(profile: Int) async throws -> [Item] {
        try await get(Endpoint(segments: ["profiles", String(profile), "favorites"], query: listQuery(profile: nil, playableOnly: false)))
    }

    /// `GET /profiles/{id}/items/{item}/state`.
    public func state(profile: Int, item: Int) async throws -> ItemState {
        try await get(Endpoint("profiles", String(profile), "items", String(item), "state"))
    }

    /// `PUT /profiles/{id}/items/{item}/state`.
    @discardableResult
    public func updateState(profile: Int, item: Int, change: StateChange) async throws -> ItemState {
        try await write(Endpoint("profiles", String(profile), "items", String(item), "state"), method: "PUT", body: change)
    }

    /// The body of `POST /profiles/{id}/state`.
    private struct WatchedBody: Encodable {
        /// The item IDs.
        let items: [Int]
        /// Watched or unwatched.
        let watched: Bool
    }

    /// The answer of `POST /profiles/{id}/state`.
    private struct Marked: Decodable {
        /// How many items were marked.
        let marked: Int
    }

    /// `POST /profiles/{id}/state`: marks many items watched or unwatched at once (the
    /// watched toggle of show, season and channel pages). Returns how many were marked;
    /// unknown items are skipped.
    @discardableResult
    public func markWatched(profile: Int, items: [Int], watched: Bool) async throws -> Int {
        let answer: Marked = try await write(Endpoint("profiles", String(profile), "state"), method: "POST", body: WatchedBody(items: items, watched: watched))
        return answer.marked
    }
}
