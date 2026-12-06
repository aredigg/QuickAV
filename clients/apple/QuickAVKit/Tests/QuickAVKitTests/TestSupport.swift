import Foundation
import Synchronization
@testable import QuickAVKit

/// The repository root, found from this source file's location.
let repositoryRoot: URL = URL(fileURLWithPath: #filePath)
    .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()

/// Reads a golden API response from `protocol/fixtures/`.
func fixture(_ name: String) throws -> Data {
    try Data(contentsOf: repositoryRoot.appending(path: "protocol/fixtures/\(name).json"))
}

/// Errors raised by test helpers.
enum TestFailure: Error {
    /// The stub has no handler for a request's host.
    case noStub(String)
}

/// A recorded request and the canned answer for it.
struct StubResponse: Sendable {
    /// The HTTP status.
    var status: Int
    /// The body.
    var body: Data
}

/// A `URLProtocol` answering requests from handlers registered per host, so parallel tests
/// do not interfere. Records every request for assertions.
final class StubProtocol: URLProtocol {
    /// Handlers by host.
    static let handlers = Mutex<[String: @Sendable (URLRequest) -> StubResponse]>([:])
    /// Requests seen, by host.
    static let requests = Mutex<[String: [URLRequest]]>([:])

    /// Registers the handler of a host.
    static func register(host: String, handler: @escaping @Sendable (URLRequest) -> StubResponse) {
        handlers.withLock { $0[host] = handler }
    }

    /// The requests seen for a host.
    static func seen(host: String) -> [URLRequest] {
        requests.withLock { $0[host] ?? [] }
    }

    /// Handles every request.
    override class func canInit(with request: URLRequest) -> Bool { true }

    /// Returns the request unchanged.
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    /// Answers from the host's handler.
    override func startLoading() {
        let host = request.url?.host() ?? ""
        var recorded = request
        if recorded.httpBody == nil, let stream = request.httpBodyStream {
            stream.open()
            var data = Data()
            var buffer = [UInt8](repeating: 0, count: 4096)
            while stream.hasBytesAvailable {
                let read = stream.read(&buffer, maxLength: buffer.count)
                if read <= 0 { break }
                data.append(buffer, count: read)
            }
            stream.close()
            recorded.httpBody = data
        }
        Self.requests.withLock { $0[host, default: []].append(recorded) }
        guard let handler = Self.handlers.withLock({ $0[host] }) else {
            client?.urlProtocol(self, didFailWithError: TestFailure.noStub(host))
            return
        }
        let answer = handler(recorded)
        let response = HTTPURLResponse(url: request.url!, statusCode: answer.status, httpVersion: "HTTP/1.1", headerFields: ["Content-Type": "application/json"])!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: answer.body)
        client?.urlProtocolDidFinishLoading(self)
    }

    /// Nothing to cancel.
    override func stopLoading() {}
}

/// A URL session that answers through ``StubProtocol``.
func stubSession() -> URLSession {
    let configuration = URLSessionConfiguration.ephemeral
    configuration.protocolClasses = [StubProtocol.self]
    return URLSession(configuration: configuration)
}

/// A session provider registering fixed capabilities.
struct FixedProvider: SessionProvider {
    /// The codecs to claim.
    let codecs: [String]

    /// Returns a registration claiming the codecs that the server offers and this provider
    /// supports.
    func registration(for offered: [String]) async -> SessionRequest {
        SessionRequest(
            client: ClientInfo(name: "Test", platform: "test", appVersion: "1"),
            capabilities: Capabilities(codecs: offered.filter(codecs.contains))
        )
    }
}
