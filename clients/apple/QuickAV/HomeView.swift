import QuickAVKit
import SwiftUI

/// The start page (Design.md §5.1): the Current or Last tile first, then one tile per
/// category with something in it. No rows and no greeting. Layout B: the first tile is a
/// band across the top and the categories one row below it (§2.1).
struct HomeView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The music player.
    @Environment(MusicPlayback.self) private var music
    /// The library's selected tab (the music Current tile opens the Current tab).
    @Binding var tab: LibraryTab
    /// The video player, when open from the first tile.
    @State private var playing: PlaybackRequest?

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
        // The model reloads Home itself when the library or the profile's state changes.
        .refreshable { await model.refreshHome() }
        .videoPlayer($playing)
    }

    /// Current while music plays (its artwork), otherwise Last (a frame at the saved
    /// position, or the artwork of music), and nothing when the profile has played nothing
    /// yet (Q-UX-12). A video stops when its player closes (decided 2026-12-22).
    @ViewBuilder private var firstTile: some View {
        if let track = music.current {
            Button { tab = .current } label: {
                HomeTileLabel(name: "Current") { ArtworkView(item: track.id, placeholder: "music.note", size: .large) }
            }
            .cardButtonStyle()
            .accessibilityIdentifier("home.current")
        } else if let last = model.lastItem {
            Button { play(last) } label: {
                HomeTileLabel(name: "Last") { StreamFrameView(item: last, position: last.state?.positionSeconds ?? 0, store: .standard, artworkSize: .large) }
            }
            .cardButtonStyle()
            .accessibilityIdentifier("home.last")
        }
    }

    /// Plays the last item from its saved position (music in the music player).
    private func play(_ item: Item) {
        if item.category == QuickAVKit.Category.music.rawValue {
            music.play([item], from: 0, model: model)
            return
        }
        Task { playing = await playbackRequest(for: item, model: model) }
    }
}
