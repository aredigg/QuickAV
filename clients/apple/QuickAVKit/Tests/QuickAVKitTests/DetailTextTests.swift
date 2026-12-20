import Foundation
import Testing
@testable import QuickAVKit

/// The text lines of the detail page (Design.md §5.5.1, §5.5.2).
struct DetailTextTests {
    /// An item from JSON fields added to the required ones.
    private func item(_ fields: String) throws -> Item {
        let json = #"{"id": 1, "addedAt": 0, \#(fields)}"#
        return try JSONDecoder().decode(Item.self, from: Data(json.utf8))
    }

    /// Movies and standalone items show their own title; episodes their show's or channel's.
    @Test func title() throws {
        #expect(DetailText.title(try item(#""category": "movies", "title": "Heat""#)) == "Heat")
        #expect(DetailText.title(try item(#""category": "standalone", "title": "Clip""#)) == "Clip")
        #expect(DetailText.title(try item(#""category": "shows", "title": "Pilot", "show": "Test Show", "season": 2, "episode": 4"#)) == "Test Show")
        #expect(DetailText.title(try item(#""category": "channels", "title": "Video", "show": "Test Channel""#)) == "Test Channel")
        // An episode without a show name falls back to its title.
        #expect(DetailText.title(try item(#""category": "shows", "title": "Pilot""#)) == "Pilot")
    }

    /// Shows: `Season 2 · Episode title`; channels: the episode title; others: nothing.
    @Test func episodeLine() throws {
        #expect(DetailText.episodeLine(try item(#""category": "shows", "title": "Pilot", "show": "S", "season": 2, "episode": 4"#)) == "Season 2 · Pilot")
        #expect(DetailText.episodeLine(try item(#""category": "shows", "title": "Pilot", "show": "S""#)) == "Pilot")
        #expect(DetailText.episodeLine(try item(#""category": "channels", "title": "Video", "show": "C", "episode": 12"#)) == "Video")
        #expect(DetailText.episodeLine(try item(#""category": "movies", "title": "Heat""#)) == nil)
    }

    /// Length · genre · year, each left out when missing.
    @Test func facts() throws {
        let movie = try item(#""category": "movies", "title": "Heat", "year": 2019, "durationSeconds": 7920, "genre": "Drama""#)
        #expect(DetailText.facts(movie) == "2 h 12 min · Drama · 2019")
        #expect(DetailText.facts(movie, genre: "Crime") == "2 h 12 min · Drama · 2019", "the item's genre comes first")
        let bare = try item(#""category": "standalone", "title": "Clip", "durationSeconds": 245"#)
        #expect(DetailText.facts(bare, genre: "Music Video") == "4:05 · Music Video")
        #expect(DetailText.facts(try item(#""category": "standalone", "title": "Clip""#)) == "")
    }

    /// Beside Play only the episode: `Episode 4`, for shows and channels alike.
    @Test func episodeCode() throws {
        #expect(DetailText.episodeCode(try item(#""category": "shows", "title": "P", "season": 2, "episode": 4"#)) == "Episode 4")
        #expect(DetailText.episodeCode(try item(#""category": "shows", "title": "P", "episode": 4"#)) == "Episode 4")
        #expect(DetailText.episodeCode(try item(#""category": "channels", "title": "V", "episode": 12"#)) == "Episode 12")
        #expect(DetailText.episodeCode(try item(#""category": "shows", "title": "P", "season": 2"#)) == nil)
        #expect(DetailText.episodeCode(try item(#""category": "movies", "title": "M", "episode": 4"#)) == nil)
    }

    /// On cards and rows, written out: `Season 2 · Episode 4` for shows, `Episode 12` for
    /// channels (never `S2 E4` or `#12`).
    @Test func episodeLabel() throws {
        #expect(DetailText.episodeLabel(try item(#""category": "shows", "title": "P", "season": 2, "episode": 4"#)) == "Season 2 · Episode 4")
        #expect(DetailText.episodeLabel(try item(#""category": "shows", "title": "P", "episode": 4"#)) == "Episode 4")
        #expect(DetailText.episodeLabel(try item(#""category": "shows", "title": "P", "season": 2"#)) == "Season 2")
        #expect(DetailText.episodeLabel(try item(#""category": "channels", "title": "V", "season": 3, "episode": 12"#)) == "Episode 12")
        #expect(DetailText.episodeLabel(try item(#""category": "movies", "title": "M", "episode": 4"#)) == nil)
    }

    /// Lengths: hours and minutes, minutes from 10 minutes, otherwise minutes and seconds.
    @Test func length() {
        #expect(DetailText.length(7920) == "2 h 12 min")
        #expect(DetailText.length(3600) == "1 h 0 min")
        #expect(DetailText.length(1500) == "25 min")
        #expect(DetailText.length(245) == "4:05")
        #expect(DetailText.length(0) == nil)
        #expect(DetailText.length(nil) == nil)
    }

    /// Chapter start times: `m:ss`, or `h:mm:ss` from an hour.
    @Test func time() {
        #expect(DetailText.time(0) == "0:00")
        #expect(DetailText.time(65) == "1:05")
        #expect(DetailText.time(3725) == "1:02:05")
    }

    /// Cast and crew cells in the tag's order; the same person in two jobs keeps both.
    @Test func castCells() {
        let people = [
            Person(job: "director", name: "Ann", character: nil),
            Person(job: "cast", name: "Bo", character: "Neil"),
            Person(job: "cast", name: "Cy", character: nil),
            Person(job: "screenwriter", name: "Ann", character: nil),
        ]
        #expect(people.map(\.role) == ["Director", "Neil", "Cast", "Screenwriter"])
        #expect(Set(people).count == 4)
    }
}
