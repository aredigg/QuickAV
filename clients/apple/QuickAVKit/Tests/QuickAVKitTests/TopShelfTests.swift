import Foundation
import Testing
@testable import QuickAVKit

/// The `quickav://` links used by the Top Shelf.
struct DeepLinkTests {
    /// A link survives the round trip through its URL.
    @Test func roundTrip() throws {
        let link = DeepLink(item: 42, server: "bb98905e", play: true)
        #expect(link.url.absoluteString == "quickav://item/42?server=bb98905e&play=1")
        #expect(DeepLink(url: link.url) == link)
        let display = DeepLink(item: 7, server: nil, play: false)
        #expect(display.url.absoluteString == "quickav://item/7")
        #expect(DeepLink(url: display.url) == display)
    }

    /// Other schemes, hosts and malformed IDs are rejected.
    @Test func rejectsOtherURLs() {
        for text in ["https://item/1", "quickav://show/1", "quickav://item/", "quickav://item/abc", "quickav://item/1/2"] {
            #expect(DeepLink(url: URL(string: text)!) == nil, "\(text)")
        }
    }
}

/// What the Top Shelf shows, against a real server.
@Suite(.enabled(if: FileManager.default.isExecutableFile(atPath: adminBinary.path)), .serialized)
@MainActor
struct TopShelfFeedTests {
    /// Without a remembered server or profile there is nothing to show.
    @Test func emptyWithoutServer() async {
        let suite = "quickav.tests.\(UUID().uuidString)"
        defer { UserDefaults().removePersistentDomain(forName: suite) }
        let store = ServerStore(suite: suite)
        #expect(await TopShelfFeed(store: store).load().isEmpty)
        store.save(SavedServer(id: "x", name: "Gone", url: URL(string: "http://127.0.0.1:1")!, profileID: 1))
        #expect(await TopShelfFeed(store: store).load().isEmpty)
    }

    /// Continue Watching and Up Next of the last used profile, with progress, artwork and
    /// links; locked media never appears, even while the app itself is unlocked.
    @Test func sectionsOfLastProfile() async throws {
        let server = try await RunningServer(fixtures: ["movie_h264_aac.mp4", "show_episode_hevc.mp4", "vidl_episode.m4v"])
        let suite = "quickav.tests.\(UUID().uuidString)"
        let keychain = KeychainStore(service: "com.jackalworks.quickav.tests.\(UUID().uuidString)")
        defer { UserDefaults().removePersistentDomain(forName: suite) }
        let store = ServerStore(suite: suite)
        let model = AppModel(clientInfo: ClientInfo(name: "Test", platform: "tvOS", appVersion: "test"), store: store, keychain: keychain, defaults: UserDefaults(suiteName: suite)!)
        await model.connect(address: "127.0.0.1:\(server.url.port!)")
        try await model.createProfile(named: "Living Room")

        let movie = try #require(try await model.client!.items(in: .movies).first)
        await model.savePosition(1, item: movie.id)
        await model.refreshHome()

        let sections = await TopShelfFeed(store: store).load()
        let watching = try #require(sections.first)
        #expect(watching.title == "Continue Watching")
        let entry = try #require(watching.entries.first)
        #expect(entry.id == movie.id)
        #expect(entry.title == movie.title)
        let progress = try #require(entry.progress)
        #expect(progress > 0 && progress < 1)
        #expect(entry.imageURL == model.client!.artworkURL(item: movie.id))
        let serverID = model.info!.id
        #expect(DeepLink(url: entry.displayURL) == DeepLink(item: movie.id, server: serverID, play: false))
        #expect(DeepLink(url: entry.playURL) == DeepLink(item: movie.id, server: serverID, play: true))
        // Items already in Continue Watching are not repeated in Up Next.
        let ids = sections.flatMap(\.entries).map(\.id)
        #expect(Set(ids).count == ids.count)

        // Lock everything and unlock the app: the shelf must still show nothing locked.
        try admin(server, ["pin", "set"], input: "2468\n")
        try admin(server, ["lock", "add", server.media.path])
        await model.connect(to: server.url, profileID: model.profile?.id)
        try await model.unlock(pin: "2468")
        #expect(!model.continueWatching.isEmpty)
        #expect(await TopShelfFeed(store: store).load().isEmpty)
        keychain.remove(serverID)
    }
}

/// Opening `quickav://` links in the app.
@MainActor
struct OpenLinkTests {
    /// Links for the current server (or without a server) are kept until the library shows
    /// them; links for another server and other URLs are ignored.
    @Test func keepsLinksForThisServer() {
        let suite = "quickav.tests.\(UUID().uuidString)"
        defer { UserDefaults().removePersistentDomain(forName: suite) }
        let store = ServerStore(suite: suite)
        store.save(SavedServer(id: "abc", name: "Home", url: URL(string: "http://10.0.0.5:9393")!, profileID: 1))
        let model = AppModel(clientInfo: ClientInfo(name: "Test", platform: "tvOS", appVersion: "test"), store: store, defaults: UserDefaults(suiteName: suite)!)

        model.open(URL(string: "quickav://item/5?server=other&play=1")!)
        #expect(model.pendingLink == nil)
        model.open(URL(string: "https://example.com")!)
        #expect(model.pendingLink == nil)
        model.open(URL(string: "quickav://item/5?server=abc&play=1")!)
        #expect(model.pendingLink == DeepLink(item: 5, server: "abc", play: true))
        model.open(URL(string: "quickav://item/6")!)
        #expect(model.pendingLink == DeepLink(item: 6, server: nil, play: false))
    }
}
