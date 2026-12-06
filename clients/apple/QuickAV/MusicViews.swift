import QuickAVKit
import SwiftUI

/// The Music tab: albums or artists.
struct MusicView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// What the tab shows.
    @State private var mode = Mode.albums
    /// The albums.
    @State private var albums: [QuickAVKit.Album] = []
    /// The artists.
    @State private var artists: [QuickAVKit.Group] = []

    /// The two music views.
    enum Mode: String, CaseIterable, Identifiable {
        /// Albums grid.
        case albums = "Albums"
        /// Artists list.
        case artists = "Artists"

        /// `Identifiable` conformance.
        var id: Self { self }
    }

    /// A picker above the albums grid or the artists list.
    var body: some View {
        ScrollView {
            Picker("Show", selection: $mode) {
                ForEach(Mode.allCases) { Text($0.rawValue).tag($0) }
            }
            .pickerStyle(.segmented)
            .padding(.horizontal)
            switch mode {
            case .albums:
                LazyVGrid(columns: [GridItem(.adaptive(minimum: Platform.isTV ? 300 : 170), spacing: 16)], spacing: 20) {
                    ForEach(albums) { album in
                        NavigationLink(value: Route.album(album)) { AlbumCard(album: album) }
                            .buttonStyle(.borderless)
                    }
                }
                .padding()
            case .artists:
                GroupGrid(groups: artists, destination: { Route.artist($0.key) }, symbol: "music.mic")
            }
        }
        .task(id: model.libraryVersion) {
            albums = (try? await model.client?.albums()) ?? []
            artists = (try? await model.client?.artists()) ?? []
        }
    }
}

/// A square album card.
struct AlbumCard: View {
    /// The album.
    let album: QuickAVKit.Album

    /// Cover, title and artist.
    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            ArtworkView(item: album.representative, placeholder: "music.note")
                .aspectRatio(1, contentMode: .fit)
                .clipShape(RoundedRectangle(cornerRadius: 8))
            Text(album.title).font(.headline).lineLimit(1)
            Text(album.artist).font(.caption).foregroundStyle(.secondary).lineLimit(1)
        }
    }
}

/// An album's tracks, with play buttons.
struct AlbumView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The music player.
    @Environment(MusicPlayer.self) private var player
    /// The album.
    let album: QuickAVKit.Album
    /// The tracks.
    @State private var tracks: [Item] = []

    /// The cover, play buttons and track list.
    var body: some View {
        List {
            HStack(alignment: .bottom, spacing: 20) {
                ArtworkView(item: album.representative, placeholder: "music.note")
                    .frame(width: Platform.isTV ? 300 : 160, height: Platform.isTV ? 300 : 160)
                    .clipShape(RoundedRectangle(cornerRadius: 8))
                VStack(alignment: .leading, spacing: 8) {
                    Text(album.title).font(.title.bold())
                    Text(album.artist).font(.title3)
                    if let year = album.year { Text(String(year)).foregroundStyle(.secondary) }
                    HStack {
                        Button("Play", systemImage: "play.fill") { player.play(tracks, from: 0, model: model) }
                        Button("Shuffle", systemImage: "shuffle") { player.play(tracks.shuffled(), from: 0, model: model) }
                    }
                    .disabled(tracks.isEmpty)
                }
            }
            ForEach(Array(tracks.enumerated()), id: \.element.id) { index, track in
                Button {
                    player.play(tracks, from: index, model: model)
                } label: {
                    HStack {
                        Text(track.track.map(String.init) ?? "").frame(width: 32, alignment: .trailing).foregroundStyle(.secondary)
                        Text(track.title)
                        Spacer()
                        if track.playable == false { Image(systemName: "nosign").foregroundStyle(.secondary) }
                        Text(formatDuration(track.durationSeconds) ?? "").foregroundStyle(.secondary).monospacedDigit()
                    }
                }
                .disabled(track.playable == false)
            }
        }
        .navigationTitle(album.title)
        .task(id: model.libraryVersion) { tracks = (try? await model.client?.tracks(artist: album.artist, album: album.title)) ?? [] }
    }
}

/// An artist's albums and music videos.
struct ArtistView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The artist.
    let artist: String
    /// The artist's albums.
    @State private var albums: [QuickAVKit.Album] = []
    /// The artist's music videos.
    @State private var videos: [Item] = []

    /// Albums, then music videos.
    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 24) {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: Platform.isTV ? 300 : 170), spacing: 16)], spacing: 20) {
                    ForEach(albums) { album in
                        NavigationLink(value: Route.album(album)) { AlbumCard(album: album) }.buttonStyle(.borderless)
                    }
                }
                ItemRow(title: "Music Videos", items: videos)
            }
            .padding()
        }
        .navigationTitle(artist)
        .task(id: model.libraryVersion) {
            albums = ((try? await model.client?.albums()) ?? []).filter { $0.artist == artist }
            videos = (try? await model.client?.musicVideos(artist: artist)) ?? []
        }
    }
}
