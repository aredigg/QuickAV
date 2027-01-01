import AVFoundation
import MediaPlayer
import QuickAVKit
import SwiftUI

/// Plays music: a queue of tracks with shuffle and repeat, background audio, and the
/// system's Now Playing controls (lock screen, Control Center, Siri Remote, media keys).
@MainActor
@Observable
final class MusicPlayer {
    /// The queue: order, current track, repeat and shuffle.
    private(set) var queue = PlayQueue([], startingAt: nil)
    /// Whether audio is playing (or about to, while buffering), as the player reports it:
    /// pauses by the system (calls, headphones removed, Siri) and stalls show up here too.
    private(set) var isPlaying = false
    /// Where the current track is, in seconds (updated twice a second).
    private(set) var position: Double = 0
    /// The app's own volume, 0…1 (the Mac's volume slider; iPhone and iPad use the
    /// system volume).
    var volume: Float = 1 {
        didSet { player.volume = volume }
    }
    /// The current track.
    var current: Item? { queue.current }
    /// The repeat mode.
    var repeatMode: PlayQueue.Repeat { queue.repeatMode }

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
    /// Follows the position.
    @ObservationIgnored private var timeObserver: Any?
    #if canImport(UIKit)
    /// The current track's artwork for Now Playing, once loaded (the system asks for it).
    @ObservationIgnored private var artwork: (track: Int, artwork: MPMediaItemArtwork)?
    #endif

    /// Creates the player and starts following its state.
    init() {
        statusObservation = player.observe(\.timeControlStatus, options: [.new]) { [weak self] player, _ in
            let playing = player.timeControlStatus != .paused
            Task { @MainActor in self?.playbackChanged(playing: playing) }
        }
        timeObserver = player.addPeriodicTimeObserver(forInterval: CMTime(value: 1, timescale: 2), queue: .main) { [weak self] time in
            MainActor.assumeIsolated { self?.position = time.seconds.isFinite ? time.seconds : 0 }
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
        let shuffled = queue.isShuffled
        let repeatMode = queue.repeatMode
        queue = PlayQueue(tracks.filter { $0.playable != false }, startingAt: tracks[safe: start]?.id)
        // Shuffle and repeat stay as chosen.
        queue.repeatMode = repeatMode
        queue.setShuffle(shuffled)
        registerCommands()
        Task {
            await activatePlaybackAudio(for: .music)
            load()
        }
    }

    /// Loads and plays the current track.
    private func load() {
        guard let track = current, let client = model?.client else { stop(); return }
        position = 0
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
            await loadArtwork(of: track, client: client)
        }
    }

    /// Loads a track's artwork for Now Playing; it shows once loaded, if the track still
    /// plays. The music screen shows the same picture, so the cache loads it once.
    private func loadArtwork(of track: Item, client: APIClient) async {
        #if canImport(UIKit)
        guard artwork?.track != track.id else { return }
        guard let image = await ArtworkCache.shared.image(for: client.artworkURL(item: track.id), headers: await client.playbackHeaders(), size: .large),
              current?.id == track.id else { return }
        artwork = (track.id, Self.nowPlayingArtwork(UIImage(cgImage: image)))
        updateNowPlaying()
        #endif
    }

    #if canImport(UIKit)
    /// Artwork for Now Playing. Made away from the main actor: the system asks for the
    /// picture on a queue of its own, and a closure made on the main actor would stop the
    /// app there (Swift checks the actor a closure belongs to when it runs).
    private nonisolated static func nowPlayingArtwork(_ image: UIImage) -> MPMediaItemArtwork {
        MPMediaItemArtwork(boundsSize: image.size) { _ in image }
    }
    #endif

    /// Advances after a track ends, following the repeat mode; at the end of the queue the
    /// player stops by itself.
    private func trackEnded() {
        if queue.advance() { load() }
    }

    /// Off → all → one → off.
    func cycleRepeat() {
        queue.cycleRepeat()
    }

    /// Turns shuffle on (the playing track stays, the rest are mixed) or off.
    func setShuffle(_ on: Bool) {
        queue.setShuffle(on)
    }

    /// Whether shuffle is on.
    var isShuffled: Bool { queue.isShuffled }

    /// Moves to a position in the current track.
    func seek(to seconds: Double) {
        position = seconds
        player.seek(to: CMTime(seconds: seconds, preferredTimescale: 600))
        updateNowPlaying()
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
        guard current != nil else { return }
        queue.next()
        load()
    }

    /// Restarts the track, or goes to the previous one when near the start.
    func previous() {
        if player.currentTime().seconds > 3 || queue.index == 0 {
            seek(to: 0)
        } else {
            queue.back()
            load()
        }
    }

    /// Stops and clears the queue.
    func stop() {
        player.pause()
        player.replaceCurrentItem(with: nil)
        // Shuffle and repeat stay as chosen for the next queue.
        let (shuffled, repeatMode) = (queue.isShuffled, queue.repeatMode)
        queue = PlayQueue([], startingAt: nil)
        queue.repeatMode = repeatMode
        queue.setShuffle(shuffled)
        isPlaying = false
        position = 0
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
        #if canImport(UIKit)
        if let artwork, artwork.track == track.id { info[MPMediaItemPropertyArtwork] = artwork.artwork }
        #endif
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
