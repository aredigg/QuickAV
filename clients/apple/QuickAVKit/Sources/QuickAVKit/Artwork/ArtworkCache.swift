import CoreGraphics
import Foundation
import ImageIO

/// How large artwork is decoded, in pixels along its longer side: enough for where it is
/// shown and no more. An embedded cover can be thousands of pixels wide, and each one
/// decoded at full size takes tens of megabytes (Apple TV ends apps that use too much).
public enum ArtworkSize: Int, Sendable {
    /// Cards in grids.
    case card = 800
    /// A page's background, dimmed behind the text.
    case background = 1280
    /// One large picture: the detail page, the music screen, Home's first tile, Now
    /// Playing.
    case large = 1600
}

/// Keeps artwork in memory, decoded at the size it is shown at, so scrolling back does not
/// load it again. Within a memory budget, the least recently used going first; a picture
/// several views ask for at once is loaded once.
public actor ArtworkCache {
    /// The app's cache.
    public static let shared = ArtworkCache()

    /// A picture at a size.
    private struct Key: Hashable {
        /// Where the picture comes from.
        let url: URL
        /// The size it is decoded at.
        let size: ArtworkSize
    }

    /// Loads the pictures.
    private let urlSession: URLSession
    /// The most memory the decoded pictures may take, in bytes.
    private let budget: Int
    /// The decoded pictures.
    private var images: [Key: CGImage] = [:]
    /// Their keys, the least recently used first.
    private var order: [Key] = []
    /// The pictures being loaded.
    private var loading: [Key: Task<CGImage?, Never>] = [:]
    /// The memory the decoded pictures take, in bytes.
    public private(set) var cost = 0

    /// Creates a cache keeping at most `budget` bytes of decoded pictures (128 MB).
    public init(urlSession: URLSession = .shared, budget: Int = 128 << 20) {
        self.urlSession = urlSession
        self.budget = budget
    }

    /// The picture at `url` decoded at `size`: from memory, or loaded with `headers`;
    /// `nil` when there is none.
    public func image(for url: URL, headers: [String: String], size: ArtworkSize) async -> CGImage? {
        let key = Key(url: url, size: size)
        if let cached = images[key] {
            order.removeAll { $0 == key }
            order.append(key)
            return cached
        }
        if let running = loading[key] { return await running.value }
        let task = Task { [urlSession] in await Self.load(url, headers: headers, size: size, urlSession: urlSession) }
        loading[key] = task
        let image = await task.value
        loading[key] = nil
        if let image { keep(image, for: key) }
        return image
    }

    /// Keeps a picture; over the budget, the least recently used ones go (the newest
    /// stays, even alone over the budget).
    private func keep(_ image: CGImage, for key: Key) {
        guard images[key] == nil else { return }
        images[key] = image
        order.append(key)
        cost += Self.cost(of: image)
        while cost > budget, order.count > 1 {
            let oldest = order.removeFirst()
            if let gone = images.removeValue(forKey: oldest) { cost -= Self.cost(of: gone) }
        }
    }

    /// The memory a decoded picture takes.
    private static func cost(of image: CGImage) -> Int {
        image.bytesPerRow * image.height
    }

    /// Downloads a picture and decodes it at `size`, away from the cache and the main
    /// thread.
    @concurrent
    private nonisolated static func load(_ url: URL, headers: [String: String], size: ArtworkSize, urlSession: URLSession) async -> CGImage? {
        guard let data = await download(url, headers: headers, urlSession: urlSession) else { return nil }
        return downsample(data, maxPixels: size.rawValue)
    }

    /// Downloads a picture as the server sends it (artwork, backgrounds); `nil` when there
    /// is none.
    public nonisolated static func download(_ url: URL, headers: [String: String], urlSession: URLSession = .shared) async -> Data? {
        var request = URLRequest(url: url)
        headers.forEach { request.setValue($0.value, forHTTPHeaderField: $0.key) }
        guard let (data, response) = try? await urlSession.data(for: request),
              (response as? HTTPURLResponse)?.statusCode == 200 else { return nil }
        return data
    }

    /// Decodes image data at most `maxPixels` along its longer side (never larger than it
    /// is), and decodes it now rather than when it is first drawn, on the main thread.
    public nonisolated static func downsample(_ data: Data, maxPixels: Int) -> CGImage? {
        guard let source = CGImageSourceCreateWithData(data as CFData, [kCGImageSourceShouldCache: false] as CFDictionary) else { return nil }
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceShouldCacheImmediately: true,
            kCGImageSourceThumbnailMaxPixelSize: maxPixels,
        ]
        return CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
    }
}
