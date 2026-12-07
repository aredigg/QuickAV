import QuickAVKit
import SwiftUI
#if os(tvOS)
import TVServices
#endif

/// An item opened from a `quickav://` link, shown over the library.
struct OpenedItem: Identifiable {
    /// The item.
    let item: Item
    /// Start playback right away.
    let play: Bool
    /// The item ID (`Identifiable`).
    var id: Int { item.id }
}

/// The library: home and one tab per category, plus search and settings. Each tab has its
/// own navigation stack with the shared routes.
struct LibraryView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The music player, shared by all tabs.
    @State private var music = MusicPlayer()
    /// The search text, kept here so it survives switching tabs.
    @State private var searchText = ""
    /// The item opened from a link, if any.
    @State private var opened: OpenedItem?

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
        .safeAreaInset(edge: .bottom) { miniPlayer }
        .task(id: model.pendingLink?.url) { await openPendingLink() }
        #if os(tvOS)
        .fullScreenCover(item: $opened) { linked($0) }
        // The Top Shelf shows these rows; ask tvOS to reload it when they change.
        .onChange(of: model.continueWatching) { TVTopShelfContentProvider.topShelfContentDidChange() }
        .onChange(of: model.upNext) { TVTopShelfContentProvider.topShelfContentDidChange() }
        #else
        .sheet(item: $opened) { linked($0) }
        #endif
        // Outermost, so the mini player (a safe-area inset) and presented screens see it.
        .environment(music)
    }

    /// The mini player while music plays.
    @ViewBuilder private var miniPlayer: some View {
        if music.current != nil { MiniPlayer().padding() }
    }

    /// Looks up the item of a pending link and shows it.
    ///
    /// The link is cleared only after the lookup: it is this task's `id`, so clearing it
    /// first would cancel the task (and its request) before the item could be shown.
    private func openPendingLink() async {
        guard let link = model.pendingLink, let client = model.client else { return }
        let detail = try? await client.item(link.item, profile: model.profile?.id)
        guard !Task.isCancelled else { return }
        if model.pendingLink == link { model.pendingLink = nil }
        if let detail { opened = OpenedItem(item: detail.item, play: link.play) }
    }

    /// The details of a linked item in their own navigation stack (Menu/Done closes it).
    private func linked(_ opened: OpenedItem) -> some View {
        NavigationStack {
            ItemDetailView(item: opened.item, autoplay: opened.play)
                // This screen covers the library's mini player; music started here needs one.
                .safeAreaInset(edge: .bottom) { miniPlayer }
                #if !os(tvOS)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) { Button("Done") { self.opened = nil } }
                }
                #endif
        }
        #if os(tvOS)
        // tvOS full-screen covers are transparent; the library must not show through.
        .background(Color.black.ignoresSafeArea())
        #endif
        .environment(model)
        .environment(music)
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
