import AVFoundation
#if os(tvOS)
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
        screenReady: @escaping @MainActor () async -> Void = {}
    ) {
        self.stream = stream
        self.start = start
        self.activateAudio = activateAudio
        self.prepare = prepare
        self.screenReady = screenReady
        player.volume = 0
        following = Task { [player] in
            for await (status, waiting) in Observations({ (player.timeControlStatus, player.reasonForWaitingToPlay) }) {
                Self.log.info("player status \(status.rawValue), waiting: \(waiting?.rawValue ?? "-", privacy: .public)")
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
    private func begin(at position: Double) {
        starting?.cancel()
        starting = Task { await load(at: position) }
    }

    /// Everything that must be ready before the first frame moves, in order.
    private func load(at position: Double) async {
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
        if !stream.chapters.isEmpty {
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
                return await load(at: position)
            }
            phase = .failed
            return
        }
        if position > 0 {
            await player.seek(to: CMTime(seconds: position, preferredTimescale: 600), toleranceBefore: .zero, toleranceAfter: CMTime(seconds: 2, preferredTimescale: 600))
        }
        await screenReady()
        guard !Task.isCancelled, phase != .stopped else { return }
        fadeBeforeTheEnd(duration)
        phase = .started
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
        observers.append(center.addObserver(forName: AVPlayerItem.playbackStalledNotification, object: item, queue: .main) { _ in
            Self.log.error("stalled")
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

    /// The video played to its end.
    private func ended() {
        guard phase == .started else { return }
        phase = .finished
    }

    /// The position jumped (the user moved in the video): sound that was fading before the
    /// end comes back.
    private func jumped() {
        guard phase == .started, player.volume < 1, let item = player.currentItem,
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
