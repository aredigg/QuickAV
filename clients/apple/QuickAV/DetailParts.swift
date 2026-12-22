import QuickAVKit
import SwiftUI

/// The top of a detail page (Design.md §5.5). Used by the detail page and, for the next
/// episode, by the show and channel pages (Q-UX-44).
///
/// - Layout A (§5.5.2): the artwork full width, the title, the episode line, length ·
///   genre · year, the Play line and the chapters; the info button opens the description,
///   stream tags, network and cast in a sheet.
/// - Layout B (§5.5.1): everything on the page, text on the left and the artwork on the
///   right: title, stream tags, episode line, length · genre · year, description, the Play
///   line, the chapters, the network and the cast.
struct DetailSummary: View {
    /// The layout.
    @Environment(\.screenLayout) private var layout
    /// The item (from the list, with the profile's state).
    let item: Item
    /// The full details, once loaded.
    let detail: ItemDetail?
    /// The description: the episode's own, or the show's or channel's on their pages.
    let description: String?
    /// The Play button's identifier (UI tests tell the pages apart by it).
    var playIdentifier = "detail.play"
    /// Plays from a position in seconds.
    let play: (Double) -> Void
    /// Called after watched or favourite changed (reloads the page).
    let changed: () async -> Void
    /// Whether the info view is open.
    @State private var showingInfo = false

    /// The profile's state, the details' when loaded.
    private var state: ItemState? { detail?.item.state ?? item.state }

    /// The summary in the layout's arrangement.
    var body: some View {
        Group {
            if layout == .b {
                HStack(alignment: .top, spacing: Platform.isTV ? 60 : 32) {
                    VStack(alignment: .leading, spacing: 12) { textB }
                        .frame(maxWidth: .infinity, alignment: .leading)
                    DetailArtwork(item: item)
                        .containerRelativeFrame(.horizontal) { width, _ in width * 0.38 }
                }
            } else {
                VStack(alignment: .leading, spacing: 12) {
                    DetailArtwork(item: item)
                    title
                    lines
                    playLine(info: { showingInfo = true })
                    chapters
                }
            }
        }
        .sheet(isPresented: $showingInfo) {
            DetailInfoView(item: item, detail: detail, description: description)
        }
    }

    /// Layout B's left side, in the order of Design.md §5.5.1.
    @ViewBuilder private var textB: some View {
        title
        if let detail { StreamTagsView(detail: detail) }
        lines
        if let description, !description.isEmpty {
            Text(description).lineLimit(Platform.isTV ? 6 : 8)
        }
        playLine(info: nil)
        chapters
        if let network = detail?.metadata.network, !network.isEmpty {
            Text(network).font(.headline).accessibilityIdentifier("detail.network")
        }
        if let people = detail?.metadata.people, !people.isEmpty {
            CastRow(people: people)
        }
    }

    /// The title.
    private var title: some View {
        Text(DetailText.title(item))
            .font(Platform.isTV ? .largeTitle.bold() : .title.bold())
            .lineLimit(3)
            .accessibilityIdentifier("detail.title")
    }

    /// The episode line and length · genre · year.
    @ViewBuilder private var lines: some View {
        if let line = DetailText.episodeLine(item) {
            Text(line).font(.headline).lineLimit(2)
        }
        let facts = DetailText.facts(item, genre: detail?.metadata.genre)
        if !facts.isEmpty {
            Text(facts).font(.subheadline).foregroundStyle(.secondary)
        }
    }

    /// The Play line, with the info button in layout A only.
    private func playLine(info: (() -> Void)?) -> some View {
        PlayLine(item: item, state: state, playable: detail?.playability?.playable != false, playIdentifier: playIdentifier, play: play, changed: changed, info: info)
    }

    /// The chapters, when the file has them.
    @ViewBuilder private var chapters: some View {
        if let chapters = detail?.chapters, !chapters.isEmpty {
            ChapterRow(chapters: chapters) { play($0) }
        }
    }
}

/// The item's artwork, full width at its own shape (posters are not cropped), not taller
/// than a page should be; the 16:9 placeholder until it loads or when there is none.
struct DetailArtwork: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The item.
    let item: Item
    /// The loaded picture.
    @State private var image: CGImage?

    /// The image or the placeholder.
    var body: some View {
        Group {
            if let image {
                Image(decorative: image, scale: 1).resizable().scaledToFit()
                    .frame(maxWidth: .infinity, maxHeight: Platform.isTV ? 600 : 420)
            } else {
                // The same picture as below: the cache loads it once for both.
                ArtworkView(item: item.id, placeholder: item.category == QuickAVKit.Category.music.rawValue ? "music.note" : "film", size: .large)
                    .aspectRatio(16 / 9, contentMode: .fit)
            }
        }
        .clipShape(RoundedRectangle(cornerRadius: 12))
        .accessibilityHidden(true)
        .task(id: item.id) {
            guard let client = model.client else { return }
            image = await ArtworkCache.shared.image(for: client.artworkURL(item: item.id), headers: await client.playbackHeaders(), size: .large)
        }
    }
}

/// The Play line (Design.md §5.5.5): Play (Resume when started), the episode number, then
/// start over (when started), watched, favourite and info as icons.
struct PlayLine: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The item.
    let item: Item
    /// The profile's state.
    let state: ItemState?
    /// Whether this device can play the item.
    let playable: Bool
    /// The Play button's identifier.
    let playIdentifier: String
    /// Plays from a position in seconds.
    let play: (Double) -> Void
    /// Called after watched or favourite changed.
    let changed: () async -> Void
    /// Opens the info view (layout A); `nil` without an info button (layout B shows it all).
    let info: (() -> Void)?

    /// Where playback stopped, when it was started and is not watched.
    private var position: Double? {
        guard state?.watched != true, let position = state?.positionSeconds, position > 0 else { return nil }
        return position
    }

    /// The buttons.
    var body: some View {
        HStack(spacing: Platform.isTV ? 24 : 14) {
            Button { play(position ?? 0) } label: {
                Label(position == nil ? "Play" : "Resume", systemImage: "play.fill")
                    .padding(.horizontal, 8)
            }
            .buttonStyle(.borderedProminent)
            .controlSize(.large)
            .disabled(!playable)
            .accessibilityIdentifier(playIdentifier)
            if let code = DetailText.episodeCode(item) {
                Text(code).font(.headline).foregroundStyle(.secondary)
            }
            // Layout A pushes the icons to the right edge; in B's wide column they follow
            // Play and the episode number (Design.md §5.5.5).
            if info != nil { Spacer(minLength: 0) }
            if position != nil {
                icon("Start Over", "arrow.counterclockwise", id: "detail.startOver") { play(0) }
                    .disabled(!playable)
            }
            let watched = state?.watched == true
            icon(watched ? "Mark as Unwatched" : "Mark as Watched", watched ? "checkmark.circle.fill" : "checkmark.circle", id: "detail.watched") {
                Task {
                    await model.update(item: item.id, watched: !watched)
                    await changed()
                }
            }
            // Removed explicitly: adding no traits leaves an earlier .isSelected in place.
            .accessibilityAddTraits(watched ? .isSelected : [])
            .accessibilityRemoveTraits(watched ? [] : .isSelected)
            .disabled(model.profile == nil)
            let favorite = state?.favorite == true
            icon(favorite ? "Remove from Favorites" : "Add to Favorites", favorite ? "heart.fill" : "heart", id: "detail.favorite") {
                Task {
                    await model.update(item: item.id, favorite: !favorite)
                    await changed()
                }
            }
            // Removed explicitly: adding no traits leaves an earlier .isSelected in place.
            .accessibilityAddTraits(favorite ? .isSelected : [])
            .accessibilityRemoveTraits(favorite ? [] : .isSelected)
            .disabled(model.profile == nil)
            if let info {
                icon("Info", "info.circle", id: "detail.info", action: info)
            }
        }
    }

    /// An icon-only button with a spoken label.
    private func icon(_ label: String, _ symbol: String, id: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Label(label, systemImage: symbol).labelStyle(.iconOnly).font(.title2)
        }
        .buttonStyle(.borderless)
        .accessibilityIdentifier(id)
    }
}

/// The chapters as a row of titles with their start times; choosing one plays from there
/// (Design.md §5.5.5).
struct ChapterRow: View {
    /// The chapters.
    let chapters: [Chapter]
    /// Plays from a position in seconds.
    let play: (Double) -> Void

    /// The heading and the row.
    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Chapters").font(.headline)
            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(spacing: Platform.isTV ? 24 : 10) {
                    ForEach(Array(chapters.enumerated()), id: \.offset) { _, chapter in
                        Button { play(chapter.startSeconds) } label: {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(chapter.title).lineLimit(1)
                                Text(DetailText.time(chapter.startSeconds))
                                    .font(.caption).monospacedDigit().foregroundStyle(.secondary)
                            }
                        }
                        .buttonStyle(.bordered)
                        .accessibilityIdentifier("detail.chapter")
                    }
                }
            }
        }
    }
}

/// The info view (Design.md §5.5.2): the description, the stream tags, the network and the
/// cast, in a sheet.
struct DetailInfoView: View {
    /// Closes the sheet.
    @Environment(\.dismiss) private var dismiss
    /// The item.
    let item: Item
    /// The details, once loaded.
    let detail: ItemDetail?
    /// The description to show.
    let description: String?

    /// The sheet's contents.
    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    if let description, !description.isEmpty {
                        Text(description)
                    }
                    if let detail {
                        StreamTagsView(detail: detail)
                        if let network = detail.metadata.network, !network.isEmpty {
                            Text(network).font(.headline).accessibilityIdentifier("detail.network")
                        }
                        if let people = detail.metadata.people, !people.isEmpty {
                            CastRow(people: people)
                        }
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding()
            }
            .navigationTitle(DetailText.episodeLine(item) ?? item.title)
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                }
            }
        }
        #if os(macOS)
        .frame(minWidth: 520, minHeight: 420)
        #elseif os(iOS)
        // Half height first: the info is often short; it can be pulled up.
        .presentationDetents([.medium, .large])
        #endif
        .accessibilityIdentifier("detail.infoView")
    }
}

/// The stream tags (Design.md §5.5.3): a line per video and audio stream, then the
/// subtitle languages in a table of four columns.
struct StreamTagsView: View {
    /// The details.
    let detail: ItemDetail

    /// The lines and the table.
    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(detail.videoTracks) { track in
                TagLine(texts: StreamTags.videoLine(track, item: detail.tags))
            }
            ForEach(detail.audioTracks) { track in
                TagLine(texts: StreamTags.audioLine(track))
            }
            let rows = StreamTags.subtitleRows(detail.subtitleTracks)
            if !rows.isEmpty {
                Grid(alignment: .leading, horizontalSpacing: 6, verticalSpacing: 6) {
                    ForEach(Array(rows.enumerated()), id: \.offset) { _, row in
                        GridRow {
                            ForEach(Array(row.enumerated()), id: \.offset) { _, text in TagChip(text: text) }
                        }
                    }
                }
            }
        }
        // A container of its own, so the children keep their identifiers.
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("detail.tags")
    }
}

/// One line of tags, wrapping onto the next line when it is wider than the page.
struct TagLine: View {
    /// The tag texts.
    let texts: [String]

    /// The chips.
    var body: some View {
        if !texts.isEmpty {
            FlowLayout(spacing: 6) {
                ForEach(Array(texts.enumerated()), id: \.offset) { _, text in TagChip(text: text) }
            }
        }
    }
}

/// A short text on a silver background with rounded corners.
struct TagChip: View {
    /// The text.
    let text: String

    /// The chip.
    var body: some View {
        Text(text)
            .font(.caption.weight(.semibold))
            .lineLimit(1)
            .padding(.horizontal, 6)
            .padding(.vertical, 3)
            .background(.fill.secondary, in: RoundedRectangle(cornerRadius: 5))
    }
}

/// Lays its views out left to right, starting a new line when one is full.
struct FlowLayout: Layout {
    /// The space between views and between lines.
    var spacing: CGFloat

    /// The size of all lines.
    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width ?? .infinity
        let lines = arrange(subviews, width: width)
        let height = lines.map(\.height).reduce(0, +) + spacing * CGFloat(max(lines.count - 1, 0))
        let widest = lines.map(\.width).max() ?? 0
        return CGSize(width: proposal.width ?? widest, height: height)
    }

    /// Places each view on its line.
    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var y = bounds.minY
        for line in arrange(subviews, width: bounds.width) {
            var x = bounds.minX
            for index in line.indices {
                let size = subviews[index].sizeThatFits(.unspecified)
                subviews[index].place(at: CGPoint(x: x, y: y), proposal: ProposedViewSize(size))
                x += size.width + spacing
            }
            y += line.height + spacing
        }
    }

    /// A line of views.
    private struct Line {
        /// The views' indices.
        var indices: [Int] = []
        /// The line's width.
        var width: CGFloat = 0
        /// The tallest view's height.
        var height: CGFloat = 0
    }

    /// Splits the views into lines no wider than `width`.
    private func arrange(_ subviews: Subviews, width: CGFloat) -> [Line] {
        var lines: [Line] = []
        var line = Line()
        for (index, subview) in subviews.enumerated() {
            let size = subview.sizeThatFits(.unspecified)
            let needed = line.indices.isEmpty ? size.width : line.width + spacing + size.width
            if needed > width, !line.indices.isEmpty {
                lines.append(line)
                line = Line()
            }
            line.width = line.indices.isEmpty ? size.width : line.width + spacing + size.width
            line.height = max(line.height, size.height)
            line.indices.append(index)
        }
        if !line.indices.isEmpty { lines.append(line) }
        return lines
    }
}

/// The cast and crew (Design.md §5.5.4): one table across the page, scrolling sideways,
/// one cell per person with the role on top and the name below.
struct CastRow: View {
    /// The people, in the tag's order.
    let people: [Person]

    /// The row.
    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            LazyHStack(alignment: .top, spacing: Platform.isTV ? 40 : 20) {
                ForEach(Array(people.enumerated()), id: \.offset) { _, person in
                    VStack(alignment: .leading, spacing: 2) {
                        Text(person.role).font(.caption).foregroundStyle(.secondary)
                        Text(person.name).font(.subheadline)
                    }
                    .accessibilityElement(children: .combine)
                }
            }
            #if os(tvOS)
            // Focusable so the remote can scroll the row.
            .focusable()
            #endif
        }
        // A container of its own, so the children keep their identifiers.
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("detail.cast")
    }
}
