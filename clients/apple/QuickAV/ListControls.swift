import QuickAVKit
import SwiftUI

/// The sort and filter button of a list (Design.md §5.4.1, Q-UX-28): a system menu with
/// the order, Reverse and the filters this list has values for. The symbol is filled while
/// a filter is on.
struct SortFilterMenu: View {
    /// The list's choices.
    @Binding var options: ListOptions
    /// What the list can be filtered by (from the server); `nil` while loading.
    let choices: FilterChoices?
    /// The name of the list's own order when it is not by title ("Episode" for episode
    /// lists); `nil` for grids, whose own order is by title.
    var naturalLabel: String?
    /// A channel's groupings (Videos, Shorts, …), as a filter of "All episodes".
    var groupings: [QuickAVKit.Group] = []
    /// The chosen grouping, when the list has groupings.
    var grouping: Binding<String?>?

    /// Whether any filter is on, the grouping included.
    private var filtering: Bool {
        options.isFiltering || grouping?.wrappedValue != nil
    }

    /// The menu and its button.
    var body: some View {
        Menu {
            Picker("Sort", selection: $options.sort) {
                if let naturalLabel {
                    Text(naturalLabel).tag(ListOptions.Sort.natural)
                    Text("Title").tag(ListOptions.Sort.title)
                } else {
                    Text("Title").tag(ListOptions.Sort.natural)
                }
                Text("Date").tag(ListOptions.Sort.date)
            }
            Toggle("Reverse", isOn: $options.reverse)
            Section("Filter") { filters }
            if filtering {
                Button("Clear Filters", systemImage: "xmark.circle", role: .destructive) {
                    options = ListOptions(sort: options.sort, reverse: options.reverse)
                    grouping?.wrappedValue = nil
                }
            }
        } label: {
            Label("Sort and Filter", systemImage: filtering ? "line.3.horizontal.decrease.circle.fill" : "line.3.horizontal.decrease.circle")
        }
        .accessibilityIdentifier("list.sortFilter")
    }

    /// The filters with values in this list.
    @ViewBuilder private var filters: some View {
        if let grouping, groupings.count > 1 {
            Picker("Grouping", selection: grouping) {
                Text("All").tag(String?.none)
                ForEach(groupings) { Text($0.title).tag(Optional($0.key)) }
            }
            .pickerStyle(.menu)
        }
        if let choices {
            if !choices.genres.isEmpty {
                Picker("Genre", selection: $options.genre) {
                    Text("Any").tag(String?.none)
                    ForEach(choices.genres, id: \.self) { Text($0).tag(Optional($0)) }
                }
                .pickerStyle(.menu)
            }
            if choices.uhd { Toggle("4K", isOn: $options.uhd) }
            if choices.hdr { Toggle("HDR", isOn: $options.hdr) }
            if !choices.people.isEmpty {
                Picker("People", selection: $options.person) {
                    Text("Anyone").tag(String?.none)
                    ForEach(choices.people, id: \.self) { Text($0).tag(Optional($0)) }
                }
                .pickerStyle(.menu)
            }
            if !choices.decades.isEmpty {
                Picker("Decade", selection: $options.decade) {
                    Text("Any").tag(Int?.none)
                    ForEach(choices.decades, id: \.self) { Text(verbatim: "\($0)s").tag(Optional($0)) }
                }
                .pickerStyle(.menu)
            }
        }
        Toggle("Unwatched", isOn: $options.unwatched)
        Toggle("Favourites", isOn: $options.favorites)
    }
}

/// The watched/unwatched toggle at the start of a show, season, channel or episode list
/// (Design.md §5.4.2, Q-UX-29): filled when everything listed is watched; it marks
/// everything listed watched, or unwatched when all are watched already.
struct WatchedToggle: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// What the view lists (filters applied).
    let items: [Item]
    /// Reloads the view after marking.
    let changed: () async -> Void

    /// Whether everything listed is watched.
    private var allWatched: Bool {
        !items.isEmpty && items.allSatisfy { $0.state?.watched == true }
    }

    /// The toggle.
    var body: some View {
        Button {
            Task { await toggle() }
        } label: {
            Label(allWatched ? "Watched" : "Mark as Watched", systemImage: allWatched ? "checkmark.circle.fill" : "checkmark.circle")
        }
        .buttonStyle(.bordered)
        .disabled(items.isEmpty || model.profile == nil)
        .accessibilityIdentifier("list.watched")
        .accessibilityAddTraits(allWatched ? .isSelected : [])
        .accessibilityRemoveTraits(allWatched ? [] : .isSelected)
    }

    /// Marks everything listed, then reloads.
    private func toggle() async {
        guard let client = model.client, let profile = model.profile else { return }
        _ = try? await client.markWatched(profile: profile.id, items: items.map(\.id), watched: !allWatched)
        await changed()
    }
}

/// The player for an item, from `position`, or else its saved position (from the start
/// once watched).
@MainActor
func playbackRequest(for item: Item, model: AppModel, from position: Double? = nil) async -> PlaybackRequest? {
    guard let client = model.client else { return nil }
    let start = position ?? (item.state?.watched == true ? 0 : item.state?.positionSeconds ?? 0)
    return PlaybackRequest(item: item, url: client.streamURL(item: item.id), headers: await client.playbackHeaders(), start: start)
}

extension View {
    /// Presents the video player for `request`: a sheet on the Mac, full screen elsewhere.
    func videoPlayer(_ request: Binding<PlaybackRequest?>) -> some View {
        #if os(macOS)
        sheet(item: request) { PlayerView(request: $0).frame(minWidth: SystemPlayer.initialSize.width, minHeight: SystemPlayer.initialSize.height) }
        #else
        fullScreenCover(item: request) { PlayerView(request: $0) }
        #endif
    }
}

/// A frame of an item's video at a position, taken from the stream and kept on the device
/// (Q-UX-33); the artwork for music, or when no frame can be taken.
struct StreamFrameView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The item.
    let item: Item
    /// Where in the video, in seconds.
    let position: Double
    /// Where the frames are kept (Home's Last frame and the episode frames apart, so they
    /// do not replace each other).
    let store: FrameStore
    /// How large artwork is decoded where it stands in for a frame.
    var artworkSize = ArtworkSize.card
    /// The frame, once loaded.
    @State private var frame: Image?
    /// Whether no frame could be taken.
    @State private var failed = false

    /// Whether the item is music (artwork instead of a frame).
    private var isMusic: Bool { item.category == QuickAVKit.Category.music.rawValue }

    /// The frame, the artwork, or the tile's background while loading.
    var body: some View {
        Group {
            if isMusic || failed {
                ArtworkView(item: item.id, placeholder: isMusic ? "music.note" : "film", size: artworkSize)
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
        guard !isMusic, let client = model.client, let server = model.server?.id else { return }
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

extension FrameStore {
    /// Frames 5 minutes into episodes (the show and channel pages).
    static let episodes = FrameStore(directory: FrameStore.standard.directory.deletingLastPathComponent().appending(path: "EpisodeFrames"))

    /// Where an episode's frame is taken: 5 minutes in, or the middle of episodes under
    /// 10 minutes (Design.md §5.4.2).
    static func episodePosition(of item: Item) -> Double {
        guard let duration = item.durationSeconds, duration > 0 else { return 300 }
        return duration < 600 ? duration / 2 : 300
    }
}

/// A background image filling the whole screen behind a page, dimmed under the text
/// (Design.md §3.4); nothing when there is none.
struct PageBackground: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The item the image is looked up from.
    let item: Int?
    /// What the image belongs to.
    let scope: APIClient.BackgroundScope
    /// The loaded picture.
    @State private var image: CGImage?

    /// The image and a dimming layer, or nothing.
    var body: some View {
        ZStack {
            if let image {
                Image(decorative: image, scale: 1).resizable().scaledToFill()
                Rectangle().fill(.background.opacity(0.75))
            }
        }
        .ignoresSafeArea()
        .task(id: item) {
            guard let item, let client = model.client else { return }
            image = await ArtworkCache.shared.image(for: client.backgroundURL(item: item, for: scope), headers: await client.playbackHeaders(), size: .background)
        }
    }
}
