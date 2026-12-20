import QuickAVKit
import SwiftUI

/// Formats a duration in seconds as `1 h 32 min` or `4:05`.
func formatDuration(_ seconds: Double?) -> String? {
    guard let seconds, seconds > 0 else { return nil }
    let total = Int(seconds.rounded())
    if total >= 3600 { return "\(total / 3600) h \(total % 3600 / 60) min" }
    if total >= 600 { return "\(total / 60) min" }
    return String(format: "%d:%02d", total / 60, total % 60)
}

/// The secondary line of an item: episode, artist or year, then (movies) the genre, and
/// the duration.
func subtitle(of item: Item) -> String {
    var parts: [String] = []
    if let season = item.season, let episode = item.episode, item.category == "shows" {
        parts.append("S\(season) E\(episode)")
    } else if let episode = item.episode, item.category == "channels" {
        parts.append("#\(episode)")
    }
    if let artist = item.artist, item.category == "music" { parts.append(artist) }
    if let year = item.year { parts.append(String(year)) }
    // Movies: year · genre · length (Design.md §5.4.1).
    if let genre = item.genre, item.category == "movies" { parts.append(genre) }
    if let duration = formatDuration(item.durationSeconds) { parts.append(duration) }
    return parts.joined(separator: " · ")
}

/// A poster-style card linking to an item's details. Items this device cannot play are
/// dimmed with a badge.
struct ItemCard: View {
    /// The item.
    let item: Item
    /// The card's artwork shape: 16:9 for video, square for music.
    var aspectRatio: CGFloat = 16 / 9

    /// Artwork, progress bar, title and subtitle. On Apple TV only the artwork is the
    /// focusable card (it lifts under focus) and the titles sit below it, as in the TV app.
    var body: some View {
        #if os(tvOS)
        VStack(alignment: .leading, spacing: 12) {
            NavigationLink(value: item) { artwork }
                .buttonStyle(.card)
            titles
        }
        #else
        NavigationLink(value: item) {
            VStack(alignment: .leading, spacing: 6) {
                artwork
                titles
            }
        }
        .buttonStyle(.plain)
        #endif
    }

    /// The artwork with progress and badges.
    private var artwork: some View {
        ArtworkView(item: item.id, placeholder: item.category == "music" ? "music.note" : "film")
            .aspectRatio(aspectRatio, contentMode: .fit)
            .overlay(alignment: .bottom) { progress }
            .overlay(alignment: .topTrailing) { badge }
            .clipShape(RoundedRectangle(cornerRadius: 8))
            .opacity(item.playable == false ? 0.5 : 1)
    }

    /// Title and subtitle.
    private var titles: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(item.title)
                .font(.headline)
                .lineLimit(2)
            Text(subtitle(of: item))
                .font(.caption)
                .foregroundStyle(.secondary)
                .lineLimit(1)
        }
    }

    /// The resume progress, when the item was started.
    @ViewBuilder private var progress: some View {
        if let position = item.state?.positionSeconds, position > 0, let duration = item.durationSeconds, duration > 0 {
            ProgressView(value: min(position / duration, 1))
                .tint(.accentColor)
                .padding(6)
        }
    }

    /// The watched or not-playable badge.
    @ViewBuilder private var badge: some View {
        if item.playable == false {
            Label("Can't play", systemImage: "nosign")
                .font(.caption2.bold())
                .padding(4)
                .background(.ultraThinMaterial, in: Capsule())
                .padding(6)
        } else if item.state?.watched == true {
            Image(systemName: "checkmark.circle.fill")
                .foregroundStyle(.white, .green)
                .padding(6)
        }
    }
}

/// A horizontal row of item cards with a title.
struct ItemRow: View {
    /// The row title.
    let title: String
    /// The items.
    let items: [Item]

    /// The title and a horizontally scrolling row.
    var body: some View {
        if !items.isEmpty {
            VStack(alignment: .leading) {
                Text(title).font(.title2.bold())
                ScrollView(.horizontal, showsIndicators: false) {
                    LazyHStack(alignment: .top, spacing: Platform.isTV ? 40 : 16) {
                        ForEach(items) { item in
                            // Rows keep one shape so cards line up; square covers are cropped.
                            ItemCard(item: item)
                                .frame(width: Platform.isTV ? 360 : 220)
                        }
                    }
                }
            }
        }
    }
}

/// A grid of item cards.
struct ItemGrid: View {
    /// The items.
    let items: [Item]
    /// Called when the last card appears (to load the next page).
    var onReachEnd: () -> Void = {}

    /// Adaptive columns of cards.
    var body: some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: Platform.isTV ? 360 : 160), spacing: Platform.isTV ? 40 : 16)], spacing: Platform.isTV ? 48 : 20) {
            ForEach(items) { item in
                ItemCard(item: item, aspectRatio: item.category == "music" ? 1 : 16 / 9)
                    .onAppear { if item.id == items.last?.id { onReachEnd() } }
            }
        }
        .padding()
    }
}
