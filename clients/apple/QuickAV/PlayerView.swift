import AVFoundation
import AVKit
import QuickAVKit
import SwiftUI

/// What to play: the item, its stream and where to start.
struct PlaybackRequest: Identifiable {
    /// The item.
    let item: Item
    /// The stream.
    let stream: MediaStream
    /// Start position in seconds.
    let start: Double
    /// The description, for the player's info panel.
    var description: String?

    /// `Identifiable` conformance: the item ID.
    var id: Int { item.id }
}

/// Plays an item for the current profile: saves progress every 10 seconds, when closed and
/// when the app leaves the foreground (Home, app switcher, sleep, quit), and marks the item
/// watched at the end. ``VideoPlayback`` does the playing.
@MainActor
@Observable
final class PlaybackController {
    /// The playback.
    let playback: VideoPlayback
    /// The player.
    var player: AVPlayer { playback.player }
    /// The item being played.
    let item: Item
    /// What to play.
    @ObservationIgnored private let request: PlaybackRequest
    /// Saves progress and state.
    private let model: AppModel
    /// The periodic time observer token.
    @ObservationIgnored private var observer: Any?
    /// Whether the video played to its end (it is watched; there is no position to save).
    @ObservationIgnored private var watched = false
    /// The controller playing now, for saving when the app quits (macOS).
    static weak var current: PlaybackController?

    /// Prepares playback of a request.
    init(request: PlaybackRequest, model: AppModel) {
        self.item = request.item
        self.request = request
        self.model = model
        playback = VideoPlayback(
            stream: request.stream,
            start: request.start,
            activateAudio: { await activatePlaybackAudio(for: .movie) },
            prepare: { item in
                #if os(iOS) || os(tvOS)
                item.externalMetadata = Self.infoPanel(for: request, artwork: nil)
                #endif
            },
            screenReady: { await Platform.displayModeSettled() },
            report: { report in
                withBackgroundTime("Report playback") { await model.report(report, item: request.item.id) }
            }
        )
        player.isMuted = AppAudio.shared.muted
        observer = player.addPeriodicTimeObserver(forInterval: CMTime(seconds: 10, preferredTimescale: 1), queue: .main) { [weak self] time in
            MainActor.assumeIsolated { self?.save(time.seconds) }
        }
        Self.current = self
    }

    #if os(iOS) || os(tvOS)
    /// Title, subtitle, description and artwork for the player's info panel (tvOS
    /// swipe-down, iOS) and the system's Now Playing.
    private static func infoPanel(for request: PlaybackRequest, artwork: Data?) -> [AVMetadataItem] {
        var entries: [(AVMetadataIdentifier, String)] = [(.commonIdentifierTitle, request.item.title)]
        let line = subtitle(of: request.item)
        if !line.isEmpty { entries.append((.iTunesMetadataTrackSubTitle, line)) }
        if let text = request.description { entries.append((.commonIdentifierDescription, text)) }
        var items = entries.map { identifier, value in
            let item = AVMutableMetadataItem()
            item.identifier = identifier
            item.value = value as NSString
            item.extendedLanguageTag = "und"
            return item
        }
        if let artwork {
            let item = AVMutableMetadataItem()
            item.identifier = .commonIdentifierArtwork
            item.value = artwork as NSData
            let png = artwork.starts(with: [0x89, 0x50, 0x4E, 0x47])
            item.dataType = (png ? kCMMetadataBaseDataType_PNG : kCMMetadataBaseDataType_JPEG) as String
            item.extendedLanguageTag = "und"
            items.append(item)
        }
        return items
    }

    /// The item's artwork as the server sends it; `nil` without one.
    private nonisolated static func artwork(of item: Int, client: APIClient?) async -> Data? {
        guard let client else { return nil }
        return await ArtworkCache.download(client.artworkURL(item: item), headers: await client.pictureHeaders())
    }
    #endif

    /// Starts playing; the artwork joins the info panel when it comes (playback does not wait
    /// for it). The model knows the item plays, so its own saves reload nothing.
    func start() {
        model.playingItem = item.id
        #if DEBUG
        if UserDefaults.standard.bool(forKey: "QuickAVPlaybackLog") { logPlayback() }
        #endif
        playback.begin()
        #if os(iOS) || os(tvOS)
        Task {
            guard let artwork = await Self.artwork(of: item.id, client: model.client) else { return }
            // The item is there once playback started.
            while playback.phase == .loading { try? await Task.sleep(for: .milliseconds(200)) }
            player.currentItem?.externalMetadata = Self.infoPanel(for: request, artwork: artwork)
        }
        #endif
    }

    #if DEBUG
    /// Writes what plays (position, state, decoded sound, audio route) to
    /// `Caches/playback.log` every 5 seconds, for long runs on real devices
    /// (`-QuickAVPlaybackLog YES`, scripts/device-playback.sh).
    private func logPlayback() {
        let meter = SoundMeter()
        // `-QuickAVSoundMeter NO` leaves the sound alone, to tell the meter's effect from the app's.
        if UserDefaults.standard.object(forKey: "QuickAVSoundMeter") == nil || UserDefaults.standard.bool(forKey: "QuickAVSoundMeter") {
            playback.meter = meter
        }
        let file = URL.cachesDirectory.appending(path: "playback.log")
        try? Data().write(to: file)
        guard let handle = try? FileHandle(forWritingTo: file) else { return }
        Task { [weak self] in
            while let self, playback.phase != .stopped {
                let sound = meter.read()
                #if os(macOS)
                let route = "-"
                #else
                let route = AVAudioSession.sharedInstance().currentRoute.outputs.map(\.portType.rawValue).joined(separator: ",")
                #endif
                let item = player.currentItem
                let waiting = player.reasonForWaitingToPlay?.rawValue ?? "-"
                let buffered = item?.loadedTimeRanges.last?.timeRangeValue.end.seconds ?? 0
                let stalls = await item?.accessLog?.events.last?.numberOfStalls ?? 0
                let line = "\(Date.now.ISO8601Format()) phase=\(playback.phase) position=\(player.currentTime().seconds) status=\(player.timeControlStatus.rawValue) volume=\(player.volume) muted=\(player.isMuted) frames=\(sound.frames) loudest=\(sound.loudest) route=\(route) waiting=\(waiting) buffered=\(buffered) likely=\(item?.isPlaybackLikelyToKeepUp ?? false) stalls=\(stalls)\n"
                try? handle.write(contentsOf: Data(line.utf8))
                try? await Task.sleep(for: .seconds(5))
            }
        }
    }
    #endif

    /// Saves the position (ignoring the first seconds, which are not worth resuming), with
    /// background time so it completes even when the app is being suspended.
    private func save(_ seconds: Double) {
        guard !watched, seconds.isFinite, seconds > 5 else { return }
        let item = item.id
        let model = model
        withBackgroundTime("Save playback position") { await model.savePosition(seconds, item: item) }
    }

    /// Whether playback should continue when the app is back in the foreground.
    @ObservationIgnored private var resumeOnReturn = false

    /// The app is leaving the foreground: remembers whether the video was playing (the
    /// system pauses it in the background) and saves the position.
    func leavingForeground() {
        resumeOnReturn = player.timeControlStatus != .paused
        save(player.currentTime().seconds)
    }

    /// The app is back: playback continues if it was playing when the app left.
    func returnedToForeground() {
        if resumeOnReturn {
            player.play()
        }
        resumeOnReturn = false
    }

    /// Saves the current position and waits for it, at most two seconds (the app quits).
    func finalSave() async {
        let seconds = player.currentTime().seconds
        guard !watched, seconds.isFinite, seconds > 5 else { return }
        let item = item.id
        let model = model
        await withTaskGroup(of: Void.self) { group in
            group.addTask { await model.savePosition(seconds, item: item) }
            group.addTask { try? await Task.sleep(for: .seconds(2)) }
            await group.next()
            group.cancelAll()
        }
    }

    /// The video played to its end: marks the item watched.
    func finished() {
        watched = true
        let item = item.id
        Task { await model.update(item: item, watched: true) }
    }

    /// Saves the final position and stops.
    func stop() {
        save(player.currentTime().seconds)
        if let observer { player.removeTimeObserver(observer) }
        observer = nil
        playback.stop()
        if Self.current === self { Self.current = nil }
        // The final save above is on its way: the event it causes reloads the pages.
        if model.playingItem == item.id { model.playingItem = nil }
    }
}

/// The full-screen video player. Closing it stops the video, also while it plays, with the
/// position saved (Design.md §5.7, decided 2026-12-22).
struct PlayerView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// Closes the player.
    @Environment(\.dismiss) private var dismiss
    /// What to play.
    let request: PlaybackRequest
    /// The controller, created when the view appears.
    @State private var controller: PlaybackController?

    /// A player for a request.
    init(request: PlaybackRequest) {
        self.request = request
    }
    /// Whether the app is in the foreground.
    @Environment(\.scenePhase) private var scenePhase

    /// The system player with a close button where the platform needs one.
    var body: some View {
        ZStack(alignment: .topLeading) {
            Color.black.ignoresSafeArea()
            if let controller {
                SystemPlayer(player: controller.player, covered: controller.playback.phase != .started).ignoresSafeArea()
                if controller.playback.phase == .loading { LoadingSign() }
            }
            #if os(macOS)
            Button("Close", systemImage: "xmark") { dismiss() }
                .padding()
            #endif
        }
        .onAppear {
            // One thing plays at a time: a video ends music.
            AppAudio.shared.music?.stop()
            let controller = PlaybackController(request: request, model: model)
            self.controller = controller
            controller.start()
        }
        .onDisappear { controller?.stop() }
        // At its end the video closes by itself, once the picture has faded.
        .onChange(of: controller?.playback.phase) { _, phase in
            guard phase == .finished else { return }
            controller?.finished()
            Task {
                try? await Task.sleep(for: .seconds(SystemPlayer.curtainFade))
                dismiss()
            }
        }
        // Home, the app switcher, sleep or quitting may end the app without closing the
        // player: save as soon as it leaves the foreground, and continue playing when it
        // comes back (the system pauses video in the background).
        .onChange(of: scenePhase) { old, new in
            if old == .active && new != .active { controller?.leavingForeground() }
            if new == .active && old != .active { controller?.returnedToForeground() }
        }
    }
}

/// Shows that a video is being loaded, when that takes more than a moment (a slow
/// connection).
private struct LoadingSign: View {
    /// Whether it has taken more than a moment.
    @State private var late = false

    /// The system's spinner in the middle of the screen; it takes no clicks or focus.
    var body: some View {
        ProgressView()
            .tint(.white)
            .opacity(late ? 1 : 0)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .allowsHitTesting(false)
            .accessibilityHidden(!late)
            .task {
                try? await Task.sleep(for: .seconds(1.5))
                late = !Task.isCancelled
            }
    }
}

#if os(macOS)
/// AppKit's player view with full controls, chapters, audio and subtitle menus and
/// Picture in Picture.
struct SystemPlayer: NSViewRepresentable {
    /// The player.
    let player: AVPlayer
    /// Whether the picture is behind the black curtain (before the start, after the end).
    let covered: Bool
    /// How long the picture fades in and out, in seconds.
    static let curtainFade = 0.4

    /// The size the view starts with before SwiftUI lays it out (the sheet's minimum).
    static let initialSize = NSSize(width: 960, height: 540)

    /// Creates the player view. It starts at the sheet's size: created at zero size, AVKit's
    /// own control views report conflicting constraints and a layout recursion.
    func makeNSView(context: Context) -> AVPlayerView {
        let view = AVPlayerView(frame: NSRect(origin: .zero, size: Self.initialSize))
        view.player = player
        view.controlsStyle = .floating
        view.allowsPictureInPicturePlayback = true
        view.showsFullScreenToggleButton = true
        if let overlay = view.contentOverlayView {
            let curtain = NSView(frame: overlay.bounds)
            curtain.wantsLayer = true
            curtain.layer?.backgroundColor = NSColor.black.cgColor
            curtain.autoresizingMask = [.width, .height]
            overlay.addSubview(curtain)
        }
        return view
    }

    /// Keeps the player current and moves the curtain.
    func updateNSView(_ view: AVPlayerView, context: Context) {
        view.player = player
        NSAnimationContext.runAnimationGroup { animation in
            animation.duration = Self.curtainFade
            view.contentOverlayView?.subviews.first?.animator().alphaValue = covered ? 1 : 0
        }
    }
}
#else
/// UIKit's player view controller: audio and subtitle selection, chapters, Picture in
/// Picture and AirPlay on iOS; on tvOS it also switches the TV to the content's dynamic
/// range and frame rate.
struct SystemPlayer: UIViewControllerRepresentable {
    /// The player.
    let player: AVPlayer
    /// Whether the picture is behind the black curtain (before the start, after the end).
    /// The curtain lies between the picture and the controls, so closing always works.
    let covered: Bool
    /// How long the picture fades in and out, in seconds.
    static let curtainFade = 0.4

    /// Creates the player view controller.
    func makeUIViewController(context: Context) -> AVPlayerViewController {
        let controller = AVPlayerViewController()
        controller.player = player
        #if os(tvOS)
        controller.appliesPreferredDisplayCriteriaAutomatically = true
        #else
        controller.allowsPictureInPicturePlayback = true
        controller.canStartPictureInPictureAutomaticallyFromInline = true
        #endif
        if let overlay = controller.contentOverlayView {
            let curtain = UIView(frame: overlay.bounds)
            curtain.backgroundColor = .black
            curtain.isUserInteractionEnabled = false
            curtain.autoresizingMask = [.flexibleWidth, .flexibleHeight]
            overlay.addSubview(curtain)
        }
        return controller
    }

    /// Keeps the player current and moves the curtain.
    func updateUIViewController(_ controller: AVPlayerViewController, context: Context) {
        controller.player = player
        guard let curtain = controller.contentOverlayView?.subviews.first else { return }
        UIView.animate(withDuration: Self.curtainFade) { curtain.alpha = covered ? 1 : 0 }
    }
}
#endif
