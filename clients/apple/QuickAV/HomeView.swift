import QuickAVKit
import SwiftUI

/// The start page (Design.md §5.1): the Current or Last tile first, then one tile per
/// category with something in it. No rows and no greeting. Layout B: the first tile is a
/// band across the top and the categories one row below it (§2.1).
struct HomeView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The music player.
    @Environment(MusicPlayer.self) private var music
    /// The library's selected tab (the music Current tile opens the Current tab).
    @Binding var tab: LibraryTab
    /// The video player, when open from the first tile.
    @State private var playing: PlayerSource?

    /// The tiles.
    var body: some View {
        ScrollView {
            LazyVStack(spacing: 24) {
                firstTile
                CategoryTiles()
                if model.categories.allSatisfy({ $0.count == 0 }) {
                    ContentUnavailableView("No media", systemImage: "tray")
                }
            }
            .padding()
        }
        .accessibilityIdentifier("home")
        .navigationTitle("Home")
        .refreshable { await model.refreshHome() }
        .task(id: model.libraryVersion) { await model.refreshHome() }
        .videoPlayer($playing)
    }

    /// Current while something plays (music: its artwork; video: the video itself, going
    /// on in the tile), otherwise Last (a frame at the saved position, or the artwork of
    /// music), and nothing when the profile has played nothing yet (Q-UX-12).
    @ViewBuilder private var firstTile: some View {
        if let track = music.current {
            Button { tab = .current } label: {
                HomeTileLabel(name: "Current") { ArtworkView(item: track.id, placeholder: "music.note") }
            }
            .cardButtonStyle()
            .accessibilityIdentifier("home.current")
        } else if let video = NowPlaying.shared.video {
            Button { playing = .resume(video) } label: {
                HomeTileLabel(name: "Current") { VideoSurface(player: video.player) }
            }
            .cardButtonStyle()
            .accessibilityIdentifier("home.current")
        } else if let last = model.lastItem {
            Button { play(last) } label: {
                HomeTileLabel(name: "Last") { StreamFrameView(item: last, position: last.state?.positionSeconds ?? 0, store: .standard) }
            }
            .cardButtonStyle()
            .accessibilityIdentifier("home.last")
        }
    }

    /// Plays the last item from its saved position (music in the music player).
    private func play(_ item: Item) {
        guard let client = model.client else { return }
        if item.category == QuickAVKit.Category.music.rawValue {
            music.play([item], from: 0, model: model)
            return
        }
        Task {
            playing = .new(PlaybackRequest(
                item: item,
                url: client.streamURL(item: item.id),
                headers: await client.playbackHeaders(),
                start: item.state?.positionSeconds ?? 0
            ))
        }
    }
}
