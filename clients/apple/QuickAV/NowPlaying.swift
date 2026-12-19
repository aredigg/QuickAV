import AVFoundation
import QuickAVKit
import SwiftUI
#if canImport(UIKit)
import UIKit
#else
import AppKit
#endif

/// The video that goes on after its player is closed, shown in Home's Current tile
/// (Design.md §5.1, Q-UX-12).
///
/// Closing the player while the video plays keeps it here; closing it while paused ends
/// playback (position saved), and Home shows Last instead (decided 2026-12-20). Starting
/// another video or music ends it too, as does the end of the video.
@MainActor
@Observable
final class NowPlaying {
    /// The app's one holder.
    static let shared = NowPlaying()

    /// The video going on outside its player, if any.
    private(set) var video: PlaybackController?
    /// The item of that video.
    var item: Item? { video?.item }

    /// Keeps a video going after its player closed.
    func keep(_ controller: PlaybackController) {
        if let video, video !== controller { video.stop() }
        video = controller
    }

    /// Takes the video back into a player that opens again (it stays playing).
    func takeBack(_ controller: PlaybackController) {
        if video === controller { video = nil }
    }

    /// Ends the video going on here, saving its position.
    func end() {
        video?.stop()
        video = nil
    }

    /// The app leaves the foreground: saves the position of the video kept here (the
    /// system pauses it); coming back, it goes on if it was playing.
    func scenePhaseChanged(from old: ScenePhase, to new: ScenePhase) {
        if old == .active && new != .active { video?.leavingForeground() }
        if new == .active && old != .active { video?.returnedToForeground() }
    }
}

/// A player's picture without any controls: Home's Current tile.
struct VideoSurface: View {
    /// The player to show.
    let player: AVPlayer

    /// The picture, letterboxed in the given space.
    var body: some View {
        PlayerLayerView(player: player)
            .background(Color.black)
    }
}

#if canImport(UIKit)
/// A UIKit view backed by an `AVPlayerLayer`.
private struct PlayerLayerView: UIViewRepresentable {
    /// The player to show.
    let player: AVPlayer

    /// Creates the view.
    func makeUIView(context: Context) -> LayerView {
        let view = LayerView()
        view.playerLayer.videoGravity = .resizeAspect
        view.playerLayer.player = player
        return view
    }

    /// Keeps the player current.
    func updateUIView(_ view: LayerView, context: Context) {
        view.playerLayer.player = player
    }

    /// A view whose layer is the player layer, so it follows the view's size.
    final class LayerView: UIView {
        /// The layer class: `AVPlayerLayer`.
        override static var layerClass: AnyClass { AVPlayerLayer.self }
        /// The layer as a player layer.
        var playerLayer: AVPlayerLayer { layer as! AVPlayerLayer }  // swiftlint:disable:this force_cast
    }
}
#else
/// An AppKit view hosting an `AVPlayerLayer`.
private struct PlayerLayerView: NSViewRepresentable {
    /// The player to show.
    let player: AVPlayer

    /// Creates the view with its player layer.
    func makeNSView(context: Context) -> NSView {
        let view = NSView()
        let layer = AVPlayerLayer(player: player)
        layer.videoGravity = .resizeAspect
        view.layer = layer
        view.wantsLayer = true
        return view
    }

    /// Keeps the player current.
    func updateNSView(_ view: NSView, context: Context) {
        (view.layer as? AVPlayerLayer)?.player = player
    }
}
#endif
