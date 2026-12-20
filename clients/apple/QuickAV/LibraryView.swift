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

/// The tabs of the library (Design.md §5.3).
enum LibraryTab: Hashable {
    /// Home.
    case home
    /// Current or Last.
    case current
    /// Search.
    case search
}

/// The library: the Home, Current/Last and Search tabs (Design.md §5.3) on every device:
/// a bottom bar on the iPhone, a top bar on iPad and Apple TV, the toolbar on the Mac. Each
/// tab has its own navigation stack with the shared routes and the top-right buttons.
struct LibraryView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The music player, shared by all tabs.
    @State private var music = MusicPlayer()
    /// The search text, kept here so it survives switching tabs.
    @State private var searchText = ""
    /// The item opened from a link, if any.
    @State private var opened: OpenedItem?
    /// The selected tab.
    @State private var tab = LibraryTab.home

    /// The tabs; Current/Last only once something has been played.
    var body: some View {
        TabView(selection: $tab) {
            Tab("Home", systemImage: "house", value: LibraryTab.home) { stack { HomeView(tab: $tab) } }
            if isPlaying || model.lastItem != nil {
                Tab(isPlaying ? "Current" : "Last", systemImage: "play.circle", value: LibraryTab.current) { stack { CurrentView() } }
            }
            Tab(value: LibraryTab.search, role: .search) { stack { SearchView(query: $searchText).navigationTitle("Search") } }
        }
        .safeAreaInset(edge: .bottom) { miniPlayer }
        .onAppear { AppAudio.shared.music = music }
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

    /// Whether music or a video (in Home's tile) is going on.
    private var isPlaying: Bool {
        music.current != nil || NowPlaying.shared.video != nil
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

    /// Wraps a tab's root view in a navigation stack with the library's destinations.
    private func stack<Content: View>(@ViewBuilder content: () -> Content) -> some View {
        NavigationStack {
            content()
                .libraryButtons()
                .navigationDestination(for: Item.self) { ItemDetailView(item: $0).libraryButtons() }
                .navigationDestination(for: Route.self) { route in
                    switch route {
                    case .show(let show): ShowPage(show: show).libraryButtons()
                    case .season(let show, let season, let title): EpisodesView(show: show, season: season, title: title).libraryButtons()
                    case .channel(let channel): ChannelPage(channel: channel).libraryButtons()
                    case .channelEpisodes(let channel): ChannelEpisodesView(channel: channel).libraryButtons()
                    case .album(let album): AlbumView(album: album).libraryButtons()
                    case .artist(let artist): ArtistView(artist: artist).libraryButtons()
                    case .category(let category): CategoryRootView(category: category).navigationTitle(category.rawValue.capitalized).libraryButtons()
                    case .servers: ServerPickerView(embedded: true)
                    case .profiles: ProfilePickerView(embedded: true)
                    }
                }
        }
    }
}
