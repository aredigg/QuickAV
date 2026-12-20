import Foundation
import Testing
@testable import QuickAVKit

/// Every golden server response decodes into its model (the client side of the contract).
struct ModelTests {
    /// The shared decoder.
    let decoder = JSONDecoder()

    /// Server info, codecs, session and categories.
    @Test func serverAndSession() throws {
        let server = try decoder.decode(ServerInfo.self, from: fixture("server"))
        #expect(server.apiVersion == 1)
        #expect(server.pinRequired == false)
        let codecs = try decoder.decode(CodecList.self, from: fixture("codecs"))
        #expect(codecs.codecs.contains("avc1.64000D"))
        let session = try decoder.decode(SessionCreated.self, from: fixture("session"))
        #expect(session.idleExpirySeconds > 0)
        let categories = try decoder.decode([CategoryEntry].self, from: fixture("categories"))
        #expect(categories.map(\.category) == Category.allCases)
    }

    /// Lists of items, albums, groups and profiles.
    @Test func lists() throws {
        let movies = try decoder.decode([Item].self, from: fixture("movies"))
        #expect(movies.first?.title == "Test Movie")
        #expect(movies.first?.playable == true)
        #expect(movies.first?.genre == "Drama")
        let albums = try decoder.decode([Album].self, from: fixture("albums"))
        #expect(albums.first?.artist == "Test Artist")
        let artists = try decoder.decode([Group].self, from: fixture("artists"))
        #expect(artists.first?.count == 1)
        let profile = try decoder.decode(Profile.self, from: fixture("profile"))
        #expect(profile.name == "Are")
        #expect(profile.emoji == "🦊")
        #expect(albums.first?.genre == "Rock")
        #expect(albums.first?.durationSeconds == 0.5)
        #expect(albums.first?.explicit == false, "absent means not explicit")
        let filters = try decoder.decode(FilterChoices.self, from: fixture("filters"))
        #expect(filters.uhd && filters.hdr && filters.decades.isEmpty)
        let state = try decoder.decode(ItemState.self, from: fixture("state"))
        #expect(state.positionSeconds == 1.5 && state.favorite)
        let continuing = try decoder.decode([Item].self, from: fixture("continue"))
        #expect(continuing.first?.state?.favorite == true)
    }

    /// Item details, including playability reasons of an unplayable 8K HDR file.
    @Test func details() throws {
        let movie = try decoder.decode(ItemDetail.self, from: fixture("item-movie"))
        #expect(movie.item.title == "Test Movie")
        #expect(movie.chapters.map(\.title) == ["Opening", "Ending"])
        #expect(movie.videoTracks.first?.width == 320)
        #expect(movie.artwork.first?.mimeType == "image/png")
        #expect(movie.playability?.playable == true)

        let hdr = try decoder.decode(ItemDetail.self, from: fixture("item-unplayable"))
        #expect(hdr.playability?.playable == false)
        let reasons = hdr.playability?.tracks.first?.reasons ?? []
        #expect(reasons == [.codec("hvc1.2.4.H180.B0"), .resolution(width: 7680, height: 4320)])
        #expect(hdr.videoTracks.first?.dynamicRange == "hdr10")
        #expect(hdr.videoTracks.first?.tags?.resolution == "8K")
        #expect(hdr.audioTracks.first?.tags?.codec == "EAC3")
        #expect(movie.tags == ItemTags())
    }

    /// The new metadata fields: rating, work and movement, people and credits.
    @Test func newMetadata() throws {
        let json = #"""
        {"rating": "PG-13", "work": "Goldberg Variations", "movement": "Aria", "movementNumber": 1, "movementCount": 32,
         "showMovement": true, "people": [{"job": "cast", "name": "Ingrid Bergman", "character": "Ilsa"}],
         "credits": [{"role": "piano", "name": "Glenn Gould"}]}
        """#
        let metadata = try decoder.decode(Metadata.self, from: Data(json.utf8))
        #expect(metadata.rating == "PG-13")
        #expect(metadata.work == "Goldberg Variations" && metadata.movement == "Aria")
        #expect(metadata.movementNumber == 1 && metadata.movementCount == 32 && metadata.showMovement == true)
        #expect(metadata.people == [Person(job: "cast", name: "Ingrid Bergman", character: "Ilsa")])
        #expect(metadata.credits == [Credit(role: "piano", name: "Glenn Gould")])
    }

    /// Error bodies map to typed errors.
    @Test func errors() throws {
        let body = try decoder.decode(APIErrorBody.self, from: fixture("error-not-found"))
        #expect(APIError.from(status: 404, body: body) == .notFound)
        #expect(APIError.from(status: 404, body: APIErrorBody(error: "unknown_session", message: "")) == .unknownSession)
        #expect(APIError.from(status: 500, body: nil) == .server(status: 500, code: "http_500", message: ""))
    }

    /// Unknown playability reasons from a newer server do not break decoding.
    @Test func unknownReason() throws {
        let reason = try decoder.decode(Unplayable.self, from: Data(#"{"reason":"bandwidth"}"#.utf8))
        #expect(reason == .other("bandwidth"))
        let encoded = try JSONEncoder().encode(Unplayable.frameRate(120))
        #expect(try decoder.decode(Unplayable.self, from: encoded) == .frameRate(120))
    }
}
