import QuickAVKit
import SwiftUI

/// The library: home and one tab per category, plus search and settings. Each tab has its
/// own navigation stack with the shared routes.
struct LibraryView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The music player, shared by all tabs.
    @State private var music = MusicPlayer()

    /// A sidebar on macOS and iPad, a tab bar on iPhone and Apple TV.
    var body: some View {
        TabView {
            Tab("Home", systemImage: "house") { stack { HomeView() } }
            TabSection("Library") {
                Tab("Movies", systemImage: "film") { stack { CategoryGridView(category: .movies).navigationTitle("Movies") } }
                Tab("Shows", systemImage: "tv") { stack { ShowsView().navigationTitle("Shows") } }
                Tab("Channels", systemImage: "play.rectangle.on.rectangle") { stack { ChannelsView().navigationTitle("Channels") } }
                Tab("Standalone", systemImage: "video") { stack { CategoryGridView(category: .standalone).navigationTitle("Standalone") } }
                Tab("Music", systemImage: "music.note") { stack { MusicView().navigationTitle("Music") } }
            }
            Tab("Settings", systemImage: "gear") { stack { SettingsView() } }
            Tab(role: .search) { stack { SearchView().navigationTitle("Search") } }
        }
        .tabViewStyle(.sidebarAdaptable)
        .environment(music)
        .safeAreaInset(edge: .bottom) {
            if music.current != nil { MiniPlayer().padding() }
        }
    }

    /// Wraps a tab's root view in a navigation stack with the library's destinations.
    private func stack<Content: View>(@ViewBuilder content: () -> Content) -> some View {
        NavigationStack {
            content()
                .navigationDestination(for: Item.self) { ItemDetailView(item: $0) }
                .navigationDestination(for: Route.self) { route in
                    switch route {
                    case .show(let show): SeasonsView(show: show)
                    case .season(let show, let season, let title): EpisodesView(show: show, season: season, title: title)
                    case .channel(let channel): ChannelView(channel: channel)
                    case .album(let album): AlbumView(album: album)
                    case .artist(let artist): ArtistView(artist: artist)
                    }
                }
        }
    }
}
