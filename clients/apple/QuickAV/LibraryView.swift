import QuickAVKit
import SwiftUI

/// The library: home and one tab per category, plus search and settings. Each tab has its
/// own navigation stack with the shared routes.
struct LibraryView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The music player, shared by all tabs.
    @State private var music = MusicPlayer()
    /// The search text, kept here so it survives switching tabs.
    @State private var searchText = ""

    /// The horizontal size class: compact on iPhone (and narrow iPad windows).
    @Environment(\.horizontalSizeClass) private var sizeClass

    /// Four tabs on iPhone; a sidebar with a tab per category elsewhere.
    var body: some View {
        Group {
            if sizeClass == .compact {
                compactTabs
            } else {
                fullTabs
            }
        }
        .environment(music)
        .safeAreaInset(edge: .bottom) {
            if music.current != nil { MiniPlayer().padding() }
        }
    }

    /// iPhone: Home, Library (a category list), Search and Settings.
    private var compactTabs: some View {
        TabView {
            Tab("Home", systemImage: "house") { stack { HomeView() } }
            Tab("Library", systemImage: "square.stack") { stack { LibraryIndexView() } }
            Tab("Settings", systemImage: "gear") { stack { SettingsView() } }
            Tab(role: .search) { stack { SearchView(query: $searchText).navigationTitle("Search") } }
        }
    }

    /// iPad, Mac and Apple TV: a sidebar (or top tabs) with a tab per category.
    private var fullTabs: some View {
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
            Tab(role: .search) { stack { SearchView(query: $searchText).navigationTitle("Search") } }
        }
        .tabViewStyle(.sidebarAdaptable)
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
                    case .category(let category): CategoryRootView(category: category).navigationTitle(category.rawValue.capitalized)
                    }
                }
        }
    }
}
