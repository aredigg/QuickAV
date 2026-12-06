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

    /// `Identifiable` conformance: the item ID.
    var id: Int { item.id }
}

/// Creates a player item that sends the server headers (unlock token) with every request.
func playerItem(url: URL, headers: [String: String]) -> AVPlayerItem {
    AVPlayerItem(asset: AVURLAsset(url: url, options: ["AVURLAssetHTTPHeaderFieldsKey": headers]))
}

/// Owns the video player: resumes, saves progress every 10 seconds and when closed, and
/// marks the item watched at the end.
@MainActor
@Observable
final class PlaybackController {
    /// The player.
    let player: AVPlayer
    /// The item being played.
    private let item: Item
    /// Saves progress and state.
    private let model: AppModel
    /// The periodic time observer token.
    @ObservationIgnored private var observer: Any?
    /// The end-of-playback observer token.
    @ObservationIgnored private var endObserver: (any NSObjectProtocol)?

    /// Prepares playback of a request.
    init(request: PlaybackRequest, model: AppModel) {
        self.item = request.item
        self.model = model
        player = AVPlayer(playerItem: playerItem(url: request.url, headers: request.headers))
        if request.start > 0 {
            player.seek(to: CMTime(seconds: request.start, preferredTimescale: 600), toleranceBefore: .zero, toleranceAfter: .positiveInfinity)
        }
        observer = player.addPeriodicTimeObserver(forInterval: CMTime(seconds: 10, preferredTimescale: 1), queue: .main) { [weak self] time in
            MainActor.assumeIsolated { self?.save(time.seconds) }
        }
        endObserver = NotificationCenter.default.addObserver(forName: AVPlayerItem.didPlayToEndTimeNotification, object: player.currentItem, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.finished() }
        }
    }

    /// Starts playing.
    func start() {
        #if os(iOS) || os(tvOS)
        try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .moviePlayback)
        try? AVAudioSession.sharedInstance().setActive(true)
        #endif
        player.play()
    }

    /// Saves the position (ignoring the first seconds, which are not worth resuming).
    private func save(_ seconds: Double) {
        guard seconds.isFinite, seconds > 5 else { return }
        let item = item.id
        Task { await model.savePosition(seconds, item: item) }
    }

    /// Marks the item watched.
    private func finished() {
        let item = item.id
        Task { await model.update(item: item, watched: true) }
    }

    /// Saves the final position and stops.
    func stop() {
        save(player.currentTime().seconds)
        player.pause()
        if let observer { player.removeTimeObserver(observer) }
        if let endObserver { NotificationCenter.default.removeObserver(endObserver) }
        observer = nil
        endObserver = nil
    }
}

/// The full-screen video player.
struct PlayerView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// Closes the player.
    @Environment(\.dismiss) private var dismiss
    /// What to play.
    let request: PlaybackRequest
    /// The controller, created when the view appears.
    @State private var controller: PlaybackController?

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
            let controller = PlaybackController(request: request, model: model)
            self.controller = controller
            controller.start()
        }
        .onDisappear { controller?.stop() }
    }
}

#if os(macOS)
/// AppKit's player view with full controls, chapters, audio and subtitle menus and
/// Picture in Picture.
struct SystemPlayer: NSViewRepresentable {
    /// The player.
    let player: AVPlayer

    /// Creates the player view.
    func makeNSView(context: Context) -> AVPlayerView {
        let view = AVPlayerView()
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
