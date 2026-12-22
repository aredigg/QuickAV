import Foundation
import Testing
@testable import QuickAVKit

/// Address parsing for manual server entry.
struct AddressTests {
    /// Hosts get `http://` and port 9393; explicit ports and schemes are kept.
    @Test func parsesAddresses() {
        #expect(AppModel.url(from: "10.0.0.5")?.absoluteString == "http://10.0.0.5:9393")
        #expect(AppModel.url(from: " nas.local:8080 ")?.absoluteString == "http://nas.local:8080")
        #expect(AppModel.url(from: "http://10.0.0.5:9393/api/v1")?.absoluteString == "http://10.0.0.5:9393")
        #expect(AppModel.url(from: "") == nil)
        #expect(AppModel.url(from: "not an address") == nil)
    }
}

/// The admin tool's debug build.
let adminBinary = repositoryRoot.appending(path: "server/target/debug/quickav-admin")

/// Runs `quickav-admin` with the server's configuration, feeding `input` on stdin.
func admin(_ server: RunningServer, _ arguments: [String], input: String = "") throws {
    let process = Process()
    process.executableURL = adminBinary
    process.arguments = ["--config", server.directory.appending(path: "config.json").path] + arguments
    let stdin = Pipe()
    process.standardInput = stdin
    process.standardOutput = FileHandle.nullDevice
    // The termination handler rather than `waitUntilExit()`, which could hang (see
    // `RunningServer.stop()`).
    let exited = DispatchSemaphore(value: 0)
    process.terminationHandler = { _ in exited.signal() }
    try process.run()
    stdin.fileHandleForWriting.write(Data(input.utf8))
    try stdin.fileHandleForWriting.close()
    if exited.wait(timeout: .now() + 30) == .timedOut { process.terminate() }
}

/// The app model against a real server.
@Suite(.enabled(if: FileManager.default.isExecutableFile(atPath: adminBinary.path)), .serialized)
@MainActor
struct AppModelTests {
    /// Connect → choose profile → ready with home rows; restored after a relaunch; PIN
    /// unlock reveals locked media and survives a relaunch through the Keychain.
    @Test func connectionFlow() async throws {
        let server = try await RunningServer(fixtures: ["movie_h264_aac.mp4", "music_alac.m4a"])
        let suite = "quickav.tests.\(UUID().uuidString)"
        let keychain = KeychainStore(service: "com.jackalworks.quickav.tests.\(UUID().uuidString)")
        defer { UserDefaults().removePersistentDomain(forName: suite) }
        let client = ClientInfo(name: "Test", platform: "macOS", appVersion: "test")
        let model = AppModel(clientInfo: client, store: ServerStore(suite: suite), keychain: keychain, defaults: UserDefaults(suiteName: suite)!)

        await model.connect(address: "127.0.0.1:\(server.url.port!)")
        #expect(model.phase == .choosingProfile)
        try await model.createProfile(named: "Tester")
        #expect(model.phase == .ready)
        #expect(model.categories.count == 5)
        let movie = try #require(model.categories.first { $0.id == "movies" })
        #expect(movie.count == 1)

        let movies = try await model.client!.items(in: .movies)
        await model.savePosition(1, item: movies[0].id)
        await model.refreshHome()
        #expect(model.continueWatching.map(\.id) == [movies[0].id])

        // A relaunch restores server and profile.
        let relaunched = AppModel(clientInfo: client, store: ServerStore(suite: suite), keychain: keychain, defaults: UserDefaults(suiteName: suite)!)
        await relaunched.start()
        #expect(relaunched.phase == .ready)
        #expect(relaunched.profile?.name == "Tester")

        // Lock everything, then unlock with the PIN.
        try admin(server, ["pin", "set"], input: "2468\n")
        try admin(server, ["lock", "add", server.media.path])
        await relaunched.connect(to: server.url, profileID: relaunched.profile?.id)
        #expect(relaunched.info?.pinRequired == true)
        #expect(!relaunched.isUnlocked)
        #expect(relaunched.categories.allSatisfy { $0.count == 0 })
        await #expect(throws: APIError.wrongPIN) { try await relaunched.unlock(pin: "1111") }
        try await relaunched.unlock(pin: "2468")
        #expect(relaunched.isUnlocked)
        #expect(relaunched.categories.first { $0.id == "movies" }?.count == 1)

        // The token is remembered: a new model is unlocked right away.
        let third = AppModel(clientInfo: client, store: ServerStore(suite: suite), keychain: keychain, defaults: UserDefaults(suiteName: suite)!)
        await third.start()
        #expect(third.isUnlocked)
        keychain.remove(third.info!.id)
    }
}

/// A saved server whose address changed (DHCP), or that is gone.
@Suite(.enabled(if: FileManager.default.isExecutableFile(atPath: adminBinary.path)), .serialized)
@MainActor
struct MovedServerTests {
    /// The saved address no longer answers: the same server (by ID) is found at its new
    /// address, the address is remembered and the chosen profile kept.
    @Test func findsTheServerAtItsNewAddress() async throws {
        let server = try await RunningServer(fixtures: ["movie_h264_aac.mp4"])
        let suite = "quickav.tests.\(UUID().uuidString)"
        defer { UserDefaults().removePersistentDomain(forName: suite) }
        let store = ServerStore(suite: suite)
        let client = ClientInfo(name: "Test", platform: "iOS", appVersion: "test")
        let first = AppModel(clientInfo: client, store: store, defaults: UserDefaults(suiteName: suite)!)
        await first.connect(address: "127.0.0.1:\(server.url.port!)")
        try await first.createProfile(named: "Mover")
        var saved = try #require(store.current)
        saved.url = URL(string: "http://127.0.0.1:1")!  // the old address: nothing answers
        store.save(saved)

        let serverID = saved.id
        let relaunched = AppModel(clientInfo: client, store: store, defaults: UserDefaults(suiteName: suite)!,
                                  locator: { id in id == serverID ? server.url : nil })
        await relaunched.start()
        #expect(relaunched.phase == .ready)
        #expect(relaunched.profile?.name == "Mover")
        #expect(store.current?.url == server.url)
    }

    /// Profiles from the profile screen (Design.md §4.2): created with a chosen emoji,
    /// renamed, given another emoji and deleted. Deleting the current profile leads back to
    /// choosing one, and the next connection does not restore it.
    @Test func managesProfiles() async throws {
        let server = try await RunningServer(fixtures: ["movie_h264_aac.mp4"])
        let suite = "quickav.tests.\(UUID().uuidString)"
        defer { UserDefaults().removePersistentDomain(forName: suite) }
        let store = ServerStore(suite: suite)
        let model = AppModel(clientInfo: ClientInfo(name: "Test", platform: "iOS", appVersion: "test"), store: store,
                             defaults: UserDefaults(suiteName: suite)!)
        await model.connect(address: "127.0.0.1:\(server.url.port!)")

        try await model.createProfile(named: "Fox", emoji: "🦊")
        #expect(model.profile?.emoji == "🦊")
        try await model.createProfile(named: "Panda", emoji: "🐼")
        let fox = try #require(model.profiles.first { $0.name == "Fox" })

        try await model.renameProfile(fox, to: "Vixen")
        #expect(model.profiles.map(\.name).sorted() == ["Panda", "Vixen"])
        try await model.setEmoji("🦉", for: fox)
        #expect(model.profiles.first { $0.id == fox.id }?.emoji == "🦉")
        #expect(model.profile?.name == "Panda")

        // Another profile goes without touching the current one.
        try await model.deleteProfile(fox)
        #expect(model.profiles.map(\.name) == ["Panda"])
        #expect(model.phase == .ready)

        // The current one leads back to the profile screen.
        let panda = try #require(model.profile)
        try await model.deleteProfile(panda)
        #expect(model.profiles.isEmpty)
        #expect(model.profile == nil)
        #expect(model.phase == .choosingProfile)
        #expect(store.current?.profileID == nil)
    }

    /// The first connection to the event stream reloads too: items added between loading
    /// Home and connecting send no events (a server still scanning at start).
    @Test func firstHelloReloads() async throws {
        let server = try await RunningServer(fixtures: ["movie_h264_aac.mp4"])
        let suite = "quickav.tests.\(UUID().uuidString)"
        defer { UserDefaults().removePersistentDomain(forName: suite) }
        let model = AppModel(clientInfo: ClientInfo(name: "Test", platform: "iOS", appVersion: "test"), store: ServerStore(suite: suite),
                             defaults: UserDefaults(suiteName: suite)!)
        await model.connect(address: "127.0.0.1:\(server.url.port!)")
        let before = model.libraryVersion
        await model.handle(.hello(updateId: 1))
        await model.settle()
        // At least once (the live feed's own first hello may arrive meanwhile too).
        #expect(model.libraryVersion > before)
    }

    /// A burst of library events (a scan sends one per file) reloads once, after the burst,
    /// not once per event.
    @Test func burstOfLibraryEventsReloadsOnce() async throws {
        let server = try await RunningServer(fixtures: ["movie_h264_aac.mp4"])
        let suite = "quickav.tests.\(UUID().uuidString)"
        defer { UserDefaults().removePersistentDomain(forName: suite) }
        let model = AppModel(clientInfo: ClientInfo(name: "Test", platform: "iOS", appVersion: "test"), store: ServerStore(suite: suite),
                             defaults: UserDefaults(suiteName: suite)!, reloadDelay: .milliseconds(300))
        await model.connect(address: "127.0.0.1:\(server.url.port!)")
        // The live feed's own hello reloads first.
        try await Task.sleep(for: .milliseconds(200))
        await model.settle()
        let before = model.libraryVersion

        for sequence in 1...50 {
            await model.handle(.item(sequence: sequence, item: sequence, kind: "added"))
        }
        #expect(model.libraryVersion == before, "not during the burst")
        await model.settle()
        #expect(model.libraryVersion == before + 1)
    }

    /// A state change of the current profile (from any device) tells open pages to reload
    /// (`stateVersion`); another profile's does not.
    @Test func stateEventsOfTheCurrentProfile() async throws {
        let server = try await RunningServer(fixtures: ["movie_h264_aac.mp4"])
        let suite = "quickav.tests.\(UUID().uuidString)"
        defer { UserDefaults().removePersistentDomain(forName: suite) }
        let model = AppModel(clientInfo: ClientInfo(name: "Test", platform: "iOS", appVersion: "test"), store: ServerStore(suite: suite),
                             defaults: UserDefaults(suiteName: suite)!)
        await model.connect(address: "127.0.0.1:\(server.url.port!)")
        try await model.createProfile(named: "Fox", emoji: "🦊")
        let fox = try #require(model.profile)

        let before = model.stateVersion
        await model.handle(.state(profile: fox.id + 1, item: 1))
        #expect(model.stateVersion == before)
        await model.handle(.state(profile: fox.id, item: 1))
        #expect(model.stateVersion == before + 1)
        await model.handle(.state(profile: fox.id, item: nil))
        #expect(model.stateVersion == before + 2)
    }

    /// While a video plays on this device, its own position saves (a state event every 10
    /// seconds) reload nothing; another item's state does, and so does this one's once it
    /// stopped (the final save).
    @Test func ownPlaybackSavesReloadNothing() async throws {
        let server = try await RunningServer(fixtures: ["movie_h264_aac.mp4"])
        let suite = "quickav.tests.\(UUID().uuidString)"
        defer { UserDefaults().removePersistentDomain(forName: suite) }
        let model = AppModel(clientInfo: ClientInfo(name: "Test", platform: "iOS", appVersion: "test"), store: ServerStore(suite: suite),
                             defaults: UserDefaults(suiteName: suite)!)
        await model.connect(address: "127.0.0.1:\(server.url.port!)")
        try await model.createProfile(named: "Owl", emoji: "🦉")
        let owl = try #require(model.profile)

        let before = model.stateVersion
        model.playingItem = 7
        await model.handle(.state(profile: owl.id, item: 7))
        #expect(model.stateVersion == before)
        await model.handle(.state(profile: owl.id, item: 8))
        #expect(model.stateVersion == before + 1)
        model.playingItem = nil
        await model.handle(.state(profile: owl.id, item: 7))
        #expect(model.stateVersion == before + 2)
    }

    /// Choosing a server already used on this device brings back the profile chosen on it
    /// (Design.md §4.1), also when it is reached by a new connection rather than a relaunch.
    @Test func knownServerRestoresItsProfile() async throws {
        let server = try await RunningServer(fixtures: ["movie_h264_aac.mp4"])
        let suite = "quickav.tests.\(UUID().uuidString)"
        defer { UserDefaults().removePersistentDomain(forName: suite) }
        let model = AppModel(clientInfo: ClientInfo(name: "Test", platform: "iOS", appVersion: "test"),
                             store: ServerStore(suite: suite), defaults: UserDefaults(suiteName: suite)!)
        await model.connect(address: "127.0.0.1:\(server.url.port!)")
        try await model.createProfile(named: "Owl", emoji: "🦉")

        await model.connect(to: server.url, profileID: nil)
        #expect(model.phase == .ready)
        #expect(model.profile?.name == "Owl")
    }

    /// A saved server that cannot be found anywhere: back to choosing a server, quickly.
    @Test func goneServerLeadsToThePicker() async throws {
        let suite = "quickav.tests.\(UUID().uuidString)"
        defer { UserDefaults().removePersistentDomain(forName: suite) }
        let store = ServerStore(suite: suite)
        store.save(SavedServer(id: "gone", name: "Gone", url: URL(string: "http://127.0.0.1:1")!, profileID: 1))
        let model = AppModel(clientInfo: ClientInfo(name: "Test", platform: "iOS", appVersion: "test"), store: store,
                             defaults: UserDefaults(suiteName: suite)!, locator: { _ in nil })
        let started = ContinuousClock.now
        await model.start()
        guard case .failed = model.phase else {
            Issue.record("expected the failed phase, got \(model.phase)")
            return
        }
        #expect(ContinuousClock.now - started < .seconds(10))
    }
}
