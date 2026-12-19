import QuickAVKit
import SwiftUI

/// A paged grid of one category (Movies, Standalone).
struct CategoryGridView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The category.
    let category: QuickAVKit.Category
    /// The pages loaded so far (created when the view appears, with the server's client).
    @State private var pager: ItemPager?
    /// Page size.
    private let pageSize = 100

    /// The grid, or an empty state.
    var body: some View {
        ScrollView {
            if let pager {
                if pager.items.isEmpty && !pager.hasMore {
                    ContentUnavailableView("No \(category.rawValue)", systemImage: "film.stack")
                }
                ItemGrid(items: pager.items) { Task { await pager.loadMore() } }
            }
        }
        .task(id: model.libraryVersion) {
            let pager = self.pager ?? makePager()
            self.pager = pager
            await pager.reload()
        }
    }

    /// A pager over this category for the current profile and playability filter.
    private func makePager() -> ItemPager {
        ItemPager(pageSize: pageSize) { [model, category] offset, limit in
            guard let client = model.client else { return [] }
            return (try? await client.items(in: category, offset: offset, limit: limit, profile: model.profile?.id)) ?? []
        }
    }
}

/// A grid of groups (shows, channels, artists) with representative artwork.
struct GroupGrid<Destination: Hashable>: View {
    /// The groups.
    let groups: [QuickAVKit.Group]
    /// The navigation value of a group.
    let destination: (QuickAVKit.Group) -> Destination
    /// The placeholder symbol.
    var symbol = "tv"

    /// Adaptive columns of group cards.
    var body: some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: Platform.isTV ? 360 : 200), spacing: 16)], spacing: 20) {
            ForEach(groups) { group in
                NavigationLink(value: destination(group)) {
                    VStack(alignment: .leading, spacing: 6) {
                        ArtworkView(item: group.representative, placeholder: symbol)
                            .aspectRatio(16 / 9, contentMode: .fit)
                            .clipShape(RoundedRectangle(cornerRadius: 8))
                        Text(group.title).font(.headline).lineLimit(2)
                        Text("\(group.count) item\(group.count == 1 ? "" : "s")").font(.caption).foregroundStyle(.secondary)
                    }
                }
                .cardButtonStyle()
            }
        }
        .padding()
    }
}

/// Navigation destinations inside the library.
enum Route: Hashable {
    /// A show's seasons.
    case show(String)
    /// A season's episodes.
    case season(show: String, season: Int, title: String)
    /// A channel's episodes.
    case channel(String)
    /// An album's tracks.
    case album(QuickAVKit.Album)
    /// An artist's albums and videos.
    case artist(String)
    /// A whole category (from Home).
    case category(QuickAVKit.Category)
    /// The server screen (top-right button).
    case servers
    /// The profile screen (top-right button).
    case profiles
}

/// The root view of a category, shared by the sidebar tabs and the iPhone's Library list.
struct CategoryRootView: View {
    /// The category.
    let category: QuickAVKit.Category

    /// The category's browse view.
    var body: some View {
        switch category {
        case .movies, .standalone: CategoryGridView(category: category)
        case .shows: ShowsView()
        case .channels: ChannelsView()
        case .music: MusicView()
        }
    }
}

/// The categories on Home, until the category tiles replace them (Design.md §5.1).
struct CategoryLinks: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model

    /// One link per category with items.
    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            ForEach(model.categories.filter { $0.count > 0 }) { entry in
                if let category = entry.category {
                    NavigationLink(value: Route.category(category)) {
                        Label(entry.title, systemImage: Self.symbol(category))
                            .font(.title3)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
            }
        }
    }

    /// The symbol of a category (Design.md §3.3).
    static func symbol(_ category: QuickAVKit.Category) -> String {
        switch category {
        case .movies: "film"
        case .shows: "tv"
        case .channels: "play.rectangle.on.rectangle"
        case .standalone: "video"
        case .music: "music.note"
        }
    }
}

/// The Shows tab: show → seasons → episodes.
struct ShowsView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The shows.
    @State private var shows: [QuickAVKit.Group] = []

    /// The grid of shows.
    var body: some View {
        ScrollView { GroupGrid(groups: shows, destination: { Route.show($0.key) }) }
            .task(id: model.libraryVersion) { shows = (try? await model.client?.shows()) ?? [] }
    }
}

/// A show's seasons.
struct SeasonsView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The show.
    let show: String
    /// The seasons.
    @State private var seasons: [QuickAVKit.Group] = []

    /// The list of seasons.
    var body: some View {
        List(seasons) { season in
            NavigationLink(value: Route.season(show: show, season: Int(season.key) ?? 0, title: season.title)) {
                LabeledContent(season.title, value: "\(season.count) episodes")
            }
        }
        .navigationTitle(show)
        .task(id: model.libraryVersion) { seasons = (try? await model.client?.seasons(show: show)) ?? [] }
    }
}

/// A season's episodes.
struct EpisodesView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The show.
    let show: String
    /// The season number.
    let season: Int
    /// The season title.
    let title: String
    /// The episodes.
    @State private var episodes: [Item] = []

    /// The grid of episodes.
    var body: some View {
        ScrollView { ItemGrid(items: episodes) }
            .navigationTitle("\(show) – \(title)")
            .task(id: model.libraryVersion) { episodes = (try? await model.client?.episodes(show: show, season: season, profile: model.profile?.id)) ?? [] }
    }
}

/// The Channels tab.
struct ChannelsView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The channels.
    @State private var channels: [QuickAVKit.Group] = []

    /// The grid of channels.
    var body: some View {
        ScrollView { GroupGrid(groups: channels, destination: { Route.channel($0.key) }, symbol: "play.rectangle") }
            .task(id: model.libraryVersion) { channels = (try? await model.client?.channels()) ?? [] }
    }
}

/// A channel's episodes, optionally filtered by grouping (Videos, Shorts, Live, …).
struct ChannelView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The channel.
    let channel: String
    /// The groupings.
    @State private var groupings: [QuickAVKit.Group] = []
    /// The selected grouping (`nil`: all).
    @State private var grouping: String?
    /// The episodes.
    @State private var episodes: [Item] = []

    /// A grouping picker above the episode grid.
    var body: some View {
        ScrollView {
            if groupings.count > 1 {
                Picker("Show", selection: $grouping) {
                    Text("All").tag(String?.none)
                    ForEach(groupings) { Text($0.title).tag(Optional($0.key)) }
                }
                .pickerStyle(.segmented)
                .padding(.horizontal)
            }
            ItemGrid(items: episodes)
        }
        .navigationTitle(channel)
        .task(id: model.libraryVersion) { groupings = (try? await model.client?.groupings(channel: channel)) ?? [] }
        .task(id: "\(model.libraryVersion)-\(grouping ?? "")") {
            episodes = (try? await model.client?.channelEpisodes(channel: channel, grouping: grouping, limit: 1000, profile: model.profile?.id)) ?? []
        }
    }
}
