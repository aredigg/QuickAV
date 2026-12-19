import AVFoundation
import MediaPlayer
import QuickAVKit
import SwiftUI

/// Plays music: a queue of tracks with shuffle and repeat, background audio, and the
/// system's Now Playing controls (lock screen, Control Center, Siri Remote, media keys).
@MainActor
@Observable
final class MusicPlayer {
    /// How the queue repeats.
    enum RepeatMode {
        /// Stop at the end.
        case off
        /// Start the queue again.
        case all
        /// Repeat the current track.
        case one
    }

    /// The queue.
    private(set) var queue: [Item] = []
    /// The index of the current track.
    private(set) var index = 0
    /// Whether audio is playing (or about to, while buffering), as the player reports it:
    /// pauses by the system (calls, headphones removed, Siri) and stalls show up here too.
    private(set) var isPlaying = false
    /// The repeat mode.
    var repeatMode = RepeatMode.off
    /// The current track.
    var current: Item? { queue.indices.contains(index) ? queue[index] : nil }

    /// The player.
    @ObservationIgnored private let player = AVPlayer()
    /// The server connection (for URLs and headers).
    @ObservationIgnored private var model: AppModel?
    /// The end-of-track observer.
    @ObservationIgnored private var endObserver: (any NSObjectProtocol)?
    /// Whether the remote commands are registered.
    @ObservationIgnored private var commandsRegistered = false
    /// Follows the player's play/pause state.
    @ObservationIgnored private var statusObservation: NSKeyValueObservation?

    /// Creates the player and starts following its state.
    init() {
        statusObservation = player.observe(\.timeControlStatus, options: [.new]) { [weak self] player, _ in
            let playing = player.timeControlStatus != .paused
            Task { @MainActor in self?.playbackChanged(playing: playing) }
        }
    }

    /// Mutes or unmutes the music (the app's mute button).
    func setMuted(_ muted: Bool) {
        player.isMuted = muted
    }

    /// Takes over the player's state.
    private func playbackChanged(playing: Bool) {
        guard isPlaying != playing else { return }
        isPlaying = playing
        updateNowPlaying()
    }

    /// Plays `tracks` starting at `start`.
    func play(_ tracks: [Item], from start: Int, model: AppModel) {
        self.model = model
        // One thing plays at a time: a video going on in Home's tile ends.
        NowPlaying.shared.end()
        queue = tracks.filter { $0.playable != false }
        index = queue.firstIndex { $0.id == tracks[safe: start]?.id } ?? 0
        registerCommands()
        Task {
            await activatePlaybackAudio(for: .music)
            load()
        }
    }

    /// Loads and plays the current track.
    private func load() {
        guard let track = current, let client = model?.client else { stop(); return }
        Task { [weak self] in
            let item = playerItem(url: client.streamURL(item: track.id), headers: await client.playbackHeaders())
            guard let self else { return }
            if let endObserver { NotificationCenter.default.removeObserver(endObserver) }
            endObserver = NotificationCenter.default.addObserver(forName: AVPlayerItem.didPlayToEndTimeNotification, object: item, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { self?.trackEnded() }
            }
            player.replaceCurrentItem(with: item)
            player.play()
            updateNowPlaying()
        }
    }

    /// Advances after a track ends, following the repeat mode.
    private func trackEnded() {
        switch repeatMode {
        case .one: load()
        case .all: index = (index + 1) % max(queue.count, 1); load()
        case .off: if index + 1 < queue.count { index += 1; load() }  // Otherwise the player stops by itself.
        }
    }

    /// Pauses or resumes; after the end of the queue, plays the track again.
    func togglePlay() {
        if isPlaying {
            player.pause()
        } else {
            if let item = player.currentItem, item.currentTime() >= item.duration { player.seek(to: .zero) }
            player.play()
        }
    }

    /// Plays the next track.
    func next() {
        guard !queue.isEmpty else { return }
        index = (index + 1) % queue.count
        load()
    }

    /// Restarts the track, or goes to the previous one when near the start.
    func previous() {
        if player.currentTime().seconds > 3 || index == 0 {
            player.seek(to: .zero)
        } else {
            index -= 1
            load()
        }
    }

    /// Stops and clears the queue.
    func stop() {
        player.pause()
        player.replaceCurrentItem(with: nil)
        queue = []
        isPlaying = false
        MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
    }

    /// Publishes the current track to the system's Now Playing display.
    private func updateNowPlaying() {
        guard let track = current else { return }
        var info: [String: Any] = [
            MPMediaItemPropertyTitle: track.title,
            MPNowPlayingInfoPropertyElapsedPlaybackTime: player.currentTime().seconds.isFinite ? player.currentTime().seconds : 0,
            MPNowPlayingInfoPropertyPlaybackRate: isPlaying ? 1.0 : 0.0,
        ]
        if let artist = track.artist { info[MPMediaItemPropertyArtist] = artist }
        if let album = track.album { info[MPMediaItemPropertyAlbumTitle] = album }
        if let duration = track.durationSeconds { info[MPMediaItemPropertyPlaybackDuration] = duration }
        MPNowPlayingInfoCenter.default().nowPlayingInfo = info
    }

    /// Connects the system's remote commands to the player once.
    private func registerCommands() {
        guard !commandsRegistered else { return }
        commandsRegistered = true
        let center = MPRemoteCommandCenter.shared()
        center.togglePlayPauseCommand.addTarget { [weak self] _ in
            MainActor.assumeIsolated { self?.togglePlay() }
            return .success
        }
        center.playCommand.addTarget { [weak self] _ in
            MainActor.assumeIsolated { if self?.isPlaying == false { self?.togglePlay() } }
            return .success
        }
        center.pauseCommand.addTarget { [weak self] _ in
            MainActor.assumeIsolated { if self?.isPlaying == true { self?.togglePlay() } }
            return .success
        }
        center.nextTrackCommand.addTarget { [weak self] _ in
            MainActor.assumeIsolated { self?.next() }
            return .success
        }
        center.previousTrackCommand.addTarget { [weak self] _ in
            MainActor.assumeIsolated { self?.previous() }
            return .success
        }
    }
}

extension Array {
    /// The element at `index`, or `nil` when out of range.
    subscript(safe index: Int) -> Element? {
        indices.contains(index) ? self[index] : nil
    }
}

/// A compact bar showing the current track with play/pause, next and close.
struct MiniPlayer: View {
    /// The music player.
    @Environment(MusicPlayer.self) private var player

    /// Artwork, title and controls.
    var body: some View {
        if let track = player.current {
            HStack(spacing: 12) {
                ArtworkView(item: track.id, placeholder: "music.note")
                    .frame(width: 44, height: 44)
                    .clipShape(RoundedRectangle(cornerRadius: 6))
                VStack(alignment: .leading) {
                    Text(track.title).font(.headline).lineLimit(1)
                    Text(track.artist ?? "").font(.caption).foregroundStyle(.secondary).lineLimit(1)
                }
                Spacer()
                Button(player.isPlaying ? "Pause" : "Play", systemImage: player.isPlaying ? "pause.fill" : "play.fill") { player.togglePlay() }
                    .accessibilityIdentifier("miniPlayer.playPause")
                Button("Next", systemImage: "forward.fill") { player.next() }
                Button("Repeat", systemImage: player.repeatMode == .one ? "repeat.1" : "repeat") {
                    player.repeatMode = switch player.repeatMode { case .off: .all; case .all: .one; case .one: .off }
                }
                .foregroundStyle(player.repeatMode == .off ? .secondary : .primary)
                Button("Close", systemImage: "xmark") { player.stop() }
            }
            .labelStyle(.iconOnly)
            .buttonStyle(.borderless)
            .padding(10)
            .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 12))
            .frame(maxWidth: 700)
        }
    }
}
