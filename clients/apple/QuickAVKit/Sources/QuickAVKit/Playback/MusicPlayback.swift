import AVFoundation
import NowPlaying
import Observation
import os

/// Plays music: a queue of tracks with shuffle and repeat, background audio, and the
/// system's Now Playing controls (lock screen, Control Center, Siri Remote, media keys).
@MainActor
@Observable
public final class MusicPlayback {
    /// The queue: order, current track, repeat and shuffle.
    public private(set) var queue = PlayQueue([], startingAt: nil)
    /// What the player does, as it reports it: pauses by the system (calls, headphones
    /// removed, Siri) and stalls show up here too.
    private var status = AVPlayer.TimeControlStatus.paused
    /// Whether audio is playing, or about to (while buffering).
    public var isPlaying: Bool { status != .paused }
    /// Where the current track is, in seconds (updated twice a second).
    public private(set) var position: Double = 0
    /// The app's own volume, 0…1 (the Mac's volume slider; iPhone and iPad use the
    /// system volume).
    public var volume: Float = 1 {
        didSet { player.volume = volume }
    }
    /// The current track.
    public var current: Item? { queue.current }
    /// The repeat mode.
    public var repeatMode: PlayQueue.Repeat { queue.repeatMode }

    /// The position when it last changed otherwise than by playing on, and when that was;
    /// the system counts on from there.
    private(set) var mark = (elapsed: 0.0, time: Date.now)

    /// The player.
    @ObservationIgnored private let player = ObservablePlayer.make()
    /// The server connection (for streams and artwork).
    @ObservationIgnored private var model: AppModel?
    /// The end-of-track observer.
    @ObservationIgnored private var endObserver: (any NSObjectProtocol)?
    /// Follows the player's play/pause state.
    @ObservationIgnored private var following: Task<Void, Never>?
    /// Follows the position.
    @ObservationIgnored private var timeObserver: Any?
    /// The system's Now Playing controls, while there is a queue.
    @ObservationIgnored private(set) var session: MediaSession<NowPlayingMusic>?

    /// Creates the player and starts following its state.
    public init() {
        following = Task { [weak self, player] in
            for await status in Observations({ player.timeControlStatus }) { self?.statusChanged(status) }
        }
        timeObserver = player.addPeriodicTimeObserver(forInterval: CMTime(value: 1, timescale: 2), queue: .main) { [weak self] time in
            MainActor.assumeIsolated { self?.position = time.seconds.isFinite ? time.seconds : 0 }
        }
    }

    /// Without its owner, the music stops.
    isolated deinit {
        following?.cancel()
        player.pause()
        if let timeObserver { player.removeTimeObserver(timeObserver) }
        if let endObserver { NotificationCenter.default.removeObserver(endObserver) }
    }

    /// Mutes or unmutes the music (the app's mute button).
    public func setMuted(_ muted: Bool) {
        player.isMuted = muted
    }

    /// Takes over the player's state.
    private func statusChanged(_ status: AVPlayer.TimeControlStatus) {
        guard self.status != status else { return }
        self.status = status
        markPosition()
    }

    /// Tells the system where the track is now.
    private func markPosition() {
        let elapsed = player.currentTime().seconds
        mark = (elapsed.isFinite ? elapsed : 0, .now)
    }

    /// Plays `tracks` starting at `start`.
    public func play(_ tracks: [Item], from start: Int, model: AppModel) {
        self.model = model
        let shuffled = queue.isShuffled
        let repeatMode = queue.repeatMode
        queue = PlayQueue(tracks.filter { $0.playable != false }, startingAt: tracks[safe: start]?.id)
        // Shuffle and repeat stay as chosen.
        queue.repeatMode = repeatMode
        queue.setShuffle(shuffled)
        Task {
            await activatePlaybackAudio(for: .music)
            load()
        }
    }

    /// Loads and plays the current track.
    private func load() {
        guard let track = current, let client = model?.client else { stop(); return }
        position = 0
        mark = (0, .now)
        Task { [weak self] in
            let item = AVPlayerItem(asset: await client.stream(item: track.id).asset())
            // Another track may have been chosen meanwhile.
            guard let self, current?.id == track.id else { return }
            if let endObserver { NotificationCenter.default.removeObserver(endObserver) }
            endObserver = NotificationCenter.default.addObserver(forName: AVPlayerItem.didPlayToEndTimeNotification, object: item, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { self?.trackEnded() }
            }
            player.replaceCurrentItem(with: item)
            player.play()
            await publish()
        }
    }

    /// Shows the music in the system's Now Playing controls, which follow it from then on.
    private func publish() async {
        let session = session ?? MediaSession(NowPlayingMusic(player: self))
        self.session = session
        guard !session.isApplicationPrimary else { return }
        do {
            try await session.requestToBecomeApplicationPrimary()
        } catch {
            VideoPlayback.log.error("Now Playing: \(error, privacy: .public)")
        }
    }

    /// What plays, for the system's Now Playing controls.
    var nowPlaying: MusicContent? {
        guard let track = current else { return nil }
        let client = model?.client
        return MusicContent(
            id: String(track.id),
            songTitle: track.title,
            artistName: track.artist ?? "",
            albumName: track.album ?? "",
            type: .audio,
            duration: track.durationSeconds.map { .finite($0) },
            // The music screen shows the same picture, so the cache loads it once.
            artwork: client.map { client in
                NowPlaying.Artwork(id: String(track.id)) { _ in
                    guard let image = await ArtworkCache.shared.image(for: client.artworkURL(item: track.id), headers: await client.pictureHeaders(), size: .large) else {
                        throw ArtworkRepresentation.ArtworkRepresentationError.noRepresentationAvailable
                    }
                    return try ArtworkRepresentation(cgImage: image)
                }
            }
        )
    }

    /// State and position, for the system's Now Playing controls.
    var snapshot: MediaPlaybackSnapshot? {
        guard current != nil else { return nil }
        return MediaPlaybackSnapshot(state: state, elapsedTime: mark.elapsed, timestamp: mark.time)
    }

    /// The player's state in the system's words.
    var state: MediaPlaybackSnapshot.PlaybackState {
        switch status {
        case .paused: .paused
        case .waitingToPlayAtSpecifiedRate: .buffering
        default: .playing()
        }
    }

    /// Advances after a track ends, following the repeat mode; at the end of the queue the
    /// player stops by itself.
    private func trackEnded() {
        if queue.advance() { load() }
    }

    /// Off → all → one → off.
    public func cycleRepeat() {
        queue.cycleRepeat()
    }

    /// Turns shuffle on (the playing track stays, the rest are mixed) or off.
    public func setShuffle(_ on: Bool) {
        queue.setShuffle(on)
    }

    /// Whether shuffle is on.
    public var isShuffled: Bool { queue.isShuffled }

    /// Moves to a position in the current track.
    public func seek(to seconds: Double) {
        position = seconds
        player.seek(to: CMTime(seconds: seconds, preferredTimescale: 600))
        mark = (seconds, .now)
    }

    /// Pauses or resumes; after the end of the queue, plays the track again.
    public func togglePlay() {
        if isPlaying {
            player.pause()
        } else {
            if let item = player.currentItem, item.currentTime() >= item.duration { player.seek(to: .zero) }
            player.play()
        }
    }

    /// Plays the next track.
    public func next() {
        guard current != nil else { return }
        queue.next()
        load()
    }

    /// Restarts the track, or goes to the previous one when near the start.
    public func previous() {
        if player.currentTime().seconds > 3 || queue.index == 0 {
            seek(to: 0)
        } else {
            queue.back()
            load()
        }
    }

    /// Stops and clears the queue.
    public func stop() {
        player.pause()
        player.replaceCurrentItem(with: nil)
        // Shuffle and repeat stay as chosen for the next queue.
        let (shuffled, repeatMode) = (queue.isShuffled, queue.repeatMode)
        queue = PlayQueue([], startingAt: nil)
        queue.repeatMode = repeatMode
        queue.setShuffle(shuffled)
        status = .paused
        position = 0
        session = nil
    }
}

/// The music as the system's Now Playing controls see it (lock screen, Control Center,
/// Siri Remote, media keys): they observe this and update by themselves.
///
/// A session keeps its content alive, so this stands between it and the player: a player
/// nobody uses any more is released, and its music stops.
@MainActor
final class NowPlayingMusic: MediaSessionRepresentable {
    /// Identifies the session.
    let id = "music"
    /// The player.
    private weak var player: MusicPlayback?

    /// The controls of `player`.
    init(player: MusicPlayback) { self.player = player }

    /// The current track.
    var content: (any MediaContentRepresentable)? { player?.nowPlaying }
    /// State and position.
    var playbackSnapshot: MediaPlaybackSnapshot? { player?.snapshot }
    /// What the controls do.
    var commands: [MediaCommand] {
        [
            .play { [weak self] in self?.play() },
            .pause { [weak self] in self?.pause() },
            .togglePlayPause { [weak self] in self?.player?.togglePlay() },
            .next { [weak self] in self?.next() },
            .previous { [weak self] in self?.previous() },
        ]
    }

    /// Plays, unless it plays already.
    func play() { if player?.isPlaying == false { player?.togglePlay() } }
    /// Pauses, unless it is paused already.
    func pause() { if player?.isPlaying == true { player?.togglePlay() } }
    /// The next track.
    func next() { player?.next() }
    /// The start of the track, or the previous one.
    func previous() { player?.previous() }
}

extension Array {
    /// The element at `index`, or `nil` when out of range.
    subscript(safe index: Int) -> Element? {
        indices.contains(index) ? self[index] : nil
    }
}
