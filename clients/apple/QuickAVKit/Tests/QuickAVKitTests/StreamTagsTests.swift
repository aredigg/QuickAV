import Foundation
import Synchronization
import Testing
@testable import QuickAVKit

/// The stream tag lines of the detail page (Design.md §5.5.3) from the server's values.
struct StreamTagsTests {
    /// English names, whatever the machine running the tests is set to.
    let locale = Locale(identifier: "en_US")

    /// The 8K HDR10 fixture: video line in order, audio line with language name.
    @Test func linesFromFixture() throws {
        let detail = try JSONDecoder().decode(ItemDetail.self, from: fixture("item-unplayable"))
        let video = try #require(detail.videoTracks.first)
        #expect(StreamTags.videoLine(video, item: detail.tags) == ["Widescreen", "8K", "24", "HDR10", "HEVC"])
        let audio = try #require(detail.audioTracks.first)
        #expect(StreamTags.audioLine(audio, locale: locale) == ["English", "6", "48", "EAC3"])
    }

    /// Every tag text, in Design order, with grouping and rating on the video line.
    @Test func allTexts() {
        let video = TrackTags(shape: "wideCinema", resolution: "4K", frameRate: 24, hdr: "dolbyVision", codec: "HEVC")
        let item = ItemTags(grouping: "Director's Cut", rating: "R")
        #expect(StreamTags.videoLine(tags: video, item: item) == ["Wide Cinema", "4K", "24", "Dolby Vision", "Director's Cut", "HEVC", "R"])
        for (code, text) in [("vertical", "Vertical"), ("square", "Square"), ("widescreen", "Widescreen"), ("cinema", "Cinema"), ("hlg", "HLG"), ("hdr10", "HDR10")] {
            let tags = code.hasPrefix("h") ? TrackTags(hdr: code) : TrackTags(shape: code)
            #expect(StreamTags.videoLine(tags: tags, item: nil) == [text], "\(code)")
        }
        // Codes from a newer server are left out rather than shown raw.
        #expect(StreamTags.videoLine(tags: TrackTags(shape: "panorama"), item: nil) == [])
        let audio = TrackTags(language: "en", country: "US", channels: 8, sampleRate: "48", bitDepth: 24, special: "dolbyAtmos", codec: "EAC3")
        #expect(StreamTags.audioLine(tags: audio, locale: locale) == ["English 🇺🇸", "8", "48", "24", "Dolby Atmos", "EAC3"])
        #expect(StreamTags.audioLine(tags: TrackTags(language: "nob", country: "NO"), locale: locale) == ["Norwegian Bokmål 🇳🇴"])
    }

    /// Subtitles: language names in rows of four.
    @Test func subtitleTable() {
        let names = ["en", "nb", "sv", "da", "fi"].map { TrackTags(language: $0) }
        let rows = StreamTags.subtitleRows(names, locale: locale)
        #expect(rows == [["English", "Norwegian Bokmål", "Swedish", "Danish"], ["Finnish"]])
        #expect(StreamTags.subtitleRows([TrackTags()], locale: locale) == [])
    }

    /// Country codes become flags; anything else does not.
    @Test func flags() {
        #expect(StreamTags.flag("US") == "🇺🇸")
        #expect(StreamTags.flag("no") == "🇳🇴")
        #expect(StreamTags.flag("419") == nil)
        #expect(StreamTags.flag("USA") == nil)
    }

    /// Cast and crew: the character as the role when given, otherwise the job.
    @Test func roles() {
        #expect(Person(job: "cast", name: "Ingrid Bergman", character: "Ilsa").role == "Ilsa")
        #expect(Person(job: "cast", name: "Extra", character: nil).role == "Cast")
        #expect(Person(job: "codirector", name: "A", character: nil).role == "Co-director")
        #expect(Person(job: "screenwriter", name: "B", character: nil).role == "Screenwriter")
        #expect(Person(job: "gaffer", name: "C", character: nil).role == "Gaffer")
    }
}

/// Sort and filter choices: their query and how they are kept on the device.
struct ListOptionsTests {
    /// The defaults send nothing; every choice maps to its parameter.
    @Test func query() {
        #expect(ListOptions().query.isEmpty)
        #expect(!ListOptions().isFiltering)
        var options = ListOptions(sort: .date, reverse: true)
        #expect(options.query.map { "\($0.0)=\($0.1)" } == ["sort=date", "reverse=1"])
        #expect(!options.isFiltering, "sorting is not filtering")
        options = ListOptions(genre: "Drama", uhd: true, hdr: true, person: "Ingrid Bergman", decade: 1940, unwatched: true, favorites: true)
        #expect(options.query.map { "\($0.0)=\($0.1)" } == ["genre=Drama", "uhd=1", "hdr=1", "person=Ingrid Bergman", "decade=1940", "unwatched=1", "favorites=1"])
        #expect(options.isFiltering)
    }

    /// Choices are kept per category.
    @Test func store() {
        let suite = "quickav.test.\(UUID().uuidString)"
        defer { UserDefaults(suiteName: suite)?.removePersistentDomain(forName: suite) }
        let store = ListOptionsStore(suite: suite)
        #expect(store.options(for: .movies) == ListOptions())
        store.save(ListOptions(sort: .date, genre: "Drama"), for: .movies)
        #expect(store.options(for: .movies) == ListOptions(sort: .date, genre: "Drama"))
        #expect(store.options(for: .shows) == ListOptions())
        // Episode lists (a season, a channel's "All episodes") keep their own choices.
        #expect(store.options(for: .seasonEpisodes) == ListOptions())
        store.save(ListOptions(unwatched: true), for: .seasonEpisodes)
        #expect(store.options(for: .seasonEpisodes) == ListOptions(unwatched: true))
        #expect(store.options(for: .channelEpisodes) == ListOptions())
        store.save(ListOptions(reverse: true), for: .category(.shows))
        #expect(store.options(for: .shows) == ListOptions(reverse: true))
    }

    /// The client sends the options and the profile.
    @Test func sendsOptions() async throws {
        let host = "options.test"
        let seen = Mutex<[String]>([])
        StubProtocol.register(host: host) { request in
            seen.withLock { $0.append(request.url?.absoluteString ?? "") }
            let path = request.url?.path() ?? ""
            if path.hasSuffix("/filters") { return StubResponse(status: 200, body: try! fixture("filters")) }
            return StubResponse(status: 200, body: Data("[]".utf8))
        }
        let client = APIClient(baseURL: URL(string: "http://\(host)")!, urlSession: stubSession())
        let options = ListOptions(sort: .title, unwatched: true)
        _ = try await client.items(in: .movies, options: options, profile: 3)
        _ = try await client.shows(options: options, profile: 3)
        _ = try await client.episodes(show: "S", season: 1, options: options, profile: 3)
        let choices = try await client.filters(for: .standalone)
        #expect(choices.uhd && choices.hdr && choices.genres.isEmpty)
        let urls = seen.withLock { $0 }.filter { !$0.contains("/codecs") && !$0.contains("/sessions") }
        #expect(urls[0].hasSuffix("/categories/movies/items?sort=title&unwatched=1&offset=0&limit=100&profile=3"))
        #expect(urls[1].hasSuffix("/shows?sort=title&unwatched=1&profile=3"))
        #expect(urls[2].hasSuffix("/shows/S/seasons/1/episodes?sort=title&unwatched=1&profile=3"))
        #expect(urls[3].hasSuffix("/categories/standalone/filters"))
    }

    /// A client that hides unplayable items asks for `playable=only` on every item list.
    @Test func hidesUnplayable() async throws {
        let host = "hiding.test"
        let seen = Mutex<[String]>([])
        StubProtocol.register(host: host) { request in
            seen.withLock { $0.append(request.url?.absoluteString ?? "") }
            return StubResponse(status: 200, body: Data("[]".utf8))
        }
        let client = APIClient(baseURL: URL(string: "http://\(host)")!, urlSession: stubSession(), hidesUnplayable: true)
        _ = try await client.items(in: .movies)
        _ = try await client.episodes(show: "S", season: 1)
        _ = try await client.channelEpisodes(channel: "C")
        _ = try await client.recent()
        _ = try await client.search("x")
        _ = try await client.continueWatching(profile: 1)
        _ = try await client.upNext(profile: 1)
        _ = try await client.favorites(profile: 1)
        _ = try await client.tracks(artist: "A", album: "B")
        let urls = seen.withLock { $0 }
        #expect(urls.count == 9)
        for url in urls { #expect(url.contains("playable=only"), "\(url)") }
    }
}
