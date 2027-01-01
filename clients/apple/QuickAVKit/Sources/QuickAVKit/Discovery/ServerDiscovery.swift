import Foundation
import Network
import Observation

/// A server found with Bonjour.
public struct DiscoveredServer: Sendable, Hashable, Identifiable {
    /// The server's stable ID from its TXT record (`id=`), or the instance name.
    public let id: String
    /// The name the server announces.
    public let name: String
    /// The Bonjour endpoint, to be resolved before use.
    public let endpoint: NWEndpoint
    /// The networks it was found on (a Mac can be on cable and Wi-Fi at once).
    public let interfaces: [NWInterface]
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
    /// The browsing in progress.
    @ObservationIgnored private var browsing: Task<Void, Never>?

    /// Creates a discovery object; call ``start()`` to browse.
    public init() {}

    /// Starts browsing (again).
    public func start() {
        stop()
        browsing = Task { [weak self] in
            let browser = NetworkBrowser(for: .bonjour(QuickAVKitInfo.serviceType, includeTxtRecord: true))
            try? await browser.run { @MainActor found in
                self?.servers = found.map(Self.server).sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
            }
        }
    }

    /// Stops browsing.
    public func stop() {
        browsing?.cancel()
        browsing = nil
    }

    /// The server behind a Bonjour service, with the ID from its TXT record.
    nonisolated private static func server(_ found: Bonjour.Endpoint) -> DiscoveredServer {
        DiscoveredServer(id: found.txtRecord["id"] ?? found.name, name: found.name, endpoint: found.nwEndpoint, interfaces: found.result.interfaces)
    }

    /// Resolves a discovered server to its base URL (`http://ipv4:port`) by connecting to
    /// the service once.
    ///
    /// Every network it was found on is tried at once, and the first that connects wins:
    /// left to choose, the system may pick a network where the server is heard but cannot
    /// be reached, and stay with it.
    ///
    /// - Throws: ``DiscoveryError/unresolvable`` when the service cannot be reached within
    ///   five seconds.
    nonisolated public static func resolve(_ server: DiscoveredServer) async throws -> URL {
        try await withThrowingTaskGroup(of: URL?.self) { group in
            let networks: [NWInterface?] = server.interfaces.isEmpty ? [nil] : server.interfaces
            for network in networks {
                group.addTask { try? await address(of: server.endpoint, on: network) }
            }
            group.addTask {
                try await Task.sleep(for: .seconds(5))
                throw DiscoveryError.unresolvable
            }
            defer { group.cancelAll() }
            for try await case let url? in group { return url }
            throw DiscoveryError.unresolvable
        }
    }

    /// Connects to a service on one network, or any, and returns the address it has there.
    /// Waits until that succeeds or the task is cancelled.
    nonisolated private static func address(of endpoint: NWEndpoint, on network: NWInterface?) async throws -> URL? {
        let parameters = NWParameters.tcp
        parameters.requiredInterface = network
        let connection = NetworkConnection(to: endpoint, using: .parameters(initialParameters: parameters) { TCP { IP().version(.v4) } })
        // This starts the connection.
        _ = try await connection.establishmentReport()
        guard case .hostPort(.ipv4(let host), let port) = connection.currentPath?.remoteEndpoint,
              // Without the interface ("10.0.0.2%en0").
              let address = "\(host)".split(separator: "%").first else { return nil }
        return URL(string: "http://\(address):\(port.rawValue)")
    }
}
