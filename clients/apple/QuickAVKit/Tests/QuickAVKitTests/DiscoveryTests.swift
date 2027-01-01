import Foundation
import Testing
@testable import QuickAVKit

/// Finding a real server with Bonjour; skipped when the server is not built.
@Suite(.enabled(if: FileManager.default.isExecutableFile(atPath: serverBinary.path)), .serialized)
struct DiscoveryTests {
    /// A running server is found with its name and ID, its address answers, and it
    /// disappears from the list when it stops.
    @Test @MainActor func findsAndResolvesAServer() async throws {
        let server = try await RunningServer(fixtures: [], name: "Discovery Test")
        let id = try await APIClient(baseURL: server.url).serverInfo().id
        let discovery = ServerDiscovery()
        discovery.start()
        defer { discovery.stop() }
        try await wait("the server is found") { discovery.servers.contains { $0.id == id } }
        let found = try #require(discovery.servers.first { $0.id == id })
        #expect(found.name == "Discovery Test")

        let url = try await ServerDiscovery.resolve(found)
        #expect(url.port == server.url.port)
        #expect(url.host()?.wholeMatch(of: /[0-9]+(\.[0-9]+){3}/) != nil, "an IPv4 address: \(url)")
        #expect(try await APIClient(baseURL: url).serverInfo().id == id)

        await server.stop()
        try await wait("the stopped server is gone") { !discovery.servers.contains { $0.id == id } }
        // What cannot be reached fails within the time limit, instead of waiting forever.
        let started = ContinuousClock.now
        await #expect(throws: DiscoveryError.unresolvable) { try await ServerDiscovery.resolve(found) }
        #expect(ContinuousClock.now - started < .seconds(7))
    }

    /// Browsing can be stopped and started again.
    @Test @MainActor func browsesAgain() async throws {
        let server = try await RunningServer(fixtures: [], name: "Discovery Test 2")
        let id = try await APIClient(baseURL: server.url).serverInfo().id
        let discovery = ServerDiscovery()
        for round in 1...2 {
            discovery.start()
            try await wait("found in round \(round)") { discovery.servers.contains { $0.id == id } }
            discovery.stop()
        }
    }

    /// Waits up to 15 seconds for a condition.
    @MainActor private func wait(_ what: Comment, until condition: () -> Bool) async throws {
        let deadline = ContinuousClock.now + .seconds(15)
        while !condition() {
            try #require(ContinuousClock.now < deadline, what)
            try await Task.sleep(for: .milliseconds(50))
        }
    }
}
