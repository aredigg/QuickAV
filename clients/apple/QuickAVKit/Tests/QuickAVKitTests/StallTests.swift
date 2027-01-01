import AVFoundation
import Network
import Synchronization
import Testing
@testable import QuickAVKit

/// Videos that do not play smoothly: they go on in segments, and the server is told.
@MainActor
@Suite(.serialized, .enabled(if: FileManager.default.isExecutableFile(atPath: serverBinary.path)))
struct StallTests {
    /// Waits until `condition` holds.
    private func wait(_ what: Comment, until condition: () -> Bool) async throws {
        let deadline = ContinuousClock.now + .seconds(10)
        while !condition() {
            try #require(ContinuousClock.now < deadline, what)
            try await Task.sleep(for: .milliseconds(10))
        }
    }

    /// Says, as the player does, that an item had to wait for data.
    private func stall(_ item: AVPlayerItem) {
        NotificationCenter.default.post(name: AVPlayerItem.playbackStalledNotification, object: item)
    }

    /// The address an item plays from.
    private func address(_ item: AVPlayerItem?) -> String? { (item?.asset as? AVURLAsset)?.url.lastPathComponent }

    /// After a stall the video goes on in segments where it was, with the chosen sound and
    /// subtitles. Another stall changes nothing. Each part is reported.
    @Test func goesOnInSegments() async throws {
        let server = try await RunningServer(fixtures: ["hls_h264.m4v"])
        defer { server.discard() }
        let client = APIClient(baseURL: server.url)
        let video = try #require(try await client.items(in: .standalone).first)
        var reports: [PlaybackReport] = []
        let playback = VideoPlayback(stream: await client.video(item: video.id), start: 4, prepare: {
            $0.add(AVPlayerItemVideoOutput(pixelBufferAttributes: CVPixelBufferAttributes()))
        }, report: { reports.append($0) })
        playback.begin()
        try await wait("starts") { playback.phase == .started }
        let player = playback.player, file = try #require(player.currentItem)
        #expect(address(file) == "stream")
        let sounds = try #require(try await file.asset.loadMediaSelectionGroup(for: .audible))
        let subtitles = try #require(try await file.asset.loadMediaSelectionGroup(for: .legible))
        file.select(sounds.options[2], in: sounds)
        file.select(subtitles.options[1], in: subtitles)
        let start = player.currentTime().seconds
        try await wait("plays") { player.currentTime().seconds > start + 1.5 }

        let before = player.currentTime().seconds
        stall(file)
        #expect(playback.phase == .loading)
        try await wait("goes on") { playback.phase == .started }
        let item = try #require(player.currentItem)
        #expect(address(item) == "main.m3u8")
        #expect(abs(player.currentTime().seconds - before) < 0.3, "\(before), \(player.currentTime().seconds)")
        for (kind, number) in [(AVMediaCharacteristic.audible, 2), (.legible, 1)] {
            let group = try #require(try await item.asset.loadMediaSelectionGroup(for: kind))
            #expect(item.currentMediaSelection.selectedMediaOption(in: group) == group.options[number])
        }
        try await wait("plays on, and is heard") { player.currentTime().seconds > before + 1.2 && player.volume == 1 }

        stall(item)
        #expect(playback.phase == .started)
        #expect(player.currentItem === item)
        playback.stop()
        await VideoPlayback.settle()
        #expect(reports.map(\.segments) == [false, true])
        #expect(reports.map(\.stalls) == [1, 1])
        #expect(reports.allSatisfy { $0.seconds >= 1 && $0.seconds < 5 }, "\(reports)")
    }

    /// Waiting just after the user jumped is no stall, and a smooth video reports none.
    @Test func jumpsAreNoStalls() async throws {
        let server = try await RunningServer(fixtures: ["playback_12s.mp4"])
        defer { server.discard() }
        let client = APIClient(baseURL: server.url)
        let video = try #require(try await client.items(in: .standalone).first)
        var reports: [PlaybackReport] = []
        let playback = VideoPlayback(stream: await client.video(item: video.id), report: { reports.append($0) })
        playback.begin()
        try await wait("starts") { playback.phase == .started }
        let item = try #require(playback.player.currentItem)
        await playback.player.seek(to: CMTime(seconds: 9, preferredTimescale: 600), toleranceBefore: .zero, toleranceAfter: .zero)
        try await Task.sleep(for: .milliseconds(100))
        stall(item)
        #expect(playback.phase == .started)
        #expect(playback.player.currentItem === item)
        try await wait("ends") { playback.phase == .finished }
        playback.stop()
        await VideoPlayback.settle()
        #expect(reports.count == 1, "the end and closing report once")
        #expect(reports.first?.stalls == 0 && reports.first?.segments == false)
    }

    /// The handshake says which device this is and on what network, and is made again when
    /// that changed; the server takes the reports.
    @Test func handshakesAgainOnAnotherNetwork() async throws {
        /// A provider whose network can be changed.
        final class Moving: SessionProvider {
            /// The network now.
            let now = Mutex(NetworkKind.wifi)
            /// The networks registered.
            let registered = Mutex<[NetworkKind]>([])

            /// Registers on the current network.
            func registration(for codecs: [String]) async -> SessionRequest {
                var client = ClientInfo(name: "Phone", platform: "test", appVersion: "1", device: "phone")
                client.network = await network()
                registered.withLock { $0.append(client.network) }
                return SessionRequest(client: client, capabilities: Capabilities(codecs: codecs))
            }

            /// The network now.
            func network() async -> NetworkKind { now.withLock { $0 } }
        }
        let server = try await RunningServer(fixtures: ["playback_12s.mp4"])
        defer { server.discard() }
        let provider = Moving()
        let client = APIClient(baseURL: server.url, provider: provider)
        let video = try #require(try await client.items(in: .standalone).first)
        _ = await client.video(item: video.id)
        #expect(provider.registered.withLock { $0 } == [.wifi])
        try await client.report(PlaybackReport(seconds: 90, stalls: 1, segments: false), item: video.id)
        provider.now.withLock { $0 = .mobile }
        _ = await client.video(item: video.id)
        _ = await client.video(item: video.id)
        #expect(provider.registered.withLock { $0 } == [.wifi, .mobile])
    }

    /// The preferred known kind of network counts; a VPN on top of it does not.
    @Test func networkKinds() async {
        #expect(NetworkKind([.wiredEthernet, .wifi]) == .wired)
        #expect(NetworkKind([.other, .cellular]) == .mobile)
        #expect(NetworkKind([.wifi, .cellular]) == .wifi)
        #expect(NetworkKind([]) == .other)
        #expect(await NetworkKind.current() != .mobile)
    }

    /// The device's ID is made once.
    @Test func deviceIDStays() throws {
        let suite = "StallTests-\(UUID().uuidString)"
        let defaults = try #require(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let id = ClientInfo.deviceID(in: defaults)
        #expect(id.count == 36)
        #expect(ClientInfo.deviceID(in: defaults) == id)
    }
}
