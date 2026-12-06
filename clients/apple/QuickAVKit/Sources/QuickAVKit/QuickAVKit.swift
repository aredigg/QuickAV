/// QuickAVKit — the shared core of the QuickAV apps for macOS, iOS, iPadOS and tvOS.
///
/// - ``APIClient`` talks to a `quickavd` server: browsing, details, streaming URLs,
///   profiles, state and PIN unlocking, with automatic capability-session renewal.
/// - ``EventStream`` follows the server's Server-Sent Events change feed.
/// - ``ServerDiscovery`` finds servers with Bonjour (`_quickav._tcp`).
/// - ``CapabilityProbe`` asks AVFoundation which of the library's codec strings this
///   device can play.
/// - ``ServerStore`` and ``KeychainStore`` remember servers, profiles and unlock tokens.
///
/// The JSON contract is `protocol/openapi.yaml`; the tests decode the server's golden
/// responses in `protocol/fixtures/`.
public enum QuickAVKitInfo {
    /// The API version this client speaks.
    public static let apiVersion = 1
    /// The Bonjour service type of QuickAV servers.
    public static let serviceType = "_quickav._tcp"
}
