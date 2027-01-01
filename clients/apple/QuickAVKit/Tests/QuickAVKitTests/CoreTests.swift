import Foundation
import Synchronization
import Testing
@testable import QuickAVKit

/// URL building.
struct EndpointTests {
    /// Names with slashes, spaces and non-ASCII characters stay one encoded segment.
    @Test func encodesSegments() {
        let url = Endpoint("albums", "AC/DC", "Bjørk & Co", "tracks", query: [("q", "a b+c")]).url(base: URL(string: "http://10.0.0.1:9393/")!)
        #expect(url.absoluteString == "http://10.0.0.1:9393/api/v1/albums/AC%2FDC/Bj%C3%B8rk%20%26%20Co/tracks?q=a%20b%2Bc")
    }
}

/// Server-Sent Events parsing.
struct SSEParserTests {
    /// Feeds lines and collects events.
    func parse(_ lines: [String]) -> [SSEMessage] {
        var parser = SSEParser()
        return lines.compactMap { parser.feed(line: $0) }
    }

    /// IDs, names, multi-line data, comments and defaults.
    @Test func parsesEvents() {
        let messages = parse([": ping", "", "id: 7", "event: item", #"data: {"seq":7,"item":3,"kind":"added"}"#, "", "data: a", "data:b", ""])
        #expect(messages.count == 2)
        #expect(messages[0] == SSEMessage(id: "7", event: "item", data: #"{"seq":7,"item":3,"kind":"added"}"#))
        #expect(messages[1] == SSEMessage(id: nil, event: "message", data: "a\nb"))
        #expect(ServerEvent(messages[0]) == .item(sequence: 7, item: 3, kind: "added"))
    }

    /// Every server event kind maps to a typed event.
    @Test func mapsEvents() {
        let cases: [(String, String, ServerEvent?)] = [
            ("hello", #"{"updateId":3}"#, .hello(updateId: 3)),
            ("reset", #"{"updateId":9}"#, .reset(updateId: 9)),
            ("codecs", "{}", .codecs),
            ("profiles", "{}", .profiles),
            ("state", #"{"profile":1,"item":2}"#, .state(profile: 1, item: 2)),
            // Several items at once (marking a show watched).
            ("state", #"{"profile":1}"#, .state(profile: 1, item: nil)),
            ("item", "{}", nil),
            ("unknown", "{}", nil),
        ]
        for (event, data, expected) in cases {
            #expect(ServerEvent(SSEMessage(id: nil, event: event, data: data)) == expected, "\(event)")
        }
    }
}

/// The API client against a stubbed server.
struct APIClientTests {
    /// A session registered lazily is sent with requests; when the server forgets it, the
    /// client registers again and retries transparently.
    @Test func renewsForgottenSessions() async throws {
        let host = "renew.test"
        let state = SessionCounter()
        StubProtocol.register(host: host) { request in
            let path = request.url?.path() ?? ""
            switch path {
            case "/api/v1/codecs": return StubResponse(status: 200, body: Data(#"{"codecs":["avc1.640028","hvc1.2.4.L153.B0"]}"#.utf8))
            case "/api/v1/sessions":
                let token = "token-\(state.next())"
                return StubResponse(status: 201, body: Data(#"{"session":"\#(token)","idleExpirySeconds":60}"#.utf8))
            default:
                if request.value(forHTTPHeaderField: "X-QuickAV-Session") == "token-1" {
                    return StubResponse(status: 404, body: Data(#"{"error":"unknown_session","message":"x"}"#.utf8))
                }
                return StubResponse(status: 200, body: try! fixture("categories"))
            }
        }
        let client = APIClient(baseURL: URL(string: "http://\(host)")!, provider: FixedProvider(codecs: ["avc1.640028"]), unlockToken: "unlock-1", urlSession: stubSession())
        let categories = try await client.categories()
        #expect(categories.count == 5)
        let requests = StubProtocol.seen(host: host)
        #expect(requests.map { $0.url?.path() ?? "" } == ["/api/v1/codecs", "/api/v1/sessions", "/api/v1/categories", "/api/v1/codecs", "/api/v1/sessions", "/api/v1/categories"])
        let registration = try JSONDecoder().decode(SessionRequest.self, from: requests[1].httpBody ?? Data())
        #expect(registration.capabilities.codecs == ["avc1.640028"])
        #expect(requests[5].value(forHTTPHeaderField: "X-QuickAV-Session") == "token-2")
        #expect(requests[5].value(forHTTPHeaderField: "X-QuickAV-Unlock") == "unlock-1")
    }

    /// Typed errors for PIN answers; the unlock token is used after a successful unlock.
    @Test func unlockFlow() async throws {
        let host = "unlock.test"
        StubProtocol.register(host: host) { request in
            let body = String(decoding: request.httpBody ?? Data(), as: UTF8.self)
            if request.url?.path() == "/api/v1/unlock" {
                return body.contains("2468")
                    ? StubResponse(status: 200, body: Data(#"{"token":"granted","expiresInSeconds":86400}"#.utf8))
                    : StubResponse(status: 403, body: Data(#"{"error":"wrong_pin","message":"wrong PIN"}"#.utf8))
            }
            return StubResponse(status: 200, body: try! fixture("server"))
        }
        let client = APIClient(baseURL: URL(string: "http://\(host)")!, urlSession: stubSession())
        await #expect(throws: APIError.wrongPIN) { try await client.unlock(pin: "0000") }
        let granted = try await client.unlock(pin: "2468")
        #expect(granted.token == "granted")
        #expect(await client.currentUnlockToken == "granted")
        #expect(await client.pictureHeaders() == ["X-QuickAV-Unlock": "granted"])
        #expect(await client.stream(item: 7).cookies.map(\.value) == ["granted"])
        _ = try await client.serverInfo()
        #expect(StubProtocol.seen(host: host).last?.value(forHTTPHeaderField: "X-QuickAV-Unlock") == "granted")
    }

    /// Stream and artwork URLs point at the item endpoints.
    @Test func mediaURLs() {
        let client = APIClient(baseURL: URL(string: "http://10.0.0.1:9393")!)
        #expect(client.streamURL(item: 7).absoluteString == "http://10.0.0.1:9393/api/v1/items/7/stream")
        #expect(client.artworkURL(item: 7, index: 1).absoluteString == "http://10.0.0.1:9393/api/v1/items/7/artwork?index=1")
        #expect(client.backgroundURL(item: 7, for: .show).absoluteString == "http://10.0.0.1:9393/api/v1/items/7/background?for=show")
        #expect(client.backgroundURL(item: 7).absoluteString == "http://10.0.0.1:9393/api/v1/items/7/background?for=item")
    }
}

/// A thread-safe counter for stub handlers.
final class SessionCounter: Sendable {
    /// The count.
    private let value = Mutex(0)

    /// Increments and returns the new count.
    func next() -> Int {
        value.withLock { $0 += 1; return $0 }
    }
}

/// AVFoundation-backed capability checks on this Mac.
struct CapabilityProbeTests {
    /// Common codecs play; nonsense does not; subtitles are always accepted.
    @Test func probesThisDevice() {
        let probe = CapabilityProbe()
        #expect(probe.canPlay("avc1.64000D"))
        #expect(probe.canPlay("mp4a.40.2"))
        #expect(probe.canPlay("tx3g"))
        #expect(!probe.canPlay("xyz1.99"))
        #expect(probe.capabilities(for: ["avc1.64000D", "xyz1.99"]).codecs == ["avc1.64000D"])
    }
}

/// Local storage.
struct StoreTests {
    /// Servers are remembered, updated, made current and forgotten.
    @Test func serverStore() {
        let suite = "quickav.tests.\(UUID().uuidString)"
        defer { UserDefaults().removePersistentDomain(forName: suite) }
        let store = ServerStore(suite: suite)
        #expect(store.servers.isEmpty)
        store.save(SavedServer(id: "a", name: "A", url: URL(string: "http://10.0.0.1:9393")!))
        store.save(SavedServer(id: "b", name: "B", url: URL(string: "http://10.0.0.2:9393")!, profileID: 3))
        #expect(store.current?.id == "b")
        store.save(SavedServer(id: "a", name: "A2", url: URL(string: "http://10.0.0.1:9393")!))
        #expect(store.servers.count == 2 && store.current?.name == "A2")
        store.remove("a")
        #expect(store.current == nil && store.servers.map(\.id) == ["b"])
    }

    /// Keychain values round-trip and can be removed.
    @Test func keychain() {
        let store = KeychainStore(service: "com.jackalworks.quickav.tests.\(UUID().uuidString)")
        defer { store.remove("server") }
        #expect(store.set("token-1", for: "server"))
        #expect(store.value(for: "server") == "token-1")
        store.set("token-2", for: "server")
        #expect(store.value(for: "server") == "token-2")
        store.remove("server")
        #expect(store.value(for: "server") == nil)
    }
}
