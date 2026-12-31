import AVFoundation
import Testing
@testable import QuickAVKit

/// Playing real video from a real server: what someone watching would notice. One at a time,
/// since a video that starts waits for the one before it.
@MainActor
@Suite(.serialized, .enabled(if: FileManager.default.isExecutableFile(atPath: serverBinary.path)))
struct VideoPlaybackTests {
    /// Waits until `condition` holds.
    private func wait(_ what: Comment, seconds: Double = 10, until condition: () -> Bool) async throws {
        let deadline = ContinuousClock.now + .seconds(seconds)
        while !condition() {
            try #require(ContinuousClock.now < deadline, what)
            try await Task.sleep(for: .milliseconds(5))
        }
    }

    /// A playback of the 12-second clip. Its tone is too faint to hear; muting instead would
    /// stop the player from decoding sound at all.
    private func playback(_ server: RunningServer, start: Double = 0, prepare: @escaping @MainActor (AVPlayerItem) -> Void = { _ in }, screenReady: @escaping @MainActor () async -> Void = {}) async throws -> VideoPlayback {
        let client = APIClient(baseURL: server.url)
        let clip = try #require(try await client.items(in: .standalone).first)
        let playback = VideoPlayback(url: client.streamURL(item: clip.id), headers: await client.playbackHeaders(), start: start, prepare: prepare, screenReady: screenReady)
        return playback
    }

    /// Nothing moves before the saved position is reached and the screen is ready; then the
    /// sound comes up from silence.
    @Test func startsAtTheSavedPositionAndFadesIn() async throws {
        let server = try await RunningServer(fixtures: ["playback_12s.mp4"])
        defer { server.stop() }
        /// What the player was doing when the screen became ready.
        @MainActor final class Seen { var playback: VideoPlayback?; var position = -1.0; var rate: Float = -1 }
        let seen = Seen()
        let playback = try await playback(server, start: 5) {
            _ in
        } screenReady: {
            try? await Task.sleep(for: .milliseconds(300))
            seen.position = seen.playback?.player.currentTime().seconds ?? -1
            seen.rate = seen.playback?.player.rate ?? -1
        }
        seen.playback = playback
        playback.begin()
        try await wait("starts") { playback.phase == .started }
        #expect(abs(seen.position - 5) < 0.1)
        #expect(seen.rate == 0)
        #expect(playback.player.volume == 0)
        try await wait("full volume") { playback.player.volume == 1 }
        #expect(playback.player.currentTime().seconds >= 5)
        playback.stop()
        await VideoPlayback.settle()
    }

    /// The whole clip has sound, it fades out at its end, and the end is reported so the
    /// player closes.
    @Test func soundLastsToTheEndAndTheEndIsReported() async throws {
        let server = try await RunningServer(fixtures: ["playback_12s.mp4"])
        defer { server.stop() }
        let playback = try await playback(server)
        let meter = SoundMeter()
        playback.meter = meter
        playback.begin()
        try await wait("starts") { playback.phase == .started }
        // The longest time without new sound, while the video plays.
        var last = ContinuousClock.now, longestGap = Duration.zero, frames = 0
        try await wait("finishes", seconds: 20) {
            let reading = meter.read()
            if reading.loudest > 0.0003 { last = .now }
            frames = reading.frames
            if let position = playback.player.currentItem?.currentTime().seconds, position > 1, position < 10 {
                longestGap = max(longestGap, ContinuousClock.now - last)
            }
            return playback.phase == .finished
        }
        #expect(longestGap < .seconds(1.5), "sound missing for \(longestGap)")
        #expect(frames > 11 * 44_100, "sound to the end")
        #expect(playback.player.volume < 0.05)
        playback.stop()
        await VideoPlayback.settle()
        #expect(playback.player.currentItem == nil)
    }

    /// Closing one video and starting another: the first fades out and is released before
    /// the second starts, so they are never heard together and nothing is left behind.
    @Test func theNextVideoWaitsForThePreviousOne() async throws {
        let server = try await RunningServer(fixtures: ["playback_12s.mp4"])
        defer { server.stop() }
        let first = try await playback(server), second = try await playback(server, start: 3)
        first.begin()
        try await wait("the first plays") { first.player.volume == 1 && first.player.currentTime().seconds > 1 }
        first.stop()
        second.begin()
        var volumes: [Float] = []
        try await wait("the second starts") {
            volumes.append(first.player.volume)
            if second.player.currentItem != nil { #expect(first.player.currentItem == nil) }
            return second.phase == .started
        }
        #expect(volumes.contains { $0 > 0.1 && $0 < 0.9 }, "faded rather than cut")
        #expect(first.player.currentItem == nil)
        second.stop()
        await VideoPlayback.settle()
    }

    /// Going back during the fade before the end brings the sound back.
    @Test func goingBackNearTheEndBringsTheSoundBack() async throws {
        let server = try await RunningServer(fixtures: ["playback_12s.mp4"])
        defer { server.stop() }
        let playback = try await playback(server, start: 10)
        playback.begin()
        try await wait("fading out") { playback.player.currentTime().seconds > 11.3 && playback.player.volume < 0.8 }
        await playback.player.seek(to: CMTime(seconds: 4, preferredTimescale: 600))
        try await wait("full volume again") { playback.player.volume == 1 }
        #expect(playback.phase == .started)
        playback.stop()
        await VideoPlayback.settle()
    }

    /// Closing while the video still loads never starts it.
    @Test func closingWhileLoadingNeverPlays() async throws {
        let server = try await RunningServer(fixtures: ["playback_12s.mp4"])
        defer { server.stop() }
        let playback = try await playback(server) { _ in } screenReady: { try? await Task.sleep(for: .milliseconds(500)) }
        playback.begin()
        try await wait("loading") { playback.player.currentItem != nil }
        playback.stop()
        try await Task.sleep(for: .seconds(1))
        #expect(playback.phase == .stopped)
        #expect(playback.player.rate == 0)
        #expect(playback.player.currentItem == nil)
    }

    /// A stream that cannot be played is reported, not waited for forever.
    @Test func unplayableStreamsFail() async throws {
        let playback = VideoPlayback(url: URL(string: "http://127.0.0.1:9/none")!, headers: [:])
        playback.begin()
        try await wait("fails") { playback.phase == .failed }
        playback.stop()
        await VideoPlayback.settle()
    }
}
