import Foundation
import Testing
@testable import QuickAVKit

/// The text lines of the music screen (Design.md §5.9).
struct MusicTextTests {
    /// A track from JSON fields added to the required ones.
    private func track(_ id: Int, _ fields: String) throws -> Item {
        let json = #"{"id": \#(id), "category": "music", "addedAt": 0, \#(fields)}"#
        return try JSONDecoder().decode(Item.self, from: Data(json.utf8))
    }

    /// The new list fields decode, and are absent (false or nil) when the server leaves
    /// them out.
    @Test func decodesMusicFields() throws {
        let full = try track(1, #""title": "Allegro", "explicit": true, "work": "Symphony No. 5", "movement": "Allegro con brio", "movementNumber": 1, "movementCount": 4, "showMovement": true, "composer": "Beethoven""#)
        #expect(full.isExplicit)
        #expect(full.work == "Symphony No. 5")
        #expect(full.movement == "Allegro con brio")
        #expect(full.movementNumber == 1 && full.movementCount == 4)
        #expect(full.showMovement == true)
        #expect(full.composer == "Beethoven")
        let bare = try track(2, #""title": "Song""#)
        #expect(!bare.isExplicit)
        #expect(bare.work == nil && bare.showMovement == nil && bare.composer == nil)
    }

    /// The song title, or the movement with its number in Roman numerals when the file
    /// says to show work and movement.
    @Test func title() throws {
        #expect(MusicText.title(try track(1, #""title": "Song""#)) == "Song")
        #expect(MusicText.title(try track(1, #""title": "Allegro", "movement": "Allegro con brio", "movementNumber": 4, "showMovement": true"#)) == "IV. Allegro con brio")
        #expect(MusicText.title(try track(1, #""title": "Allegro", "movement": "Allegro con brio", "showMovement": true"#)) == "Allegro con brio")
        // Without "show work and movement" the title stays.
        #expect(MusicText.title(try track(1, #""title": "Allegro", "movement": "Allegro con brio", "movementNumber": 4"#)) == "Allegro")
    }

    /// Roman numerals for movement numbers.
    @Test func roman() {
        #expect([1, 4, 9, 14, 40, 90, 400, 1994].map(MusicText.roman) == ["I", "IV", "IX", "XIV", "XL", "XC", "CD", "MCMXCIV"])
        #expect(MusicText.roman(0) == "0")
    }

    /// The heading above a track: the work, else the grouping.
    @Test func heading() throws {
        #expect(MusicText.heading(try track(1, #""title": "A", "work": "Symphony No. 5", "grouping": "Live""#)) == "Symphony No. 5")
        #expect(MusicText.heading(try track(1, #""title": "A", "grouping": "Live""#)) == "Live")
        #expect(MusicText.heading(try track(1, #""title": "A""#)) == nil)
    }

    /// Artist and composer, the composer left out when it is the artist.
    @Test func people() throws {
        #expect(MusicText.people(try track(1, #""title": "A", "artist": "Orchestra", "composer": "Beethoven""#)) == "Orchestra · Beethoven")
        #expect(MusicText.people(try track(1, #""title": "A", "artist": "Band", "composer": "Band""#)) == "Band")
        #expect(MusicText.people(try track(1, #""title": "A""#)) == "")
    }

    /// `Disc 2` only on albums with more than one disc.
    @Test func disc() throws {
        let one = [try track(1, #""title": "A", "disc": 1"#), try track(2, #""title": "B", "disc": 1"#)]
        #expect(MusicText.disc(one[0], in: one) == nil)
        let two = one + [try track(3, #""title": "C", "disc": 2"#)]
        #expect(MusicText.disc(two[2], in: two) == "Disc 2")
        #expect(MusicText.disc(two[0], in: two) == "Disc 1")
    }

    /// The track list's sections: a new one where the disc or the heading changes.
    @Test func sections() throws {
        let tracks = [
            try track(1, #""title": "A", "disc": 1, "work": "Symphony No. 5""#),
            try track(2, #""title": "B", "disc": 1, "work": "Symphony No. 5""#),
            try track(3, #""title": "C", "disc": 1"#),
            try track(4, #""title": "D", "disc": 2, "work": "Symphony No. 6""#),
        ]
        let sections = MusicText.sections(tracks)
        #expect(sections.map(\.disc) == [Optional("Disc 1"), nil, Optional("Disc 2")])
        #expect(sections.map(\.heading) == [Optional("Symphony No. 5"), nil, Optional("Symphony No. 6")])
        #expect(sections.map { $0.tracks.map(\.id) } == [[1, 2], [3], [4]])
        // One disc: no disc headings; no headings at all: one section.
        let plain = [try track(1, #""title": "A""#), try track(2, #""title": "B""#)]
        #expect(MusicText.sections(plain).count == 1)
        #expect(MusicText.sections(plain)[0].disc == nil && MusicText.sections(plain)[0].heading == nil)
    }

    /// Credits as `Role: Name` (the name alone without a role), each once.
    @Test func credits() {
        let credits = [Credit(role: "Producer", name: "Ann"), Credit(role: nil, name: "Bo"), Credit(role: "Producer", name: "Ann")]
        #expect(MusicText.credits(credits) == ["Producer: Ann", "Bo"])
    }

    /// The album's lines in layout B: explicit when a track is; length · genre · year from
    /// the tracks (the total length, the first genre, the latest year).
    @Test func album() throws {
        let tracks = [
            try track(1, #""title": "A", "durationSeconds": 1500, "year": 1998"#),
            try track(2, #""title": "B", "durationSeconds": 1500, "genre": "Rock", "year": 1999, "explicit": true"#),
        ]
        #expect(MusicText.albumIsExplicit(tracks))
        #expect(!MusicText.albumIsExplicit([tracks[0]]))
        #expect(MusicText.albumFacts(tracks) == "50 min · Rock · 1999")
        #expect(MusicText.albumFacts([]) == "")
    }
}
