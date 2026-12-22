import QuickAVKit
import SwiftUI

/// A show's page (Design.md §5.4.2): the watched toggle, the next episode, a row with every
/// episode not yet played, and the seasons; the show's background image behind it all.
struct ShowPage: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The show.
    let show: String
    /// Every episode, with the profile's state.
    @State private var episodes: [Item] = []
    /// The seasons.
    @State private var seasons: [QuickAVKit.Group] = []
    /// The player, when an episode plays.
    @State private var playing: PlaybackRequest?

    /// The episodes not yet played, in order.
    private var unplayed: [Item] { episodes.filter { $0.state?.watched != true } }

    /// The page.
    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 28) {
                WatchedToggle(items: episodes) { await load() }
                if let next = unplayed.first {
                    NextEpisodeView(item: next, play: { play(next, from: $0) }, changed: load)
                }
                EpisodeRow(items: unplayed) { play($0) }
                if !seasons.isEmpty {
                    VStack(alignment: .leading, spacing: 12) {
                        Text("Seasons").font(.title2.bold())
                        ScrollView(.horizontal, showsIndicators: false) {
                            LazyHStack(alignment: .top, spacing: Platform.isTV ? 40 : 16) {
                                ForEach(seasons) { season in
                                    NavigationLink(value: Route.season(show: show, season: Int(season.key) ?? 0, title: season.title)) {
                                        GroupCard(group: season, symbol: "tv", line: "\(season.count) episode\(season.count == 1 ? "" : "s")")
                                    }
                                    .cardButtonStyle()
                                    .frame(width: Platform.isTV ? 360 : 200)
                                    .accessibilityIdentifier("show.season")
                                }
                            }
                        }
                    }
                }
            }
            .padding()
        }
        .background { PageBackground(item: episodes.first?.id, scope: .show) }
        .navigationTitle(show)
        .videoPlayer($playing)
        .task(id: "\(model.libraryVersion)-\(model.stateVersion)") { await load() }
        .onChange(of: playing == nil) { _, closed in if closed { Task { await load() } } }
    }

    /// Loads the episodes (with state) and the seasons.
    private func load() async {
        guard let client = model.client else { return }
        async let all = client.showEpisodes(show: show, profile: model.profile?.id)
        async let groups = client.seasons(show: show)
        episodes = (try? await all) ?? episodes
        seasons = (try? await groups) ?? seasons
    }

    /// Plays an episode from its saved position.
    private func play(_ item: Item) {
        Task { playing = await playbackRequest(for: item, model: model) }
    }

    /// Plays an episode from a position (the next episode's Play line and chapters).
    private func play(_ item: Item, from position: Double) {
        Task { playing = await playbackRequest(for: item, model: model, from: position) }
    }
}

/// A channel's page (Design.md §5.4.3): the watched toggle, the next episode, a row with the
/// next 10 episodes not yet played, and "All Episodes".
struct ChannelPage: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The channel.
    let channel: String
    /// Every episode, with the profile's state.
    @State private var episodes: [Item] = []
    /// The player, when an episode plays.
    @State private var playing: PlaybackRequest?

    /// The episodes not yet played, in order.
    private var unplayed: [Item] { episodes.filter { $0.state?.watched != true } }

    /// The page.
    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 28) {
                WatchedToggle(items: episodes) { await load() }
                if let next = unplayed.first {
                    NextEpisodeView(item: next, play: { play(next, from: $0) }, changed: load)
                }
                EpisodeRow(items: Array(unplayed.prefix(10))) { play($0) }
                NavigationLink(value: Route.channelEpisodes(channel)) {
                    Label("All Episodes", systemImage: "list.bullet")
                }
                .accessibilityIdentifier("channel.allEpisodes")
            }
            .padding()
        }
        .background { PageBackground(item: episodes.first?.id, scope: .channel) }
        .navigationTitle(channel)
        .videoPlayer($playing)
        .task(id: "\(model.libraryVersion)-\(model.stateVersion)") { await load() }
        .onChange(of: playing == nil) { _, closed in if closed { Task { await load() } } }
    }

    /// Loads the episodes with state.
    private func load() async {
        guard let client = model.client else { return }
        episodes = (try? await client.channelEpisodes(channel: channel, limit: 10_000, profile: model.profile?.id)) ?? episodes
    }

    /// Plays an episode from its saved position.
    private func play(_ item: Item) {
        Task { playing = await playbackRequest(for: item, model: model) }
    }

    /// Plays an episode from a position (the next episode's Play line and chapters).
    private func play(_ item: Item, from position: Double) {
        Task { playing = await playbackRequest(for: item, model: model, from: position) }
    }
}

/// The next episode at the top of a show or channel page, in the detail page's layout
/// with the show's or channel's description in the info view (Design.md §5.5.5, Q-UX-44).
struct NextEpisodeView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The episode.
    let item: Item
    /// Plays it from a position in seconds.
    let play: (Double) -> Void
    /// Reloads the page after watched or favourite changed.
    let changed: () async -> Void
    /// The episode's details, once loaded.
    @State private var detail: ItemDetail?

    /// The summary.
    var body: some View {
        DetailSummary(
            item: item,
            detail: detail,
            description: detail?.metadata.showDescription ?? detail?.metadata.longDescription ?? detail?.metadata.description,
            playIdentifier: "next.play",
            play: play,
            changed: changed
        )
        .task(id: "\(item.id)-\(model.libraryVersion)-\(model.stateVersion)") {
            detail = try? await model.client?.item(item.id, profile: model.profile?.id)
        }
    }
}

/// A long horizontal row of episodes, each with a frame 5 minutes in, its code, title and
/// length, and a progress bar when started; choosing one plays it (Q-UX-29).
struct EpisodeRow: View {
    /// The episodes.
    let items: [Item]
    /// Plays an episode.
    let play: (Item) -> Void

    /// The row.
    var body: some View {
        if !items.isEmpty {
            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(alignment: .top, spacing: Platform.isTV ? 40 : 16) {
                    ForEach(items) { item in
                        Button { play(item) } label: { EpisodeCard(item: item) }
                            .cardButtonStyle()
                            .frame(width: Platform.isTV ? 400 : 240)
                            .accessibilityIdentifier("episode.card")
                    }
                }
            }
            .accessibilityIdentifier("episode.row")
        }
    }
}

/// One episode in a row: frame, code, title and length.
struct EpisodeCard: View {
    /// The episode.
    let item: Item

    /// The frame and the lines below it.
    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            TileFace { StreamFrameView(item: item, position: FrameStore.episodePosition(of: item), store: .episodes) }
                .overlay(alignment: .bottom) { EpisodeProgress(item: item) }
            if let code = episodeCode(item) {
                Text(code).font(.caption.bold()).foregroundStyle(.secondary)
            }
            Text(item.title).font(.headline).lineLimit(1)
            if let length = formatDuration(item.durationSeconds) {
                Text(length).font(.caption).foregroundStyle(.secondary)
            }
        }
        .accessibilityElement(children: .combine)
    }
}

/// The resume progress of an episode, when started.
struct EpisodeProgress: View {
    /// The episode.
    let item: Item

    /// A thin bar at the bottom of the frame.
    var body: some View {
        if let position = item.state?.positionSeconds, position > 0, let duration = item.durationSeconds, duration > 0 {
            ProgressView(value: min(position / duration, 1))
                .tint(.accentColor)
                .padding(8)
        }
    }
}

/// An episode written out: `Season 2 · Episode 4` for shows, `Episode 12` for channels.
func episodeCode(_ item: Item) -> String? { DetailText.episodeLabel(item) }

/// A season's episodes (Design.md §5.4.2): the watched toggle, then the episodes, with the
/// sort and filter button (Q-UX-30).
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
    /// The sort and filter choices (shared by all seasons, kept on the device).
    @State private var options = ListOptionsStore().options(for: .seasonEpisodes)
    /// What the episodes can be filtered by.
    @State private var choices: FilterChoices?

    /// The toggle and the grid.
    var body: some View {
        ScrollView {
            WatchedToggle(items: episodes) { await load() }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal)
            if episodes.isEmpty && options.isFiltering {
                ContentUnavailableView("No matching episodes", systemImage: "line.3.horizontal.decrease.circle")
            }
            ItemGrid(items: episodes)
        }
        .navigationTitle("\(show) – \(title)")
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                SortFilterMenu(options: $options, choices: choices, naturalLabel: "Episode")
            }
        }
        .onChange(of: options) { _, new in ListOptionsStore().save(new, for: .seasonEpisodes) }
        .task(id: "\(model.libraryVersion)-\(options.hashValue)") { await load() }
        .task { choices = try? await model.client?.filters(for: .shows) }
    }

    /// Loads the episodes with the choices.
    private func load() async {
        episodes = (try? await model.client?.episodes(show: show, season: season, options: options, profile: model.profile?.id)) ?? []
    }
}

/// A channel's "All Episodes" (Design.md §5.4.3): the watched toggle and every episode,
/// with the sort and filter button; the grouping (Videos, Shorts, …) is one of the filters.
struct ChannelEpisodesView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The channel.
    let channel: String
    /// The episodes.
    @State private var episodes: [Item] = []
    /// The channel's groupings.
    @State private var groupings: [QuickAVKit.Group] = []
    /// The chosen grouping (`nil`: all).
    @State private var grouping: String?
    /// The sort and filter choices (shared by all channels, kept on the device).
    @State private var options = ListOptionsStore().options(for: .channelEpisodes)
    /// What the episodes can be filtered by.
    @State private var choices: FilterChoices?

    /// The toggle and the grid.
    var body: some View {
        ScrollView {
            WatchedToggle(items: episodes) { await load() }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal)
            if episodes.isEmpty && (options.isFiltering || grouping != nil) {
                ContentUnavailableView("No matching episodes", systemImage: "line.3.horizontal.decrease.circle")
            }
            ItemGrid(items: episodes)
        }
        .navigationTitle(channel)
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                SortFilterMenu(options: $options, choices: choices, naturalLabel: "Episode", groupings: groupings, grouping: $grouping)
            }
        }
        .onChange(of: options) { _, new in ListOptionsStore().save(new, for: .channelEpisodes) }
        .task(id: "\(model.libraryVersion)-\(options.hashValue)-\(grouping ?? "")") { await load() }
        .task {
            choices = try? await model.client?.filters(for: .channels)
            groupings = (try? await model.client?.groupings(channel: channel)) ?? []
        }
    }

    /// Loads the episodes with the choices.
    private func load() async {
        episodes = (try? await model.client?.channelEpisodes(channel: channel, grouping: grouping, options: options, limit: 10_000, profile: model.profile?.id)) ?? []
    }
}
