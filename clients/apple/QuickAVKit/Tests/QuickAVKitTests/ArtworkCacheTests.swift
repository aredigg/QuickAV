import CoreGraphics
import Foundation
import ImageIO
import Testing
import UniformTypeIdentifiers
@testable import QuickAVKit

/// Artwork kept in memory at the size it is shown at (covers, backgrounds, the music
/// screen and Now Playing).
struct ArtworkCacheTests {
    /// A PNG of one colour and the given size.
    private func png(width: Int, height: Int) throws -> Data {
        let context = try #require(CGContext(
            data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
            space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ))
        context.setFillColor(red: 0.2, green: 0.4, blue: 0.6, alpha: 1)
        context.fill(CGRect(x: 0, y: 0, width: width, height: height))
        let image = try #require(context.makeImage())
        let data = NSMutableData()
        let destination = try #require(CGImageDestinationCreateWithData(data, UTType.png.identifier as CFString, 1, nil))
        CGImageDestinationAddImage(destination, image, nil)
        #expect(CGImageDestinationFinalize(destination))
        return data as Data
    }

    /// A cache whose requests to `host` are answered with `picture`, or "404 Not Found"
    /// for paths ending in `none`.
    private func cache(host: String, picture: Data, budget: Int = 128 << 20) -> ArtworkCache {
        StubProtocol.register(host: host) { request in
            request.url?.lastPathComponent == "none"
                ? StubResponse(status: 404, body: Data())
                : StubResponse(status: 200, body: picture)
        }
        return ArtworkCache(urlSession: stubSession(), budget: budget)
    }

    /// The artwork URL of an item on a host.
    private func url(_ host: String, item: Int) -> URL {
        URL(string: "http://\(host)/api/v1/items/\(item)/artwork")!
    }

    /// Pictures are decoded no larger than they are shown: the longer side at the size's
    /// pixels, the shape kept. Each size is a picture of its own.
    @Test func decodesAtTheShownSize() async throws {
        let host = "artwork-size.test"
        let cache = cache(host: host, picture: try png(width: 3000, height: 1500))
        let card = try #require(await cache.image(for: url(host, item: 1), headers: [:], size: .card))
        #expect(card.width == 800)
        #expect(card.height == 400)
        let large = try #require(await cache.image(for: url(host, item: 1), headers: [:], size: .large))
        #expect(large.width == 1600)
        #expect(large.height == 800)
        #expect(StubProtocol.seen(host: host).count == 2)
    }

    /// Pictures smaller than where they are shown keep their size.
    @Test func smallPicturesAreNotEnlarged() async throws {
        let host = "artwork-small.test"
        let cache = cache(host: host, picture: try png(width: 300, height: 200))
        let image = try #require(await cache.image(for: url(host, item: 1), headers: [:], size: .large))
        #expect(image.width == 300)
        #expect(image.height == 200)
    }

    /// A picture is loaded once, also when several views ask for it at the same time, and
    /// comes from memory afterwards.
    @Test func loadsAPictureOnce() async throws {
        let host = "artwork-once.test"
        let cache = cache(host: host, picture: try png(width: 100, height: 100))
        let address = url(host, item: 1)
        await withTaskGroup(of: CGImage?.self) { group in
            for _ in 0..<5 { group.addTask { await cache.image(for: address, headers: [:], size: .card) } }
            for await image in group { #expect(image != nil) }
        }
        #expect(await cache.image(for: address, headers: [:], size: .card) != nil)
        #expect(StubProtocol.seen(host: host).count == 1)
    }

    /// Over its memory budget, the cache lets the least recently used pictures go.
    @Test func staysWithinItsBudget() async throws {
        let host = "artwork-budget.test"
        let picture = try png(width: 100, height: 100)
        // What one decoded picture takes; the budget has room for two and a half.
        let measure = cache(host: host, picture: picture)
        _ = await measure.image(for: url(host, item: 0), headers: [:], size: .card)
        let one = await measure.cost
        #expect(one >= 100 * 100 * 3)
        let cache = cache(host: host, picture: picture, budget: one * 5 / 2)

        _ = await cache.image(for: url(host, item: 1), headers: [:], size: .card)
        _ = await cache.image(for: url(host, item: 2), headers: [:], size: .card)
        _ = await cache.image(for: url(host, item: 1), headers: [:], size: .card)  // 2 is now the oldest
        _ = await cache.image(for: url(host, item: 3), headers: [:], size: .card)  // so 2 goes
        #expect(await cache.cost == one * 2)

        let loads = StubProtocol.seen(host: host).count
        _ = await cache.image(for: url(host, item: 1), headers: [:], size: .card)
        _ = await cache.image(for: url(host, item: 3), headers: [:], size: .card)
        #expect(StubProtocol.seen(host: host).count == loads, "1 and 3 kept")
        _ = await cache.image(for: url(host, item: 2), headers: [:], size: .card)
        #expect(StubProtocol.seen(host: host).count == loads + 1, "2 loaded again")
    }

    /// Items without artwork give nothing, and the request carries the headers (the unlock
    /// token).
    @Test func missingArtworkAndHeaders() async throws {
        let host = "artwork-missing.test"
        let cache = cache(host: host, picture: Data())
        let missing = URL(string: "http://\(host)/api/v1/items/1/none")!
        #expect(await cache.image(for: missing, headers: ["X-QuickAV-Unlock": "token"], size: .card) == nil)
        #expect(await cache.cost == 0)
        #expect(StubProtocol.seen(host: host).first?.value(forHTTPHeaderField: "X-QuickAV-Unlock") == "token")
    }

    /// The artwork as the server sends it, for the video player's info panel.
    @Test func downloadsTheArtworkAsSent() async throws {
        let host = "artwork-download.test"
        let picture = try png(width: 10, height: 10)
        _ = cache(host: host, picture: picture)
        #expect(await ArtworkCache.download(url(host, item: 1), headers: [:], urlSession: stubSession()) == picture)
        #expect(await ArtworkCache.download(URL(string: "http://\(host)/none")!, headers: [:], urlSession: stubSession()) == nil)
    }
}
