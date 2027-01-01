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
        /// No server chosen yet: show the servers found by discovery.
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
    /// Grows whenever the library changes; views reload with `.task(id: libraryVersion)`.
    public private(set) var libraryVersion = 0
    /// Grows whenever the current profile's state changes on the server (from this device
    /// or another); open pages showing state reload with it. Lists do not, so they keep
    /// their place.
    public private(set) var stateVersion = 0
    /// A `quickav://` link (from the Top Shelf) waiting to be shown by the library.
    public var pendingLink: DeepLink?
    /// The item to resume when nothing plays: the most recent in Continue Watching
    /// (the "Last" of the bar and the Home tile, Design.md §5.1, §5.3).
    public var lastItem: Item? { continueWatching.first }
    /// Whether this client has unlocked PIN-protected media.
    public var isUnlocked: Bool { info?.pinRequired == false || unlocked }
    /// The item whose video plays on this device. Its position, saved every 10 seconds,
    /// comes back as state events; while it plays they reload nothing (its final save, when
    /// it stops, does).
    @ObservationIgnored public var playingItem: Int?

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
    /// How long library events are gathered before the one reload they cause.
    @ObservationIgnored private let reloadDelay: Duration
    /// The reload waiting for library events to gather.
    @ObservationIgnored private var pendingReload: Task<Void, Never>?

    /// Creates the model. Tests inject stores, a stub URL session, a fixed provider and a
    /// shorter reload delay.
    public init(
        clientInfo: ClientInfo,
        store: ServerStore = ServerStore(),
        keychain: KeychainStore = KeychainStore(),
        provider: (any SessionProvider)? = nil,
        defaults: UserDefaults = .standard,
        urlSession: URLSession = .shared,
        locator: (@MainActor (String) async -> URL?)? = nil,
        reloadDelay: Duration = .seconds(1)
    ) {
        self.reloadDelay = reloadDelay
        self.locator = locator
        self.clientInfo = clientInfo
        self.store = store
        self.keychain = keychain
        self.provider = provider ?? ProbingSessionProvider(client: clientInfo)
        self.defaults = defaults
        self.urlSession = urlSession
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
        guard phase == .choosingProfile || phase == .ready, let profileName,
              profile?.name.caseInsensitiveCompare(profileName) != .orderedSame else { return }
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
        discovery.stop()
        // A short timeout for the first contact: a saved address may be gone.
        let probe = APIClient(baseURL: url, urlSession: urlSession, timeout: 5)
        do {
            let info = try await probe.serverInfo()
            let token = keychain.value(for: info.id)
            // What this device cannot play is always hidden (Design.md Q-UX-15).
            let client = APIClient(baseURL: url, provider: provider, unlockToken: token, urlSession: urlSession, hidesUnplayable: true)
            let confirmed = try await client.serverInfo()
            self.info = confirmed
            self.unlocked = confirmed.unlocked
            if token != nil, !confirmed.unlocked {
                keychain.remove(info.id)
                await client.setUnlockToken(nil)
            }
            self.client = client
            // A server used before on this device brings back the profile chosen on it.
            let profileID = profileID ?? store.servers.first { $0.id == info.id }?.profileID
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
            followEvents(url: server.url)
        }
        libraryVersion += 1
        await refreshHome()
    }

    /// Goes back to the profile picker.
    public func switchProfile() {
        phase = .choosingProfile
    }

    /// Creates a profile and chooses it. Without an emoji the server picks one at random.
    public func createProfile(named name: String, emoji: String? = nil) async throws {
        guard let client else { return }
        let created = try await client.createProfile(named: name, emoji: emoji)
        profiles = try await client.profiles()
        await choose(created)
    }

    /// Renames a profile (Design.md §4.2).
    public func renameProfile(_ profile: Profile, to name: String) async throws {
        guard let client else { return }
        try await client.updateProfile(profile.id, name: name)
        await reloadProfiles()
    }

    /// Gives a profile another emoji (Design.md §4.2).
    public func setEmoji(_ emoji: String, for profile: Profile) async throws {
        guard let client else { return }
        try await client.updateProfile(profile.id, emoji: emoji)
        await reloadProfiles()
    }

    /// Deletes a profile and its state on the server, without asking (Q-UX-23). When it is
    /// the current one, this device forgets it and the profile screen shows.
    public func deleteProfile(_ profile: Profile) async throws {
        guard let client else { return }
        try await client.deleteProfile(profile.id)
        await reloadProfiles()
    }

    /// Fetches the profiles again and keeps the current one up to date: renamed, or gone
    /// (back to choosing a profile, forgotten on this device).
    private func reloadProfiles() async {
        profiles = (try? await client?.profiles()) ?? profiles
        guard let current = profile else { return }
        if let updated = profiles.first(where: { $0.id == current.id }) {
            profile = updated
        } else {
            profile = nil
            if var server {
                server.profileID = nil
                self.server = server
                store.save(server)
            }
            phase = .choosingProfile
        }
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

    /// Reloads the categories and the profile's rows (Continue Watching for Last, both rows
    /// for the Apple TV Top Shelf), all at once. Values that did not change are left alone,
    /// so the views showing them are not updated for nothing.
    public func refreshHome() async {
        guard let client else { return }
        async let loadedCategories = client.categories()
        if let profile {
            async let continuing = client.continueWatching(profile: profile.id)
            async let next = client.upNext(profile: profile.id)
            setIfChanged(\.continueWatching, (try? await continuing) ?? [])
            setIfChanged(\.upNext, (try? await next) ?? [])
        }
        if let loaded = try? await loadedCategories { setIfChanged(\.categories, loaded) }
    }

    /// Sets an observed property only when the value differs: every assignment updates the
    /// views that read it.
    private func setIfChanged<Value: Equatable>(_ property: ReferenceWritableKeyPath<AppModel, Value>, _ value: Value) {
        if self[keyPath: property] != value { self[keyPath: property] = value }
    }

    /// Reloads the library once for a burst of library events (a scan sends one per file):
    /// the first event schedules the reload after `reloadDelay`, and it covers the events
    /// that come meanwhile.
    private func reloadLibrarySoon() {
        guard pendingReload == nil else { return }
        pendingReload = Task { [weak self, reloadDelay] in
            try? await Task.sleep(for: reloadDelay)
            guard let self else { return }
            self.pendingReload = nil
            self.libraryVersion += 1
            await self.refreshHome()
        }
    }

    /// Waits for a reload of gathered library events to finish (tests).
    public func settle() async {
        await pendingReload?.value
    }

    /// Records playback progress for the current profile.
    public func savePosition(_ seconds: Double, item: Int) async {
        guard let client, let profile else { return }
        _ = try? await client.updateState(profile: profile.id, item: item, change: StateChange(positionSeconds: seconds))
    }

    /// Tells the server how a video played on this device.
    public func report(_ playback: PlaybackReport, item: Int) async {
        try? await client?.report(playback, item: item)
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
            // Every connection reloads: on a reconnect profile state is not replayed, and on
            // the first one, items added between loading and connecting sent no events (a
            // server still scanning when the app starts).
            reloadLibrarySoon()
        case .item(let sequence, _, _):
            eventCursor = sequence
            reloadLibrarySoon()
        case .reset(let updateId):
            eventCursor = updateId
            reloadLibrarySoon()
        case .codecs:
            try? await client?.registerSession()
            reloadLibrarySoon()
        case .profiles:
            await reloadProfiles()
        case .state(let profileID, let item):
            // This device's own saves of the video it plays change nothing worth reloading.
            if profileID == profile?.id, item == nil || item != playingItem {
                stateVersion += 1
                await refreshHome()
            }
        }
    }
}
