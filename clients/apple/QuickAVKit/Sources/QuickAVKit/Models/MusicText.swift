import Foundation

/// The text lines of the music screen (Design.md §5.9), shared by every client.
public enum MusicText {
    /// A run of tracks under the same disc and heading in the track list.
    public struct Section: Sendable, Equatable {
        /// `Disc 2`, at the start of each disc of an album with more than one; otherwise `nil`.
        public let disc: String?
        /// The work or grouping, when the tracks have one.
        public let heading: String?
        /// The tracks, in album order.
        public let tracks: [Item]
    }

    /// The song title, or the movement name (with its number in Roman numerals) when the
    /// file says to show work and movement.
    public static func title(_ track: Item) -> String {
        guard track.showMovement == true, let movement = track.movement, !movement.isEmpty else { return track.title }
        guard let number = track.movementNumber, number > 0 else { return movement }
        return "\(roman(number)). \(movement)"
    }

    /// A number in Roman numerals (`4` → `IV`); other than positive numbers as digits.
    public static func roman(_ number: Int) -> String {
        guard number > 0 else { return String(number) }
        let values = [(1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"),
                      (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")]
        var rest = number
        var text = ""
        for (value, numeral) in values {
            while rest >= value {
                text += numeral
                rest -= value
            }
        }
        return text
    }

    /// The heading above a track: the work, otherwise the grouping; `nil` without either.
    public static func heading(_ track: Item) -> String? {
        [track.work, track.grouping].compactMap { $0 }.first { !$0.isEmpty }
    }

    /// The artist, and the composer when it is someone else (`Orchestra · Beethoven`).
    public static func people(_ track: Item) -> String {
        var names: [String] = []
        for name in [track.artist, track.composer].compactMap({ $0 }) where !name.isEmpty && !names.contains(name) {
            names.append(name)
        }
        return names.joined(separator: " · ")
    }

    /// `Disc 2` for a track of an album with more than one disc; otherwise `nil`.
    public static func disc(_ track: Item, in album: [Item]) -> String? {
        guard Set(album.compactMap(\.disc)).count > 1, let disc = track.disc else { return nil }
        return "Disc \(disc)"
    }

    /// The track list in sections: a new one where the disc (on albums with more than one)
    /// or the heading changes.
    public static func sections(_ tracks: [Item]) -> [Section] {
        var sections: [Section] = []
        var current: (disc: String?, heading: String?, tracks: [Item])?
        var lastDisc: Int?
        for track in tracks {
            let disc = self.disc(track, in: tracks)
            let heading = self.heading(track)
            if let open = current, track.disc == lastDisc, open.heading == heading {
                current = (open.disc, open.heading, open.tracks + [track])
            } else {
                if let open = current { sections.append(Section(disc: open.disc, heading: open.heading, tracks: open.tracks)) }
                // The disc label starts only the first section of each disc.
                current = (track.disc == lastDisc && current != nil ? nil : disc, heading, [track])
            }
            lastDisc = track.disc
        }
        if let open = current { sections.append(Section(disc: open.disc, heading: open.heading, tracks: open.tracks)) }
        return sections
    }

    /// The extra credits as `Role: Name` (the name alone without a role), each once, in
    /// order.
    public static func credits(_ credits: [Credit]) -> [String] {
        var lines: [String] = []
        for credit in credits {
            let line = credit.role.map { "\($0): \(credit.name)" } ?? credit.name
            if !lines.contains(line) { lines.append(line) }
        }
        return lines
    }

    /// Whether an album is explicit: when at least one track is (Q-UX-45).
    public static func albumIsExplicit(_ tracks: [Item]) -> Bool {
        tracks.contains(where: \.isExplicit)
    }

    /// The album's length · genre · year: the tracks' total length, the first genre, the
    /// latest year; each left out when missing.
    public static func albumFacts(_ tracks: [Item]) -> String {
        let total = tracks.compactMap(\.durationSeconds).reduce(0, +)
        return [
            DetailText.length(total),
            tracks.lazy.compactMap(\.genre).first { !$0.isEmpty },
            tracks.compactMap(\.year).max().map(String.init),
        ]
        .compactMap { $0 }
        .joined(separator: " · ")
    }
}
