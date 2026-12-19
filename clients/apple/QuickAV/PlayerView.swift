import AVFoundation
import AVKit
import QuickAVKit
import SwiftUI

/// What to play: the item, its stream URL, the headers the server needs (unlock token) and
/// where to start.
struct PlaybackRequest: Identifiable {
    /// The item.
    let item: Item
    /// The stream URL.
    let url: URL
    /// HTTP headers for the stream.
    let headers: [String: String]
    /// Start position in seconds.
    let start: Double
    /// The description, for the player's info panel.
    var description: String?

    /// `Identifiable` conformance: the item ID.
    var id: Int { item.id }
}

/// Creates a player item that sends the server headers (unlock token) with every request.
func playerItem(url: URL, headers: [String: String]) -> AVPlayerItem {
    AVPlayerItem(asset: AVURLAsset(url: url, options: ["AVURLAssetHTTPHeaderFieldsKey": headers]))
}

/// Owns the video player: resumes, saves progress every 10 seconds, when closed and when
/// the app leaves the foreground (Home, app switcher, sleep, quit), and marks the item
/// watched at the end.
@MainActor
@Observable
final class PlaybackController {
    /// The player.
    let player: AVPlayer
    /// The item being played.
    let item: Item
    /// Saves progress and state.
    private let model: AppModel
    /// The periodic time observer token.
    @ObservationIgnored private var observer: Any?
    /// The end-of-playback observer token.
    @ObservationIgnored private var endObserver: (any NSObjectProtocol)?
    /// The controller playing now, for saving when the app quits (macOS).
    static weak var current: PlaybackController?

    /// Prepares playback of a request.
    init(request: PlaybackRequest, model: AppModel) {
        self.item = request.item
        self.model = model
        let item = playerItem(url: request.url, headers: request.headers)
        #if os(iOS) || os(tvOS)
        item.externalMetadata = Self.infoPanel(for: request)
        #endif
        player = AVPlayer(playerItem: item)
        player.isMuted = AppAudio.shared.muted
        if request.start > 0 {
            player.seek(to: CMTime(seconds: request.start, preferredTimescale: 600), toleranceBefore: .zero, toleranceAfter: .positiveInfinity)
        }
        observer = player.addPeriodicTimeObserver(forInterval: CMTime(seconds: 10, preferredTimescale: 1), queue: .main) { [weak self] time in
            MainActor.assumeIsolated { self?.save(time.seconds) }
        }
        endObserver = NotificationCenter.default.addObserver(forName: AVPlayerItem.didPlayToEndTimeNotification, object: player.currentItem, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.finished() }
        }
        Self.current = self
    }

    #if os(iOS) || os(tvOS)
    /// Title, subtitle and description for the player's info panel (tvOS swipe-down, iOS).
    private static func infoPanel(for request: PlaybackRequest) -> [AVMetadataItem] {
        var entries: [(AVMetadataIdentifier, String)] = [(.commonIdentifierTitle, request.item.title)]
        let line = subtitle(of: request.item)
        if !line.isEmpty { entries.append((.iTunesMetadataTrackSubTitle, line)) }
        if let text = request.description { entries.append((.commonIdentifierDescription, text)) }
        return entries.map { identifier, value in
            let item = AVMutableMetadataItem()
            item.identifier = identifier
            item.value = value as NSString
            item.extendedLanguageTag = "und"
            return item
        }
    }
    #endif

    /// Activates the audio session, then starts playing.
    func start() {
        let player = player
        Task {
            await activatePlaybackAudio(for: .movie)
            player.play()
        }
    }

    /// Saves the current position now (the player closes while the video goes on).
    func saveNow() {
        save(player.currentTime().seconds)
    }

    /// Saves the position (ignoring the first seconds, which are not worth resuming), with
    /// background time so it completes even when the app is being suspended.
    private func save(_ seconds: Double) {
        guard seconds.isFinite, seconds > 5 else { return }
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
        guard seconds.isFinite, seconds > 5 else { return }
        let item = item.id
        let model = model
        await withTaskGroup(of: Void.self) { group in
            group.addTask { await model.savePosition(seconds, item: item) }
            group.addTask { try? await Task.sleep(for: .seconds(2)) }
            await group.next()
            group.cancelAll()
        }
    }

    /// Marks the item watched; a video going on in Home's tile ends there.
    private func finished() {
        let item = item.id
        Task { await model.update(item: item, watched: true) }
        if NowPlaying.shared.video === self { NowPlaying.shared.end() }
    }

    /// Saves the final position and stops.
    func stop() {
        save(player.currentTime().seconds)
        player.pause()
        if let observer { player.removeTimeObserver(observer) }
        if let endObserver { NotificationCenter.default.removeObserver(endObserver) }
        observer = nil
        endObserver = nil
        if Self.current === self { Self.current = nil }
    }
}

/// What a player shows: a new request, or the video going on in Home's Current tile.
enum PlayerSource: Identifiable {
    /// Start playing a request.
    case new(PlaybackRequest)
    /// Show a video that is already going on.
    case resume(PlaybackController)

    /// `Identifiable` conformance: the item ID.
    var id: Int {
        switch self {
        case .new(let request): request.item.id
        case .resume(let controller): controller.item.id
        }
    }
}

/// The full-screen video player.
///
/// Closed while the video plays, the video goes on in Home's Current tile; closed while
/// paused, playback ends with the position saved (Design.md §5.1, decided 2026-12-20).
struct PlayerView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// Closes the player.
    @Environment(\.dismiss) private var dismiss
    /// What to play.
    let source: PlayerSource
    /// The controller, created (or taken back) when the view appears.
    @State private var controller: PlaybackController?

    /// A player for a new request.
    init(request: PlaybackRequest) {
        source = .new(request)
    }

    /// A player for a video already going on or a new request.
    init(source: PlayerSource) {
        self.source = source
    }
    /// Whether the app is in the foreground.
    @Environment(\.scenePhase) private var scenePhase

    /// The system player with a close button where the platform needs one.
    var body: some View {
        ZStack(alignment: .topLeading) {
            Color.black.ignoresSafeArea()
            if let controller {
                SystemPlayer(player: controller.player).ignoresSafeArea()
            }
            #if os(macOS)
            Button("Close", systemImage: "xmark") { dismiss() }
                .padding()
            #endif
        }
        .onAppear {
            switch source {
            case .new(let request):
                // One thing plays at a time: this ends a video in Home's tile and music.
                NowPlaying.shared.end()
                AppAudio.shared.music?.stop()
                let controller = PlaybackController(request: request, model: model)
                self.controller = controller
                controller.start()
            case .resume(let controller):
                NowPlaying.shared.takeBack(controller)
                self.controller = controller
            }
        }
        .onDisappear {
            guard let controller else { return }
            if controller.player.timeControlStatus == .paused {
                controller.stop()
            } else {
                controller.saveNow()
                NowPlaying.shared.keep(controller)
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

#if os(macOS)
/// AppKit's player view with full controls, chapters, audio and subtitle menus and
/// Picture in Picture.
struct SystemPlayer: NSViewRepresentable {
    /// The player.
    let player: AVPlayer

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
        return view
    }

    /// Keeps the player current.
    func updateNSView(_ view: AVPlayerView, context: Context) {
        view.player = player
    }
}
#else
/// UIKit's player view controller: audio and subtitle selection, chapters, Picture in
/// Picture and AirPlay on iOS; on tvOS it also switches the TV to the content's dynamic
/// range and frame rate.
struct SystemPlayer: UIViewControllerRepresentable {
    /// The player.
    let player: AVPlayer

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
        return controller
    }

    /// Keeps the player current.
    func updateUIViewController(_ controller: AVPlayerViewController, context: Context) {
        controller.player = player
    }
}
#endif
