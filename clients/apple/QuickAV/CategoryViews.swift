import QuickAVKit
import SwiftUI

/// A paged grid of one category (Movies, Standalone), with the sort and filter button
/// (Design.md §5.4.1); the choices are kept per category on the device.
struct CategoryGridView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The category.
    let category: QuickAVKit.Category
    /// The pages loaded so far (made again when the choices change; refreshed in place when
    /// the library changes).
    @State private var pager: ItemPager?
    /// The sort and filter choices.
    @State private var options: ListOptions
    /// What the category can be filtered by.
    @State private var choices: FilterChoices?
    /// Page size.
    private let pageSize = 100

    /// A grid with the category's saved choices.
    init(category: QuickAVKit.Category) {
        self.category = category
        _options = State(initialValue: ListOptionsStore().options(for: category))
    }

    /// The grid, or an empty state.
    var body: some View {
        ScrollView {
            if let pager {
                if pager.items.isEmpty && !pager.hasMore {
                    if options.isFiltering {
                        ContentUnavailableView("Nothing matches", systemImage: "line.3.horizontal.decrease.circle")
                    } else {
                        ContentUnavailableView("No \(category.rawValue)", systemImage: "film.stack")
                    }
                }
                ItemGrid(items: pager.items) { Task { await pager.loadMore() } }
            }
        }
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                SortFilterMenu(options: $options, choices: choices)
            }
        }
        .onChange(of: options) { _, new in ListOptionsStore().save(new, for: category) }
        // Other choices make another list. A library change refreshes this one in place, so
        // the grid keeps its place and focus (it used to empty and start at the top).
        .task(id: options) {
            let pager = makePager()
            self.pager = pager
            await pager.reload()
        }
        .onChange(of: model.libraryVersion) { Task { await pager?.refresh() } }
        .task { choices = try? await model.client?.filters(for: category) }
    }

    /// A pager over this category with the current choices and profile.
    private func makePager() -> ItemPager {
        ItemPager(pageSize: pageSize) { [model, category, options] offset, limit in
            guard let client = model.client else { return [] }
            return (try? await client.items(in: category, options: options, offset: offset, limit: limit, profile: model.profile?.id)) ?? []
        }
    }
}

/// A grid of shows or channels: the same cards and size as Movies (Design.md §5.4.2).
struct GroupGrid<Destination: Hashable>: View {
    /// The groups.
    let groups: [QuickAVKit.Group]
    /// The navigation value of a group.
    let destination: (QuickAVKit.Group) -> Destination
    /// The placeholder symbol.
    var symbol = "tv"

    /// Adaptive columns of group cards.
    var body: some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: Platform.isTV ? 360 : 160), spacing: Platform.isTV ? 40 : 16)], spacing: Platform.isTV ? 48 : 20) {
            ForEach(groups) { group in
                NavigationLink(value: destination(group)) {
                    GroupCard(group: group, symbol: symbol, line: [group.year.map(String.init), group.genre].compactMap { $0 }.joined(separator: " · "))
                }
                .cardButtonStyle()
            }
        }
        .padding()
    }
}

/// A group's card: its artwork (the first episode's), its name and one line below.
struct GroupCard: View {
    /// The group.
    let group: QuickAVKit.Group
    /// The placeholder symbol.
    let symbol: String
    /// The line below the name (year · genre, or the episode count).
    let line: String

    /// Artwork, name and line.
    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            ArtworkView(item: group.representative, placeholder: symbol)
                .aspectRatio(16 / 9, contentMode: .fit)
                .clipShape(RoundedRectangle(cornerRadius: 8))
            Text(group.title).font(.headline).lineLimit(2)
            if !line.isEmpty {
                Text(line).font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
        }
        .accessibilityElement(children: .combine)
    }
}

/// Navigation destinations inside the library.
enum Route: Hashable {
    /// A show's page.
    case show(String)
    /// A season's episodes.
    case season(show: String, season: Int, title: String)
    /// A channel's page.
    case channel(String)
    /// A channel's "All Episodes".
    case channelEpisodes(String)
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

/// One tile per category with something in it, in the server's order (Design.md §5.1;
/// empty categories are hidden, Q-UX-14).
struct CategoryTiles: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The layout: one per row in A, all in one row in B (Design.md §2.1).
    @Environment(\.screenLayout) private var layout

    /// The category tiles.
    var body: some View {
        if layout == .b {
            HStack(alignment: .top, spacing: Platform.isTV ? 48 : 20) { tiles }
        } else {
            tiles
        }
    }

    /// One tile per category with something in it.
    private var tiles: some View {
        ForEach(model.categories.filter { $0.count > 0 }) { entry in
            if let category = entry.category {
                NavigationLink(value: Route.category(category)) {
                    TileLabel(name: entry.title, icon: .symbol(Self.symbol(category)))
                }
                .cardButtonStyle()
                .accessibilityLabel(entry.title)
                .frame(maxWidth: .infinity)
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

/// The Shows grid, with the sort and filter button; a show opens its page (Design.md
/// §5.4.2).
struct ShowsView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The shows.
    @State private var shows: [QuickAVKit.Group] = []
    /// The sort and filter choices.
    @State private var options = ListOptionsStore().options(for: .shows)
    /// What shows can be filtered by.
    @State private var choices: FilterChoices?

    /// The grid of shows.
    var body: some View {
        ScrollView {
            if shows.isEmpty && options.isFiltering {
                ContentUnavailableView("Nothing matches", systemImage: "line.3.horizontal.decrease.circle")
            }
            GroupGrid(groups: shows, destination: { Route.show($0.key) })
        }
        .toolbar {
            ToolbarItem(placement: .primaryAction) { SortFilterMenu(options: $options, choices: choices) }
        }
        .onChange(of: options) { _, new in ListOptionsStore().save(new, for: .shows) }
        .task(id: "\(model.libraryVersion)-\(options.hashValue)") {
            shows = (try? await model.client?.shows(options: options, profile: model.profile?.id)) ?? []
        }
        .task { choices = try? await model.client?.filters(for: .shows) }
    }
}

/// The Channels grid, like Shows (Design.md §5.4.3).
struct ChannelsView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The channels.
    @State private var channels: [QuickAVKit.Group] = []
    /// The sort and filter choices.
    @State private var options = ListOptionsStore().options(for: .channels)
    /// What channels can be filtered by.
    @State private var choices: FilterChoices?

    /// The grid of channels.
    var body: some View {
        ScrollView {
            if channels.isEmpty && options.isFiltering {
                ContentUnavailableView("Nothing matches", systemImage: "line.3.horizontal.decrease.circle")
            }
            GroupGrid(groups: channels, destination: { Route.channel($0.key) }, symbol: "play.rectangle")
        }
        .toolbar {
            ToolbarItem(placement: .primaryAction) { SortFilterMenu(options: $options, choices: choices) }
        }
        .onChange(of: options) { _, new in ListOptionsStore().save(new, for: .channels) }
        .task(id: "\(model.libraryVersion)-\(options.hashValue)") {
            channels = (try? await model.client?.channels(options: options, profile: model.profile?.id)) ?? []
        }
        .task { choices = try? await model.client?.filters(for: .channels) }
    }
}
