import AVFoundation
import Foundation

/// Asks AVFoundation which codec strings this device can play (decision Q-CAP-4).
///
/// The server lists the exact codec strings of its library (profile, level and tier
/// included); each is checked with `AVURLAsset.isPlayableExtendedMIMEType`, which answers
/// for the actual decoders of this device — an Apple TV and an iPhone give different
/// answers for an 8K HEVC level 6.1 stream.
public struct CapabilityProbe: Sendable {
    /// Subtitle formats AVFoundation renders in MP4, although the MIME check does not
    /// report them.
    public static let subtitleCodecs: Set<String> = ["tx3g", "wvtt"]

    /// Creates a probe.
    public init() {}

    /// Whether this device can play a codec string.
    public func canPlay(_ codec: String) -> Bool {
        if Self.subtitleCodecs.contains(codec) { return true }
        let video = "video/mp4; codecs=\"\(codec)\""
        let audio = "audio/mp4; codecs=\"\(codec)\""
        return AVURLAsset.isPlayableExtendedMIMEType(video) || AVURLAsset.isPlayableExtendedMIMEType(audio)
    }

    /// The capabilities to register for a server's codec list.
    public func capabilities(for codecs: [String]) -> Capabilities {
        Capabilities(codecs: codecs.filter(canPlay))
    }
}

/// Registers what ``CapabilityProbe`` finds, with the given client description.
public struct ProbingSessionProvider: SessionProvider {
    /// Who this client is.
    public let client: ClientInfo
    /// The probe.
    private let probe = CapabilityProbe()

    /// Creates a provider.
    public init(client: ClientInfo) {
        self.client = client
    }

    /// Probes the codec list and returns the registration.
    public func registration(for codecs: [String]) async -> SessionRequest {
        var client = client
        client.network = await network()
        return SessionRequest(client: client, capabilities: probe.capabilities(for: codecs))
    }

    /// The network the device is on now.
    public func network() async -> NetworkKind { await .current() }
}
