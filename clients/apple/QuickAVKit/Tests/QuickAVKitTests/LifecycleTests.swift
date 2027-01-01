import Foundation
import Testing
@testable import QuickAVKit

/// What happens when the app is closed or the device sleeps: the connection drops, the
/// server may restart (forgetting sessions and PIN unlocks), and the library and profile
/// state may change in the meantime.
@Suite(.enabled(if: FileManager.default.isExecutableFile(atPath: adminBinary.path)), .serialized)
@MainActor
struct LifecycleTests {
    /// The event stream catches up on changes made while the server was down, even when
    /// it had not seen any change before (it resumes from the `hello` update ID).
    @Test func streamCatchesUpAfterServerRestart() async throws {
        let server = try await RunningServer(fixtures: ["movie_h264_aac.mp4"])
        let stream = EventStream(baseURL: server.url)
        let watcher = Task<ServerEvent?, Never> {
            var restarted = false
            for await event in stream {
                if case .hello = event, !restarted {
                    restarted = true
                    // The server goes away; a file is added; it comes back.
                    await server.stop()
                    try? FileManager.default.copyItem(at: RunningServer.fixtureFile("music_alac.m4a"), to: server.media.appending(path: "music_alac.m4a"))
                    try? await server.start()
                } else if restarted, case .item(_, _, "added") = event {
                    return event
                }
            }
            return nil
        }
        let timeout = Task {
            try? await Task.sleep(for: .seconds(30))
            watcher.cancel()
        }
        let event = await watcher.value
        timeout.cancel()
        #expect(event != nil, "the file added during the restart is replayed")
    }

    /// After suspending (background, sleep) and resuming, the app shows what changed in the
    /// meantime: a file added while the server was down and a playback position saved by
    /// another device. The session is registered again on the restarted server.
    @Test func resumeShowsChangesMadeWhileAsleep() async throws {
        let server = try await RunningServer(fixtures: ["movie_h264_aac.mp4"])
        let suite = "quickav.tests.\(UUID().uuidString)"
        defer { UserDefaults().removePersistentDomain(forName: suite) }
        let model = AppModel(clientInfo: ClientInfo(name: "Test", platform: "iOS", appVersion: "test"), store: ServerStore(suite: suite), defaults: UserDefaults(suiteName: suite)!)
        await model.connect(address: "127.0.0.1:\(server.url.port!)")
        try await model.createProfile(named: "Sleeper")
        #expect(model.categories.first { $0.id == "music" }?.count == 0)
        #expect(model.continueWatching.isEmpty)
        let version = model.libraryVersion

        model.suspend()
        await server.stop()
        try FileManager.default.copyItem(at: RunningServer.fixtureFile("music_alac.m4a"), to: server.media.appending(path: "music_alac.m4a"))
        try await server.start()
        // Another device saves a position.
        let other = APIClient(baseURL: server.url)
        let movie = try #require(try await other.items(in: .movies).first)
        _ = try await other.updateState(profile: model.profile!.id, item: movie.id, change: StateChange(positionSeconds: 1))

        await model.resume()
        #expect(model.phase == .ready)
        #expect(model.categories.first { $0.id == "music" }?.count == 1)
        #expect(model.continueWatching.map(\.id) == [movie.id])
        #expect(model.libraryVersion > version, "open screens reload")
        // Lists still carry playability: the session was registered again.
        #expect(try await model.client!.items(in: .movies).first?.playable == true)
    }

    /// A server restart forgets PIN unlocks: after resuming, the app knows it is locked
    /// again and drops the stale token.
    @Test func resumeNoticesLostUnlock() async throws {
        let server = try await RunningServer(fixtures: ["movie_h264_aac.mp4"])
        let suite = "quickav.tests.\(UUID().uuidString)"
        let keychain = KeychainStore(service: "com.jackalworks.quickav.tests.\(UUID().uuidString)")
        defer { UserDefaults().removePersistentDomain(forName: suite) }
        try admin(server, ["pin", "set"], input: "2468\n")
        try admin(server, ["lock", "add", server.media.path])
        let model = AppModel(clientInfo: ClientInfo(name: "Test", platform: "iOS", appVersion: "test"), store: ServerStore(suite: suite), keychain: keychain, defaults: UserDefaults(suiteName: suite)!)
        await model.connect(address: "127.0.0.1:\(server.url.port!)")
        try await model.createProfile(named: "Parent")
        try await model.unlock(pin: "2468")
        #expect(model.categories.first { $0.id == "movies" }?.count == 1)

        model.suspend()
        await server.stop()
        try await server.start()
        await model.resume()
        #expect(!model.isUnlocked)
        #expect(model.categories.first { $0.id == "movies" }?.count == 0)
        #expect(keychain.value(for: model.info!.id) == nil)
    }
}
