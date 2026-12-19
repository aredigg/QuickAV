import QuickAVKit
import SwiftUI

/// The start page (Design.md §5.1): the Current or Last tile first, then one tile per
/// category with something in it. No rows and no greeting.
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
        #if os(macOS)
        .sheet(item: $playing) { PlayerView(source: $0).frame(minWidth: SystemPlayer.initialSize.width, minHeight: SystemPlayer.initialSize.height) }
        #else
        .fullScreenCover(item: $playing) { PlayerView(source: $0) }
        #endif
    }

    /// Current while something plays (music: its artwork; video: the video itself, going
    /// on in the tile), otherwise Last (a frame at the saved position, or the artwork of
    /// music), and nothing when the profile has played nothing yet (Q-UX-12).
    @ViewBuilder private var firstTile: some View {
        if let track = music.current {
            Button { tab = .current } label: {
                TileLabel(name: "Current") { ArtworkView(item: track.id, placeholder: "music.note") }
            }
            .cardButtonStyle()
            .accessibilityIdentifier("home.current")
        } else if let video = NowPlaying.shared.video {
            Button { playing = .resume(video) } label: {
                TileLabel(name: "Current") { VideoSurface(player: video.player) }
            }
            .cardButtonStyle()
            .accessibilityIdentifier("home.current")
        } else if let last = model.lastItem {
            Button { play(last) } label: {
                TileLabel(name: "Last") { LastFrameView(item: last) }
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

/// The Last tile's picture: a frame at the item's saved position, taken from the stream
/// and kept on the device (Q-UX-33); the artwork for music, or when no frame can be taken.
struct LastFrameView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The last item.
    let item: Item
    /// The frame, once loaded.
    @State private var frame: Image?
    /// Whether no frame could be taken.
    @State private var failed = false

    /// The saved position.
    private var position: Double { item.state?.positionSeconds ?? 0 }

    /// The frame, the artwork, or the tile's background while loading.
    var body: some View {
        Group {
            if item.category == QuickAVKit.Category.music.rawValue || failed {
                ArtworkView(item: item.id, placeholder: item.category == QuickAVKit.Category.music.rawValue ? "music.note" : "film")
            } else if let frame {
                frame.resizable().scaledToFill()
            } else {
                Color.clear
            }
        }
        .task(id: "\(item.id)-\(Int(position))") { await load() }
    }

    /// Reads the frame from the device, or takes it from the stream and keeps it.
    private func load() async {
        guard item.category != QuickAVKit.Category.music.rawValue, let client = model.client, let server = model.server?.id else { return }
        let store = FrameStore.standard
        if let data = store.data(server: server, item: item.id, position: position), let image = platformImage(data) {
            frame = image
            return
        }
        do {
            let data = try await FrameGrabber.jpeg(url: client.streamURL(item: item.id), headers: await client.playbackHeaders(), at: position)
            try? store.save(data, server: server, item: item.id, position: position)
            frame = platformImage(data)
            failed = frame == nil
        } catch {
            failed = true
        }
    }
}
