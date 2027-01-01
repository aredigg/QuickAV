import AVFoundation
#if os(iOS) || os(tvOS)
import AVKit
#endif
import Observation
import os

/// Plays one video from start to end, smoothly: it starts only when the picture, the saved
/// position and the screen are ready, sound fades in and out, it reports its end, and it
/// lets go of the player's resources when stopped. A video that starts waits until the one
/// before it has faded out, so two never play over each other.
@MainActor
@Observable
public final class VideoPlayback {
    /// Where playback is in its life.
    public enum Phase: Equatable, Sendable {
        /// Loading, seeking to the start position, or waiting for the screen.
        case loading
        /// Started (playing, or paused by the user).
        case started
        /// Played to its end.
        case finished
        /// The video cannot be played.
        case failed
        /// Stopped (the player closed).
        case stopped
    }

    /// How long sound fades in when a video starts.
    public static let fadeIn = 0.6
    /// How long sound fades out at the end of a video.
    public static let fadeOut = 0.8
    /// How long sound fades out when the player is closed.
    public static let closingFade = 0.3

    /// The player.
    public let player = ObservablePlayer.make()
    /// Where playback is.
    public private(set) var phase = Phase.loading

    /// The stream; the file, once its segments could not start.
    @ObservationIgnored private var stream: MediaStream
    /// Where to start, in seconds.
    @ObservationIgnored private let start: Double
    /// Activates the audio session (nothing on the Mac).
    @ObservationIgnored private let activateAudio: @MainActor () async -> Void
    /// Completes the player item before it is used (info panel metadata).
    @ObservationIgnored private let prepare: @MainActor (AVPlayerItem) -> Void
    /// Waits for the screen once the video is known (Apple TV switches the TV's mode).
    @ObservationIgnored private let screenReady: @MainActor () async -> Void
    /// Told how each stream played, when it ends or is changed for another.
    @ObservationIgnored private let report: @MainActor (PlaybackReport) -> Void
    /// How the current stream has played.
    @ObservationIgnored private var playing = PlaybackReport()
    /// How long the current stream has played, and since when it does (`nil`: it does not).
    @ObservationIgnored private var played: (time: Duration, since: ContinuousClock.Instant?) = (.zero, nil)
    /// When the user last jumped in the video.
    @ObservationIgnored private var lastJump: ContinuousClock.Instant?
    /// A position, and how long the stream had played when it was there. Playing on from it
    /// leads to known positions; being anywhere else is a jump.
    @ObservationIgnored private var mark: (position: Double, played: Duration) = (0, .zero)
    /// Waiting for data this soon after a jump is no stall.
    static let jumpTime = Duration.seconds(10)
    #if DEBUG
    /// Measures the sound of this playback, when set before it begins.
    @ObservationIgnored public var meter: SoundMeter?
    #endif
    /// The start in progress.
    @ObservationIgnored private var starting: Task<Void, Never>?
    /// The fade in progress.
    @ObservationIgnored private var fading: Task<Void, Never>?
    /// Notification and time observers of the current item.
    @ObservationIgnored private var observers: [any NSObjectProtocol] = []
    /// Observers of the audio session's messages.
    @ObservationIgnored private var messages: [NotificationCenter.ObservationToken] = []
    /// The observer that starts the fade before the end.
    @ObservationIgnored private var endFadeObserver: Any?
    /// Follows the player's play/pause/waiting state for the log.
    @ObservationIgnored private var following: Task<Void, Never>?
    /// The last stopped video, fading out.
    private static var leaving: Task<Void, Never>?
    /// The playback log (Console: subsystem `com.jackalworks.quickav`, category `playback`).
    nonisolated static let log = Logger(subsystem: "com.jackalworks.quickav", category: "playback")

    /// Prepares playback of a stream from `start` seconds.
    public init(
        stream: MediaStream,
        start: Double = 0,
        activateAudio: @escaping @MainActor () async -> Void = {},
        prepare: @escaping @MainActor (AVPlayerItem) -> Void = { _ in },
        screenReady: @escaping @MainActor () async -> Void = {},
        report: @escaping @MainActor (PlaybackReport) -> Void = { _ in }
    ) {
        self.stream = stream
        self.start = start
        self.activateAudio = activateAudio
        self.prepare = prepare
        self.screenReady = screenReady
        self.report = report
        player.volume = 0
        following = Task { [player, weak self] in
            for await (status, waiting) in Observations({ (player.timeControlStatus, player.reasonForWaitingToPlay) }) {
                Self.log.info("player status \(status.rawValue), waiting: \(waiting?.rawValue ?? "-", privacy: .public)")
                self?.count(playing: status == .playing)
            }
        }
    }

    /// Stops following the player.
    isolated deinit { following?.cancel() }

    /// Loads the video and starts it.
    public func begin() {
        begin(at: start)
    }

    /// Loads the video and starts it at `position`.
    private func begin(at position: Double, going on: Choices? = nil) {
        starting?.cancel()
        starting = Task { await load(at: position, going: on) }
    }

    /// Everything that must be ready before the first frame moves, in order.
    private func load(at position: Double, going on: Choices? = nil) async {
        await Self.leaving?.value
        let asset = stream.asset()
        // AVKit reads the metadata at once and expects it loaded.
        _ = try? await asset.load(.commonMetadata, .metadata)
        let duration = (try? await asset.load(.duration).seconds) ?? 0
        await activateAudio()
        guard !Task.isCancelled, phase != .stopped else { return }

        let item = AVPlayerItem(asset: asset)
        prepare(item)
        #if os(tvOS)
        if stream.isSegments, !stream.chapters.isEmpty {
            item.navigationMarkerGroups = [AVNavigationMarkersGroup(title: nil, timedNavigationMarkers: Chapter.markers(stream.chapters, until: duration))]
        }
        #endif
        #if DEBUG
        if let meter, let track = try? await asset.loadTracks(withMediaType: .audio).first {
            meter.attach(to: item, track: track)
        }
        #endif
        observe(item)
        player.replaceCurrentItem(with: item)
        guard await Self.isReady(item) else {
            guard phase != .stopped, !Task.isCancelled else { return }
            Self.log.error("cannot play: \(String(describing: item.error), privacy: .public)")
            if let file = stream.fallback {
                stream = file
                return await load(at: position, going: on)
            }
            phase = .failed
            return
        }
        await on?.select(in: item)
        if position > 0 {
            // A video that goes on does so exactly where it was.
            let tolerance = CMTime(seconds: on == nil ? 2 : 0, preferredTimescale: 600)
            await player.seek(to: CMTime(seconds: position, preferredTimescale: 600), toleranceBefore: .zero, toleranceAfter: tolerance)
        }
        await screenReady()
        guard !Task.isCancelled, phase != .stopped else { return }
        fadeBeforeTheEnd(duration)
        phase = .started
        setMark()
        player.play()
        fade(to: 1, over: Self.fadeIn)
    }

    /// Waits until an item can play; `false` when it cannot, or when the start is cancelled.
    private static func isReady(_ item: AVPlayerItem) async -> Bool {
        for await status in Observations({ item.status }) where status != .unknown { return status == .readyToPlay }
        return false
    }

    /// Follows an item: its end, stalls, and what can silence it.
    private func observe(_ item: AVPlayerItem) {
        removeObservers()
        let center = NotificationCenter.default
        observers.append(center.addObserver(forName: AVPlayerItem.didPlayToEndTimeNotification, object: item, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.ended() }
        })
        observers.append(center.addObserver(forName: AVPlayerItem.failedToPlayToEndTimeNotification, object: item, queue: .main) { note in
            let error = String(describing: note.userInfo?[AVPlayerItemFailedToPlayToEndTimeErrorKey])
            Self.log.error("stopped before the end: \(error, privacy: .public)")
        })
        observers.append(center.addObserver(forName: AVPlayerItem.playbackStalledNotification, object: item, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.stalled() }
        })
        observers.append(center.addObserver(forName: AVPlayerItem.timeJumpedNotification, object: item, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.jumped() }
        })
        #if os(iOS) || os(tvOS)
        // The system's audio service restarted: every player is dead and must be made anew.
        observers.append(center.addObserver(forName: AVAudioSession.mediaServicesWereResetNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.restart() }
        })
        observers.append(center.addObserver(forName: AVAudioSession.routeChangeNotification, object: nil, queue: .main) { note in
            let reason = note.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt ?? 0
            let outputs = AVAudioSession.sharedInstance().currentRoute.outputs.map(\.portType.rawValue).joined(separator: ",")
            Self.log.notice("audio route changed, reason \(reason), now \(outputs, privacy: .public)")
        })
        let session = AVAudioSession.sharedInstance()
        messages.append(center.addObserver(of: session, for: .didBecomeInactive) { message in
            Self.log.notice("audio session inactive: \(String(describing: message.deactivationResult), privacy: .public)")
        })
        messages.append(center.addObserver(of: session, for: .resumptionRecommendation) { [weak self] message in
            Self.log.notice("audio may resume: \(String(describing: message.recommendation), privacy: .public)")
            if case .shouldResume = message.recommendation { self?.resumeAfterInterruption() }
        })
        #endif
    }

    /// Activates the audio session again and continues, when an interruption ends.
    private func resumeAfterInterruption() {
        guard phase == .started else { return }
        Task {
            await activateAudio()
            if phase == .started { player.play() }
        }
    }

    /// Loads the video again where it was (the system's media services were reset).
    private func restart() {
        guard phase == .started || phase == .loading else { return }
        Self.log.error("media services were reset")
        let position = player.currentTime().seconds
        phase = .loading
        player.volume = 0
        begin(at: position.isFinite && position > 0 ? position : start)
    }

    /// Keeps count of how long the current stream plays.
    private func count(playing: Bool) {
        let now = ContinuousClock.now
        if let since = played.since { played.time += now - since }
        played.since = playing ? now : nil
    }

    /// How long the current stream has played until now.
    private var playedNow: Duration { played.time + (played.since.map { .now - $0 } ?? .zero) }

    /// Remembers the position now.
    private func setMark() {
        mark = (player.currentTime().seconds, playedNow)
    }

    /// Reports how the current stream played, and begins counting for the next one.
    private func finishReport() {
        count(playing: false)
        playing.seconds = Int(played.time.components.seconds)
        playing.segments = stream.isSegments
        if playing.seconds > 0 || playing.stalls > 0 { report(playing) }
        playing = PlaybackReport()
        played = (.zero, nil)
    }

    /// The video had to wait for data. From the file, it goes on in segments where it was, as
    /// the player keeps more of those ahead; once, and not back again. Waiting after a jump is
    /// to be expected and changes nothing.
    private func stalled() {
        guard phase == .started, let item = player.currentItem else { return }
        if let lastJump, ContinuousClock.now - lastJump < Self.jumpTime { return }
        playing.stalls += 1
        Self.log.error("stalled at \(item.currentTime().seconds), in segments: \(self.stream.isSegments)")
        guard let segments = stream.afterStall else { return }
        finishReport()
        stream = segments
        let position = item.currentTime().seconds
        phase = .loading
        starting?.cancel()
        starting = Task {
            let choices = await Choices(of: item)
            guard !Task.isCancelled, phase != .stopped else { return }
            player.pause()
            player.volume = 0
            await load(at: position, going: choices)
        }
    }

    /// The video played to its end.
    private func ended() {
        guard phase == .started else { return }
        phase = .finished
        finishReport()
    }

    /// The position jumped (the user moved in the video): sound that was fading before the
    /// end comes back.
    private func jumped() {
        guard phase == .started else { return }
        // The player also says so whenever it begins to play.
        let played = playedNow - mark.played
        if abs(player.currentTime().seconds - mark.position - played / .seconds(1)) > 1 { lastJump = .now }
        setMark()
        guard player.volume < 1, let item = player.currentItem,
              item.duration.isNumeric, item.duration.seconds - item.currentTime().seconds > Self.fadeOut else { return }
        fade(to: 1, over: Self.fadeIn)
    }

    /// Starts the fade-out just before the end (videos long enough to have one).
    private func fadeBeforeTheEnd(_ duration: Double) {
        guard duration.isFinite, duration > 2 * (Self.fadeIn + Self.fadeOut) else { return }
        let time = CMTime(seconds: duration - Self.fadeOut, preferredTimescale: 600)
        endFadeObserver = player.addBoundaryTimeObserver(forTimes: [NSValue(time: time)], queue: .main) { [weak self] in
            MainActor.assumeIsolated { _ = self?.fade(to: 0, over: Self.fadeOut * 0.9) }
        }
    }

    /// Moves the volume to `target` in small steps.
    @discardableResult
    private func fade(to target: Float, over seconds: Double) -> Task<Void, Never> {
        fading?.cancel()
        let from = player.volume
        let steps = max(Int(seconds / 0.02), 1)
        let task = Task { [player] in
            for step in 1...steps {
                try? await Task.sleep(for: .milliseconds(20))
                if Task.isCancelled { return }
                player.volume = from + (target - from) * Float(step) / Float(steps)
            }
        }
        fading = task
        return task
    }

    /// Fades out, pauses and releases the video. The next video waits for this.
    public func stop() {
        guard phase != .stopped else { return }
        let audible = player.timeControlStatus == .playing && player.volume > 0
        if phase == .started { finishReport() }
        phase = .stopped
        starting?.cancel()
        removeObservers()
        Self.leaving = Task { [player] in
            if audible { await fade(to: 0, over: Self.closingFade).value }
            fading?.cancel()
            player.pause()
            player.replaceCurrentItem(with: nil)
        }
    }

    /// Waits until the last stopped video is released (tests).
    static func settle() async {
        await leaving?.value
    }

    /// Stops following the item.
    private func removeObservers() {
        observers.forEach(NotificationCenter.default.removeObserver)
        observers = []
        messages.forEach(NotificationCenter.default.removeObserver)
        messages = []
        if let endFadeObserver { player.removeTimeObserver(endFadeObserver) }
        endFadeObserver = nil
    }
}

/// The sound and subtitles the user chose, and the info panel, to keep when a video goes on
/// in another stream: both list the file's tracks in the same order.
@MainActor
private struct Choices {
    /// The number of the chosen option of each kind; -1 for none (subtitles off).
    private var chosen: [AVMediaCharacteristic: Int] = [:]
    #if os(iOS) || os(tvOS)
    /// Title, description and artwork.
    private let infoPanel: [AVMetadataItem]
    #endif

    /// The choices made for an item.
    init(of item: AVPlayerItem) async {
        #if os(iOS) || os(tvOS)
        infoPanel = item.externalMetadata
        #endif
        for kind in [AVMediaCharacteristic.audible, .legible] {
            guard let group = try? await item.asset.loadMediaSelectionGroup(for: kind) else { continue }
            let option = item.currentMediaSelection.selectedMediaOption(in: group)
            chosen[kind] = option.flatMap(group.options.firstIndex) ?? -1
        }
    }

    /// Makes the same choices for another item of the same video.
    func select(in item: AVPlayerItem) async {
        #if os(iOS) || os(tvOS)
        item.externalMetadata = infoPanel
        #endif
        for (kind, number) in chosen {
            guard let group = try? await item.asset.loadMediaSelectionGroup(for: kind) else { continue }
            if group.options.indices.contains(number) {
                item.select(group.options[number], in: group)
            } else if number < 0, group.allowsEmptySelection {
                item.select(nil, in: group)
            }
        }
    }
}
