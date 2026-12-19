import Foundation
import Testing
@testable import QuickAVKit

/// The emoji offered for profiles (Design.md §4.2, Q-UX-16).
struct ProfileEmojiTests {
    /// The server's random defaults come first, in the server's order, so a new profile's
    /// random emoji is one the picker shows at the top.
    @Test func startsWithTheServerDefaults() throws {
        let source = try String(contentsOf: repositoryRoot.appending(path: "server/crates/quickav-library/src/state.rs"), encoding: .utf8)
        let start = try #require(source.range(of: "pub const DEFAULT_PROFILE_EMOJI"))
        let end = try #require(source.range(of: "];", range: start.upperBound..<source.endIndex))
        let defaults = source[start.upperBound..<end.lowerBound]
            .split(separator: "\"").enumerated().filter { $0.offset % 2 == 1 }.map { String($0.element) }
        #expect(defaults.count == 32)
        #expect(Array(ProfileEmoji.choices.prefix(defaults.count)) == defaults)
    }

    /// Each choice is one emoji the server accepts (one character, at most 48 bytes, no
    /// letters), and none is offered twice.
    @Test func choicesAreSingleDistinctEmoji() {
        let choices = ProfileEmoji.choices
        #expect(choices.count >= 64)
        #expect(Set(choices).count == choices.count)
        for emoji in choices {
            #expect(emoji.count == 1, "\(emoji)")
            #expect(emoji.utf8.count <= 48, "\(emoji)")
            #expect(emoji.unicodeScalars.allSatisfy { !$0.isASCII && !$0.properties.isAlphabetic }, "\(emoji)")
            #expect(emoji.unicodeScalars.contains { $0.properties.isEmojiPresentation || $0.properties.isEmoji }, "\(emoji)")
        }
    }

    /// A random choice is always one of the choices.
    @Test func randomIsAChoice() {
        for _ in 0..<50 {
            #expect(ProfileEmoji.choices.contains(ProfileEmoji.random()))
        }
    }
}
