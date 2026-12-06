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
    try process.run()
    stdin.fileHandleForWriting.write(Data(input.utf8))
    try stdin.fileHandleForWriting.close()
    process.waitUntilExit()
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
        #expect(model.recent.count == 2)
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
