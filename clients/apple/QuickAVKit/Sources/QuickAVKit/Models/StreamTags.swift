import Foundation

/// The texts of the detail page's stream tags (Design.md §5.5.3), from the values the
/// server works out (``TrackTags``, ``ItemTags``). Each tag appears only when there is a
/// value; codes this client does not know are left out.
public enum StreamTags {
    /// AR texts by code.
    private static let shapes = [
        "vertical": "Vertical", "square": "Square", "widescreen": "Widescreen",
        "cinema": "Cinema", "wideCinema": "Wide Cinema",
    ]
    /// HDR texts by code.
    private static let hdrKinds = ["hdr10": "HDR10", "hlg": "HLG", "dolbyVision": "Dolby Vision"]
    /// Spec texts by code.
    private static let specials = ["dolbyAtmos": "Dolby Atmos"]

    /// The video line: AR · Res · FR · HDR · grp · Codec · Rt.
    public static func videoLine(tags: TrackTags?, item: ItemTags?) -> [String] {
        [
            tags?.shape.flatMap { shapes[$0] },
            tags?.resolution,
            tags?.frameRate.map(String.init),
            tags?.hdr.flatMap { hdrKinds[$0] },
            item?.grouping,
            tags?.codec,
            item?.rating,
        ].compactMap { $0 }.filter { !$0.isEmpty }
    }

    /// The video line of a track.
    public static func videoLine(_ track: Track, item: ItemTags?) -> [String] {
        videoLine(tags: track.tags, item: item)
    }

    /// The audio line: Lang · Ch · SR · BIT · Spec · Codec.
    public static func audioLine(tags: TrackTags?, locale: Locale = .current) -> [String] {
        [
            tags.flatMap { language($0, locale: locale) },
            tags?.channels.map(String.init),
            tags?.sampleRate,
            tags?.bitDepth.map(String.init),
            tags?.special.flatMap { specials[$0] },
            tags?.codec,
        ].compactMap { $0 }.filter { !$0.isEmpty }
    }

    /// The audio line of a track.
    public static func audioLine(_ track: Track, locale: Locale = .current) -> [String] {
        audioLine(tags: track.tags, locale: locale)
    }

    /// The subtitle languages in rows of four (the subtitle table).
    public static func subtitleRows(_ tags: [TrackTags], locale: Locale = .current) -> [[String]] {
        let names = tags.compactMap { language($0, locale: locale) }
        return stride(from: 0, to: names.count, by: 4).map { Array(names[$0..<min($0 + 4, names.count)]) }
    }

    /// The subtitle table of an item's subtitle tracks.
    public static func subtitleRows(_ tracks: [Track], locale: Locale = .current) -> [[String]] {
        subtitleRows(tracks.map { $0.tags ?? TrackTags(language: $0.language) }, locale: locale)
    }

    /// The language spelled out in `locale`'s language, with the country's flag at the end
    /// (`English 🇺🇸`); the code itself when the locale does not know it.
    public static func language(_ tags: TrackTags, locale: Locale = .current) -> String? {
        guard let code = tags.language, !code.isEmpty else { return nil }
        let name = locale.localizedString(forLanguageCode: code).map { $0.prefix(1).uppercased() + $0.dropFirst() } ?? code
        guard let flag = tags.country.flatMap(flag) else { return name }
        return "\(name) \(flag)"
    }

    /// The flag emoji of a two-letter country code (`US` → 🇺🇸); `nil` for anything else.
    public static func flag(_ country: String) -> String? {
        let letters = country.uppercased().unicodeScalars
        guard letters.count == 2, letters.allSatisfy({ ("A"..."Z").contains($0) }) else { return nil }
        let scalars = letters.compactMap { Unicode.Scalar(0x1F1E6 + $0.value - 65) }
        return String(String.UnicodeScalarView(scalars))
    }
}
