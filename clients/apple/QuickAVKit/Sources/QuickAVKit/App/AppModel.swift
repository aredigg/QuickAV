import Foundation
import Observation

/// The app's state: which server and profile are in use, the home rows, and live updates
/// from the server's event feed.
///
/// Shared by every platform's UI; views read its properties and call its actions. Lives in
/// QuickAVKit so it is covered by `swift test` like the rest of the client logic.
@MainActor
@Observable
public final class AppModel {
    /// Where the app is in its connection flow.
    public enum Phase: Equatable, Sendable {
        /// No server chosen yet: show discovery and manual entry.
        case choosingServer
        /// Connecting to a server.
        case connecting
        /// Connected; a profile must be chosen.
        case choosingProfile
        /// Connected with a profile: the library can be browsed.
        case ready
        /// Connecting failed, with a message for the user.
        case failed(String)
    }

    /// The current phase.
    public private(set) var phase: Phase = .choosingServer
    /// Bonjour discovery of servers.
    public let discovery = ServerDiscovery()
    /// The connected (or last) server.
    public private(set) var server: SavedServer?
    /// The connected server's information.
    public private(set) var info: ServerInfo?
    /// The API client of the connected server.
    public private(set) var client: APIClient?
    /// The server's profiles.
    public private(set) var profiles: [Profile] = []
    /// The chosen profile.
    public private(set) var profile: Profile?
    /// The categories with counts.
    public private(set) var categories: [CategoryEntry] = []
    /// Started, unfinished items of the profile.
    public private(set) var continueWatching: [Item] = []
    /// Next episodes of shows and channels being watched.
    public private(set) var upNext: [Item] = []
    /// Recently added items.
    public private(set) var recent: [Item] = []
    /// Grows whenever the library changes; views reload with `.task(id: libraryVersion)`.
    public private(set) var libraryVersion = 0
    /// A `quickav://` link (from the Top Shelf) waiting to be shown by the library.
    public var pendingLink: DeepLink?
    /// Whether this client has unlocked PIN-protected media.
    public var isUnlocked: Bool { info?.pinRequired == false || unlocked }

    /// Hide items this device cannot play (remembered on the device).
    public var playableOnly: Bool {
        didSet { defaults.set(playableOnly, forKey: Self.playableOnlyKey) }
    }

    /// Whether the unlock token is currently accepted.
    @ObservationIgnored private var unlocked = false
    /// Remembered servers.
    @ObservationIgnored private let store: ServerStore
    /// Unlock tokens.
    @ObservationIgnored private let keychain: KeychainStore
    /// Who this client is (for session registration).
    @ObservationIgnored private let clientInfo: ClientInfo
    /// The URL session (stubbed in tests).
    @ObservationIgnored private let urlSession: URLSession
    /// The session provider (probing AVFoundation by default).
    @ObservationIgnored private let provider: any SessionProvider
    /// The defaults holding device preferences.
    @ObservationIgnored private let defaults: UserDefaults
    /// The task following the event feed.
    @ObservationIgnored private var eventTask: Task<Void, Never>?
    /// Finds a server's current address by its ID (Bonjour by default; tests inject one).
    @ObservationIgnored private let locator: (@MainActor (String) async -> URL?)?
    /// The last library update ID seen on the event feed, to resume from after `suspend()`.
    @ObservationIgnored private var eventCursor: Int?
    /// Whether the event feed has said `hello` since connecting (later ones are reconnects).
    @ObservationIgnored private var greeted = false
    /// The key of the playable-only preference.
    private static let playableOnlyKey = "quickav.playableOnly"

    /// Creates the model. Tests inject stores, a stub URL session and a fixed provider.
    public init(
        clientInfo: ClientInfo,
        store: ServerStore = ServerStore(),
        keychain: KeychainStore = KeychainStore(),
        provider: (any SessionProvider)? = nil,
        defaults: UserDefaults = .standard,
        urlSession: URLSession = .shared,
        locator: (@MainActor (String) async -> URL?)? = nil
    ) {
        self.locator = locator
        self.clientInfo = clientInfo
        self.store = store
        self.keychain = keychain
        self.provider = provider ?? ProbingSessionProvider(client: clientInfo)
        self.defaults = defaults
        self.urlSession = urlSession
        self.playableOnly = defaults.bool(forKey: Self.playableOnlyKey)
    }

    /// Reconnects to the last server, or starts discovery.
    ///
    /// When the saved address does not answer, the server may have a new address (DHCP):
    /// the same server is looked for by its ID with Bonjour, and when found the app connects
    /// there, keeping the chosen profile. Otherwise the server picker shows why.
    public func start() async {
        if let saved = store.current {
            await connect(to: saved.url, profileID: saved.profileID)
            guard case .failed = phase else { return }
            if let moved = await locate(serverID: saved.id), moved != saved.url {
                await connect(to: moved, profileID: saved.profileID)
            }
            if case .failed = phase { discovery.start() }
        } else {
            phase = .choosingServer
            discovery.start()
        }
    }

    /// Connects straight to `address` and uses (or creates) the profile `profileName`.
    ///
    /// For UI tests and screenshots, driven by the `-QuickAVServer` and `-QuickAVProfile`
    /// launch arguments.
    public func startAutomatically(address: String, profileName: String?) async {
        await connect(address: address)
        guard phase == .choosingProfile, let profileName else { return }
        if let existing = profiles.first(where: { $0.name.caseInsensitiveCompare(profileName) == .orderedSame }) {
            await choose(existing)
        } else {
            try? await createProfile(named: profileName)
        }
    }

    /// Connects to a discovered server.
    public func connect(to discovered: DiscoveredServer) async {
        phase = .connecting
        do {
            let url = try await ServerDiscovery.resolve(discovered)
            await connect(to: url, profileID: nil)
        } catch {
            phase = .failed("\(discovered.name) could not be reached.")
        }
    }

    /// Connects to a server address typed by the user (`host`, `host:port` or a URL).
    public func connect(address: String) async {
        guard let url = Self.url(from: address) else {
            phase = .failed("“\(address)” is not a server address.")
            return
        }
        await connect(to: url, profileID: nil)
    }

    /// Looks for a server by ID on the local network for up to five seconds and returns its
    /// current address.
    private func locate(serverID: String) async -> URL? {
        if let locator { return await locator(serverID) }
        discovery.start()
        for _ in 0..<20 {
            if let found = discovery.servers.first(where: { $0.id == serverID }) {
                return try? await ServerDiscovery.resolve(found)
            }
            try? await Task.sleep(for: .milliseconds(250))
        }
        return nil
    }

    /// Turns user input into a base URL, adding `http://` and the default port 9393.
    nonisolated public static func url(from address: String) -> URL? {
        let trimmed = address.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, !trimmed.contains(" ") else { return nil }
        let withScheme = trimmed.contains("://") ? trimmed : "http://\(trimmed)"
        guard var components = URLComponents(string: withScheme), components.host?.isEmpty == false else { return nil }
        if components.port == nil { components.port = 9393 }
        components.path = ""
        return components.url
    }

    /// Connects to a base URL and restores the profile chosen on this device.
    public func connect(to url: URL, profileID: Int?) async {
        phase = .connecting
        eventTask?.cancel()
        eventCursor = nil
        greeted = false
        discovery.stop()
        // A short timeout for the first contact: a saved address may be gone.
        let probe = APIClient(baseURL: url, urlSession: urlSession, timeout: 5)
        do {
            let info = try await probe.serverInfo()
            let token = keychain.value(for: info.id)
            let client = APIClient(baseURL: url, provider: provider, unlockToken: token, urlSession: urlSession)
            let confirmed = try await client.serverInfo()
            self.info = confirmed
            self.unlocked = confirmed.unlocked
            if token != nil, !confirmed.unlocked {
                keychain.remove(info.id)
                await client.setUnlockToken(nil)
            }
            self.client = client
            let saved = SavedServer(id: info.id, name: info.name, url: url, profileID: profileID)
            server = saved
            store.save(saved)
            profiles = try await client.profiles()
            profile = profiles.first { $0.id == profileID }
            phase = profile == nil ? .choosingProfile : .ready
            followEvents(url: url)
            if phase == .ready { await refreshHome() }
        } catch {
            phase = .failed("Cannot connect to \(url.host() ?? url.absoluteString): \(error.localizedDescription)")
        }
    }

    /// Forgets the current server and goes back to choosing one.
    public func forgetServer() {
        if let server { store.remove(server.id) }
        eventTask?.cancel()
        client = nil
        info = nil
        server = nil
        profile = nil
        profiles = []
        categories = []
        continueWatching = []
        upNext = []
        recent = []
        phase = .choosingServer
        discovery.start()
    }

    /// Handles a `quickav://` link: keeps it in `pendingLink` unless it is malformed or
    /// meant for another server. The library opens it once it is showing, so links that
    /// launch the app wait for the connection.
    public func open(_ url: URL) {
        guard let link = DeepLink(url: url) else { return }
        if let target = link.server, let current = server?.id ?? store.current?.id, target != current { return }
        pendingLink = link
    }

    /// Chooses a profile and remembers it on this device.
    public func choose(_ profile: Profile) async {
        self.profile = profile
        if var server {
            server.profileID = profile.id
            self.server = server
            store.save(server)
        }
        phase = .ready
        await refreshHome()
    }

    /// Stops following the server's events while the app is in the background or the
    /// device sleeps (the connection would be cut anyway); `resume()` picks up from here.
    public func suspend() {
        eventTask?.cancel()
        eventTask = nil
    }

    /// Brings the app up to date after `suspend()` (or a long sleep): checks the PIN unlock
    /// (a restarted server forgets it, and it expires after 24 hours), reloads profiles and
    /// the home rows, tells open screens to reload, and follows the events again from where
    /// they stopped. The capability session is renewed on demand by `APIClient`. When the
    /// server cannot be reached, the event stream keeps retrying in the background.
    public func resume() async {
        guard let client, let server, phase == .ready || phase == .choosingProfile else { return }
        if let current = try? await client.serverInfo() {
            info = current
            if !current.unlocked, await client.currentUnlockToken != nil {
                keychain.remove(current.id)
                await client.setUnlockToken(nil)
            }
            unlocked = current.unlocked
        }
        await handle(.profiles)
        if eventTask == nil {
            greeted = false  // This refresh covers the new connection's `hello`.
            followEvents(url: server.url)
        }
        libraryVersion += 1
        await refreshHome()
    }

    /// Goes back to the profile picker.
    public func switchProfile() {
        phase = .choosingProfile
    }

    /// Creates a profile and chooses it.
    public func createProfile(named name: String) async throws {
        guard let client else { return }
        let created = try await client.createProfile(named: name)
        profiles = try await client.profiles()
        await choose(created)
    }

    /// Unlocks PIN-protected media for 24 hours and remembers the token for this server.
    public func unlock(pin: String) async throws {
        guard let client, let info else { return }
        let granted = try await client.unlock(pin: pin)
        keychain.set(granted.token, for: info.id)
        unlocked = true
        libraryVersion += 1
        await refreshHome()
    }

    /// Reloads categories and the home rows.
    public func refreshHome() async {
        guard let client else { return }
        categories = (try? await client.categories()) ?? categories
        recent = (try? await client.recent(limit: 30, profile: profile?.id)) ?? []
        if let profile {
            continueWatching = (try? await client.continueWatching(profile: profile.id)) ?? []
            upNext = (try? await client.upNext(profile: profile.id)) ?? []
        }
    }

    /// Records playback progress for the current profile.
    public func savePosition(_ seconds: Double, item: Int) async {
        guard let client, let profile else { return }
        _ = try? await client.updateState(profile: profile.id, item: item, change: StateChange(positionSeconds: seconds))
    }

    /// Sets the watched or favourite flag of an item for the current profile.
    public func update(item: Int, watched: Bool? = nil, favorite: Bool? = nil) async {
        guard let client, let profile else { return }
        _ = try? await client.updateState(profile: profile.id, item: item, change: StateChange(watched: watched, favorite: favorite))
        await refreshHome()
    }

    /// Follows the server's event feed, reloading what changed.
    private func followEvents(url: URL) {
        let stream = EventStream(baseURL: url, resumeAfter: eventCursor, urlSession: urlSession)
        eventTask = Task { [weak self] in
            for await event in stream {
                guard let self, !Task.isCancelled else { return }
                await self.handle(event)
            }
        }
    }

    /// Reacts to one server event.
    func handle(_ event: ServerEvent) async {
        switch event {
        case .hello(let updateId):
            eventCursor = eventCursor ?? updateId
            // A reconnect: item changes are replayed, but profile state is not.
            if greeted {
                libraryVersion += 1
                await refreshHome()
            }
            greeted = true
        case .item(let sequence, _, _):
            eventCursor = sequence
            libraryVersion += 1
            await refreshHome()
        case .reset(let updateId):
            eventCursor = updateId
            libraryVersion += 1
            await refreshHome()
        case .codecs:
            try? await client?.registerSession()
            libraryVersion += 1
        case .profiles:
            profiles = (try? await client?.profiles()) ?? profiles
            if let current = profile, !profiles.contains(where: { $0.id == current.id }) {
                profile = nil
                phase = .choosingProfile
            }
        case .state(let profileID, _):
            if profileID == profile?.id { await refreshHome() }
        }
    }
}
