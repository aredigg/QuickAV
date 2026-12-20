import Foundation

/// The text lines of the detail page (Design.md §5.5.1, §5.5.2), shared by every client.
public enum DetailText {
    /// The page's title: the movie's or standalone item's own, the show's or channel's for
    /// an episode (its own title when it has no show name).
    public static func title(_ item: Item) -> String {
        if isEpisode(item), let show = item.show, !show.isEmpty { return show }
        return item.title
    }

    /// The line below the title: `Season 2 · Episode title` for shows (the episode title
    /// alone without a season), the episode title for channels, `nil` for anything else.
    public static func episodeLine(_ item: Item) -> String? {
        guard isEpisode(item) else { return nil }
        if item.category == Category.shows.rawValue, let season = item.season {
            return "Season \(season) · \(item.title)"
        }
        return item.title
    }

    /// Length · genre · year, each left out when missing. `genre` is used when the item
    /// itself has none (the details' metadata).
    public static func facts(_ item: Item, genre: String? = nil) -> String {
        [length(item.durationSeconds), item.genre ?? genre, item.year.map(String.init)]
            .compactMap { $0 }
            .filter { !$0.isEmpty }
            .joined(separator: " · ")
    }

    /// The episode number beside Play: `Episode 4`, for shows and channels alike (the
    /// season is on the line above).
    public static func episodeCode(_ item: Item) -> String? {
        guard isEpisode(item), let episode = item.episode else { return nil }
        return "Episode \(episode)"
    }

    /// The episode written out on cards and rows: `Season 2 · Episode 4` for shows,
    /// `Episode 12` for channels; `nil` for anything else.
    public static func episodeLabel(_ item: Item) -> String? {
        guard isEpisode(item) else { return nil }
        var parts: [String] = []
        if item.category == Category.shows.rawValue, let season = item.season { parts.append("Season \(season)") }
        if let episode = item.episode { parts.append("Episode \(episode)") }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }

    /// A length: `2 h 12 min`, `25 min` from 10 minutes, otherwise `4:05`; `nil` for none.
    public static func length(_ seconds: Double?) -> String? {
        guard let seconds, seconds > 0 else { return nil }
        let total = Int(seconds.rounded())
        if total >= 3600 { return "\(total / 3600) h \(total % 3600 / 60) min" }
        if total >= 600 { return "\(total / 60) min" }
        return String(format: "%d:%02d", total / 60, total % 60)
    }

    /// A position in a video (chapter starts): `1:05`, or `1:02:05` from an hour.
    public static func time(_ seconds: Double) -> String {
        let total = max(Int(seconds.rounded(.down)), 0)
        if total >= 3600 { return String(format: "%d:%02d:%02d", total / 3600, total % 3600 / 60, total % 60) }
        return String(format: "%d:%02d", total / 60, total % 60)
    }

    /// Whether the item is an episode of a show or channel.
    private static func isEpisode(_ item: Item) -> Bool {
        item.category == Category.shows.rawValue || item.category == Category.channels.rawValue
    }
}
