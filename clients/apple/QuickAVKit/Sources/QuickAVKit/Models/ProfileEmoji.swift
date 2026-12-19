import Foundation

/// The emoji offered for profiles on the profile screen (Design.md §4.2, Q-UX-16).
///
/// There is no system emoji picker that apps can open on iPhone, iPad or Apple TV, so the
/// apps show their own grid of these on every platform.
public enum ProfileEmoji {
    /// The server's defaults (`DEFAULT_PROFILE_EMOJI` in `quickav-library`), in the server's
    /// order, so a profile created without a choice has one shown at the top.
    public static let serverDefaults = [
        "🦊", "🐼", "🐨", "🐯", "🦁", "🐸", "🐵", "🐧", "🦉", "🐢", "🐙", "🦋", "🐝", "🐳", "🦄", "🐶",
        "🐱", "🐰", "🐻", "🦒", "🦓", "🐘", "🦔", "🦜", "🌻", "🌵", "🍄", "🌈", "⭐", "🍉", "🚀", "🎈",
    ]

    /// Everything the picker offers: the server's defaults, then more animals, plants, food,
    /// sports, music and things. Each is a single emoji that the server accepts.
    public static let choices = serverDefaults + [
        // Animals
        "🐮", "🐷", "🐔", "🐭", "🐹", "🐺", "🦝", "🦥", "🦦", "🦘", "🦩", "🦚", "🐬", "🦈", "🐠", "🦀",
        "🐌", "🐞", "🦖", "🐲",
        // Plants and weather
        "🌸", "🌷", "🌲", "🍀", "🍁", "🌙", "☀️", "❄️", "🔥", "🌊",
        // Food
        "🍎", "🍓", "🍒", "🍌", "🍍", "🥑", "🥕", "🌽", "🍕", "🍩", "🍪", "🧁",
        // Sports, music and things
        "⚽", "🏀", "🎾", "🚲", "🛹", "🎸", "🎹", "🥁", "🎧", "🎨", "🎮", "📚",
        "🚗", "✈️", "⛵", "🏰", "🎁", "💎", "👑", "🤖", "👻", "👽",
    ]

    /// A random choice, for a new profile's tile.
    public static func random() -> String {
        serverDefaults.randomElement() ?? "🦊"
    }
}
