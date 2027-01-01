import Foundation
import NowPlaying
import Testing
@testable import QuickAVKit

/// Playing a queue from a real server, and what the system's Now Playing controls show and
/// do meanwhile. One at a time: an app has one Now Playing session.
@MainActor
@Suite(.serialized, .enabled(if: FileManager.default.isExecutableFile(atPath: serverBinary.path)))
struct MusicPlaybackTests {
    /// A server with a 12-second clip and a half-second track, the app connected to it, and
    /// a player.
    @MainActor private final class Fixture {
        /// The server.
        let server: RunningServer
        /// The connected app.
        let model: AppModel
        /// The player.
        var player: MusicPlayback?
        /// The 12-second clip and the short music track.
        let clip: Item, track: Item

        /// Starts and connects everything.
        init() async throws {
            server = try await RunningServer(fixtures: ["playback_12s.mp4", "music_alac.m4a"])
            let suite = "quickav.tests.\(UUID().uuidString)"
            defer { UserDefaults().removePersistentDomain(forName: suite) }
            model = AppModel(clientInfo: ClientInfo(name: "Test", platform: "macOS", appVersion: "test"), store: ServerStore(suite: suite),
                             defaults: try #require(UserDefaults(suiteName: suite)))
            await model.connect(address: "127.0.0.1:\(server.url.port ?? 0)")
            let client = try #require(model.client)
            clip = try #require(try await client.items(in: .standalone).first)
            track = try #require(try await client.items(in: .music).first)
            let player = MusicPlayback()
            player.volume = 0.05
            self.player = player
        }

        /// The player, which must be there.
        var music: MusicPlayback { get throws { try #require(player) } }
    }

    /// Waits until `condition` holds.
    private func wait(_ what: Comment, seconds: Double = 10, until condition: () -> Bool) async throws {
        let deadline = ContinuousClock.now + .seconds(seconds)
        while !condition() {
            try #require(ContinuousClock.now < deadline, what)
            try await Task.sleep(for: .milliseconds(5))
        }
    }

    /// Whether the system was told that the music plays.
    private func plays(_ player: MusicPlayback) -> Bool { player.state == .playing() }

    /// The controls show the track while it plays, and are gone when the music is stopped.
    @Test func showsWhatPlays() async throws {
        let fixture = try await Fixture()
        defer { fixture.server.discard() }
        let music = try fixture.music
        #expect(music.nowPlaying == nil && music.snapshot == nil && music.session == nil)
        music.play([fixture.track, fixture.clip], from: 0, model: fixture.model)
        try await wait("the system takes the session") { music.session?.isApplicationPrimary == true }
        let content = try #require(music.nowPlaying)
        #expect(content.id == String(fixture.track.id))
        #expect(content.songTitle == fixture.track.title)
        #expect(content.artistName == fixture.track.artist)
        #expect(content.albumName == fixture.track.album)
        #expect(content.artwork != nil)
        guard case .finite(let seconds)? = content.duration else { Issue.record("no duration"); return }
        #expect(abs(seconds - 0.5) < 0.1)

        // The short track ends by itself: the next one plays and is shown.
        try await wait("the next track") { music.nowPlaying?.id == String(fixture.clip.id) && plays(music) }
        music.stop()
        #expect(music.nowPlaying == nil && music.snapshot == nil && music.session == nil && !music.isPlaying)
    }

    /// State and position follow pausing, seeking and resuming, wherever they come from.
    @Test func followsPauseAndPosition() async throws {
        let fixture = try await Fixture()
        defer { fixture.server.discard() }
        let music = try fixture.music
        music.play([fixture.clip], from: 0, model: fixture.model)
        try await wait("plays") { plays(music) && music.position >= 1 }
        music.togglePlay()
        try await wait("paused") { music.state == .paused }
        #expect(!music.isPlaying)
        music.seek(to: 6)
        #expect(music.mark.elapsed == 6 && abs(music.mark.time.timeIntervalSinceNow) < 1)
        music.togglePlay()
        try await wait("plays on from there") { plays(music) && music.position > 6.2 }
        #expect(music.position < 8)
        music.stop()
    }

    /// Every control does what it says; play while playing and pause while paused do
    /// nothing.
    @Test func controlsWork() async throws {
        let fixture = try await Fixture()
        defer { fixture.server.discard() }
        let music = try fixture.music
        let controls = NowPlayingMusic(player: music)
        #expect(controls.commands.count == 5)
        music.play([fixture.clip, fixture.track], from: 0, model: fixture.model)
        try await wait("plays") { plays(music) }
        controls.play()
        #expect(music.isPlaying)
        controls.pause()
        try await wait("paused") { !music.isPlaying }
        controls.pause()
        try await Task.sleep(for: .milliseconds(200))
        #expect(!music.isPlaying)
        controls.play()
        try await wait("plays again") { plays(music) }
        controls.next()
        #expect(music.current?.id == fixture.track.id)
        controls.previous()
        #expect(music.current?.id == fixture.clip.id)
        music.stop()
    }

    /// Without its owner (another server or profile was chosen) the music stops, although
    /// the system still had its controls.
    @Test func endsWithItsOwner() async throws {
        let fixture = try await Fixture()
        defer { fixture.server.discard() }
        weak let music = fixture.player
        fixture.player?.play([fixture.clip], from: 0, model: fixture.model)
        try await wait("plays") { music?.session != nil && music?.isPlaying == true }
        fixture.player = nil
        try await wait("released") { music == nil }
    }

    /// Locked music plays once unlocked.
    @Test func lockedMusicPlaysWhenUnlocked() async throws {
        let fixture = try await Fixture()
        defer { fixture.server.discard() }
        try fixture.server.admin("lock", "add", fixture.server.media.path)
        try fixture.server.admin("pin", "set", input: "2468\n2468\n")
        let client = try #require(fixture.model.client)
        _ = try await client.unlock(pin: "2468")
        let music = try fixture.music
        music.play([fixture.clip], from: 0, model: fixture.model)
        try await wait("plays") { plays(music) && music.position > 0.5 }
        music.stop()
    }
}
