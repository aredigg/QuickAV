import Foundation
import Network
import Observation
import Synchronization

/// A server found with Bonjour.
public struct DiscoveredServer: Sendable, Hashable, Identifiable {
    /// The server's stable ID from its TXT record (`id=`), or the instance name.
    public let id: String
    /// The name the server announces.
    public let name: String
    /// The Bonjour endpoint, to be resolved before use.
    public let endpoint: NWEndpoint
}

/// Errors resolving a discovered server.
public enum DiscoveryError: Error, Sendable, Equatable {
    /// The service could not be reached or did not resolve to an address.
    case unresolvable
}

/// Finds QuickAV servers on the local network (`_quickav._tcp`) and resolves them to URLs.
///
/// Observable: SwiftUI views showing ``servers`` update as servers appear and disappear.
@MainActor
@Observable
public final class ServerDiscovery {
    /// The servers currently visible, sorted by name.
    public private(set) var servers: [DiscoveredServer] = []
    /// The Bonjour browser while browsing.
    @ObservationIgnored private var browser: NWBrowser?

    /// Creates a discovery object; call ``start()`` to browse.
    public init() {}

    /// Starts browsing (again).
    public func start() {
        stop()
        let browser = NWBrowser(for: .bonjourWithTXTRecord(type: QuickAVKitInfo.serviceType, domain: nil), using: .tcp)
        browser.browseResultsChangedHandler = { [weak self] results, _ in
            let found = results.compactMap(Self.server(from:)).sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
            Task { @MainActor in self?.servers = found }
        }
        browser.start(queue: .main)
        self.browser = browser
    }

    /// Stops browsing.
    public func stop() {
        browser?.cancel()
        browser = nil
    }

    /// Turns a browse result into a server, reading the ID from the TXT record.
    nonisolated private static func server(from result: NWBrowser.Result) -> DiscoveredServer? {
        guard case .service(let name, _, _, _) = result.endpoint else { return nil }
        var id = name
        if case .bonjour(let txt) = result.metadata, let serverID = txt["id"] {
            id = serverID
        }
        return DiscoveredServer(id: id, name: name, endpoint: result.endpoint)
    }

    /// Resolves a discovered server to its base URL (`http://ipv4:port`) by connecting to
    /// the service once.
    ///
    /// - Throws: ``DiscoveryError/unresolvable`` when the service cannot be reached within
    ///   five seconds.
    nonisolated public static func resolve(_ server: DiscoveredServer) async throws -> URL {
        let parameters = NWParameters.tcp
        if let ip = parameters.defaultProtocolStack.internetProtocol as? NWProtocolIP.Options {
            ip.version = .v4
        }
        let connection = NWConnection(to: server.endpoint, using: parameters)
        defer { connection.cancel() }
        let resolver = Resolver()
        connection.stateUpdateHandler = { [connection] state in
            switch state {
            case .ready:
                if case .hostPort(let host, let port) = connection.currentPath?.remoteEndpoint {
                    let address = switch host {
                    case .ipv4(let ipv4): "\(ipv4)"
                    case .ipv6(let ipv6): "[\(ipv6)]"
                    case .name(let name, _): name
                    @unknown default: "\(host)"
                    }
                    resolver.finish(URL(string: "http://\(address.split(separator: "%").first.map(String.init) ?? address):\(port.rawValue)"))
                } else {
                    resolver.finish(nil)
                }
            case .failed, .cancelled:
                resolver.finish(nil)
            default:
                break
            }
        }
        connection.start(queue: .global())
        return try await resolver.wait(timeout: .seconds(5))
    }
}

/// Bridges the connection's state callback to `async`, finishing exactly once.
private final class Resolver: Sendable {
    /// The pending continuation and the result, guarded together.
    private let state = Mutex<(continuation: CheckedContinuation<URL, any Error>?, result: URL??)>((nil, nil))

    /// Records the result (first call wins) and resumes a waiting caller.
    func finish(_ url: URL?) {
        let continuation: CheckedContinuation<URL, any Error>? = state.withLock { state in
            guard state.result == nil else { return nil }
            state.result = .some(url)
            defer { state.continuation = nil }
            return state.continuation
        }
        resume(continuation, with: url)
    }

    /// Resumes a continuation with a URL or the unresolvable error.
    private func resume(_ continuation: CheckedContinuation<URL, any Error>?, with url: URL?) {
        if let url { continuation?.resume(returning: url) } else { continuation?.resume(throwing: DiscoveryError.unresolvable) }
    }

    /// Waits for the result, failing after `timeout`.
    func wait(timeout: Duration) async throws -> URL {
        let timer = Task { [self] in
            try? await Task.sleep(for: timeout)
            finish(nil)
        }
        defer { timer.cancel() }
        return try await withCheckedThrowingContinuation { continuation in
            let ready: URL?? = state.withLock { state in
                if let result = state.result { return result }
                state.continuation = continuation
                return nil
            }
            if let ready { resume(continuation, with: ready) }
        }
    }
}
