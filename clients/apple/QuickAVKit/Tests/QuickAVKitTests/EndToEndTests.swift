import Foundation
import Synchronization
import Testing
@testable import QuickAVKit

/// The debug build of the server, when it exists.
let serverBinary = repositoryRoot.appending(path: "server/target/debug/quickavd")

/// A running `quickavd` with a temporary library, stopped when the test ends. It can be
/// stopped and started again on the same port and database, as when a server restarts
/// while a device sleeps.
final class RunningServer: Sendable {
    /// The server process while running, and a semaphore signalled when it exits.
    private let process = Mutex<(Process, DispatchSemaphore)?>(nil)
    /// The base URL.
    let url: URL
    /// The media folder (to add files).
    let media: URL
    /// The temporary directory.
    let directory: URL
    /// The configuration file.
    private let config: URL

    /// Starts the server with the given fixtures and waits until it has found them.
    init(fixtures: [String], name: String = "E2E") async throws {
        directory = FileManager.default.temporaryDirectory.appending(path: "quickav-e2e-\(UUID().uuidString)")
        media = directory.appending(path: "media")
        try FileManager.default.createDirectory(at: media, withIntermediateDirectories: true)
        for name in fixtures {
            try FileManager.default.copyItem(at: Self.fixtureFile(name), to: media.appending(path: name))
        }
        let port = Int.random(in: 20_000..<40_000)
        config = directory.appending(path: "config.json")
        let json = #"{"name": "\#(name)", "media": ["\#(media.path)"], "port": \#(port), "database": "\#(directory.path)/db/library.db", "dlna": false}"#
        try Data(json.utf8).write(to: config)
        url = URL(string: "http://127.0.0.1:\(port)")!
        try await start()
        // The server answers at once and scans in the background.
        let client = APIClient(baseURL: url)
        let deadline = ContinuousClock.now + .seconds(20)
        while try await client.serverInfo().updateId == 0, !fixtures.isEmpty {
            try #require(ContinuousClock.now < deadline, "the server found no media")
            try await Task.sleep(for: .milliseconds(50))
        }
    }

    /// Starts the server process and waits until it answers.
    func start() async throws {
        let process = Process()
        process.executableURL = serverBinary
        process.arguments = ["--config", config.path]
        let output = Pipe()
        process.standardOutput = output
        process.standardError = FileHandle.nullDevice
        // Waiting on the termination handler, not `waitUntilExit()`: that sometimes kept
        // waiting after the process had exited and been reaped, hanging the test run.
        let exited = DispatchSemaphore(value: 0)
        process.terminationHandler = { _ in exited.signal() }
        try process.run()
        self.process.withLock { $0 = (process, exited) }
        var line = Data()
        for try await byte in output.fileHandleForReading.bytes {
            if byte == UInt8(ascii: "\n") { break }
            line.append(byte)
        }
        #expect(String(decoding: line, as: UTF8.self).contains("ready"))
    }

    /// Runs `quickav-admin` on the server's library, as its owner would.
    /// `input` is what they would type.
    func admin(_ arguments: String..., input: String = "") throws {
        let process = Process()
        process.executableURL = serverBinary.deletingLastPathComponent().appending(path: "quickav-admin")
        process.arguments = ["--config", config.path] + arguments
        process.standardOutput = FileHandle.nullDevice
        let typed = Pipe()
        process.standardInput = typed
        let exited = DispatchSemaphore(value: 0)
        process.terminationHandler = { _ in exited.signal() }
        try process.run()
        try typed.fileHandleForWriting.write(contentsOf: Data(input.utf8))
        try typed.fileHandleForWriting.close()
        #expect(exited.wait(timeout: .now() + 10) == .success)
        #expect(process.terminationStatus == 0, "quickav-admin \(arguments)")
    }

    /// Stops the server process (the files and database stay) and waits until it has
    /// stopped, without keeping the caller's thread: a blocked main thread would disturb
    /// what other tests measure.
    func stop() async {
        await withCheckedContinuation { continuation in
            end { continuation.resume() }
        }
    }

    /// Stops the server process in the background, at the end of a test.
    func discard() { end {} }

    /// Ends the process, then calls `done` on a background thread.
    private func end(then done: @escaping @Sendable () -> Void) {
        let running = process.withLock { process in
            defer { process = nil }
            return process
        }
        // Right away: at the end of the last test nothing may run in the background.
        running?.0.terminate()
        DispatchQueue.global().async {
            if let (process, exited) = running {
                if exited.wait(timeout: .now() + 10) == .timedOut {
                    kill(process.processIdentifier, SIGKILL)
                    _ = exited.wait(timeout: .now() + 5)
                }
            }
            done()
        }
    }

    /// The path of a server media fixture.
    static func fixtureFile(_ name: String) -> URL {
        repositoryRoot.appending(path: "server/crates/quickav-media/tests/fixtures/\(name)")
    }

    /// Stops the server and removes the temporary files.
    deinit {
        end { [directory] in try? FileManager.default.removeItem(at: directory) }
    }
}

/// The client against a real server (built with `cargo build`); skipped otherwise.
@Suite(.enabled(if: FileManager.default.isExecutableFile(atPath: serverBinary.path)), .serialized)
struct EndToEndTests {
    /// Registration with the real capability probe, browsing, details, streaming,
    /// profiles and state.
    @Test func browseDetailStreamAndState() async throws {
        let server = try await RunningServer(fixtures: ["movie_h264_aac.mp4", "music_alac.m4a"])
        let client = APIClient(baseURL: server.url, provider: ProbingSessionProvider(client: ClientInfo(name: "E2E", platform: "macOS", appVersion: "test")))
        let info = try await client.serverInfo()
        #expect(info.name == "E2E")

        let movies = try await client.items(in: .movies)
        #expect(movies.first?.title == "Test Movie")
        #expect(movies.first?.playable == true, "this Mac plays H.264 + AAC")

        let detail = try await client.item(movies[0].id)
        #expect(detail.chapters.count == 2)
        #expect(detail.playability?.playable == true)

        var request = URLRequest(url: client.streamURL(item: movies[0].id))
        request.setValue("bytes=4-7", forHTTPHeaderField: "Range")
        let (bytes, response) = try await URLSession.shared.data(for: request)
        #expect((response as? HTTPURLResponse)?.statusCode == 206)
        #expect(String(decoding: bytes, as: UTF8.self) == "ftyp")

        let albums = try await client.albums()
        let tracks = try await client.tracks(artist: albums[0].artist, album: albums[0].title)
        #expect(tracks.first?.title == "Track Three")

        let profile = try await client.createProfile(named: "E2E Profile")
        try await client.updateState(profile: profile.id, item: movies[0].id, change: StateChange(positionSeconds: 1))
        let continuing = try await client.continueWatching(profile: profile.id)
        #expect(continuing.map(\.id) == [movies[0].id])
        try await client.deleteProfile(profile.id)
    }

    /// The show page's calls (Design.md §5.4.2): every episode of a show across seasons,
    /// and marking many items watched at once.
    @Test func showPage() async throws {
        let server = try await RunningServer(fixtures: ["movie_h264_aac.mp4", "show_episode_hevc.mp4"])
        let client = APIClient(baseURL: server.url)
        let profile = try await client.createProfile(named: "Shows")
        let episodes = try await client.showEpisodes(show: "Test Show", profile: profile.id)
        #expect(episodes.map(\.title) == ["Pilot, part 2"])
        #expect(episodes.first?.state?.watched == false)

        let marked = try await client.markWatched(profile: profile.id, items: episodes.map(\.id) + [99_999], watched: true)
        #expect(marked == 1)
        var unwatched = ListOptions()
        unwatched.unwatched = true
        #expect(try await client.showEpisodes(show: "Test Show", options: unwatched, profile: profile.id).isEmpty)
        #expect(try await client.markWatched(profile: profile.id, items: episodes.map(\.id), watched: false) == 1)
        #expect(try await client.showEpisodes(show: "Test Show", options: unwatched, profile: profile.id).count == 1)
    }

    /// The event stream reports a file added while connected.
    @Test func eventsFollowLibraryChanges() async throws {
        let server = try await RunningServer(fixtures: ["movie_h264_aac.mp4"])
        let stream = EventStream(baseURL: server.url)
        let watcher = Task<ServerEvent?, Never> {
            var sawHello = false
            for await event in stream {
                if case .hello = event {
                    sawHello = true
                    try? FileManager.default.copyItem(at: RunningServer.fixtureFile("music_alac.m4a"), to: server.media.appending(path: "music_alac.m4a"))
                } else if sawHello, case .item(_, _, "added") = event {
                    return event
                }
            }
            return nil
        }
        let timeout = Task {
            try? await Task.sleep(for: .seconds(20))
            watcher.cancel()
        }
        let event = await watcher.value
        timeout.cancel()
        #expect(event != nil, "an item event for the new file")
    }
}
