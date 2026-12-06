import QuickAVKit
import SwiftUI
#if canImport(UIKit)
import UIKit
#else
import AppKit
#endif

/// Keeps downloaded artwork in memory so scrolling back does not reload it.
actor ArtworkCache {
    /// The shared cache.
    static let shared = ArtworkCache()
    /// Image data by URL.
    private var images: [URL: Data] = [:]
    /// Insertion order, for evicting the oldest entries.
    private var order: [URL] = []
    /// Most images kept.
    private let capacity = 300

    /// Returns cached data or downloads it with the given headers.
    func data(for url: URL, headers: [String: String]) async -> Data? {
        if let cached = images[url] { return cached }
        var request = URLRequest(url: url)
        headers.forEach { request.setValue($0.value, forHTTPHeaderField: $0.key) }
        guard let (data, response) = try? await URLSession.shared.data(for: request),
              (response as? HTTPURLResponse)?.statusCode == 200 else { return nil }
        images[url] = data
        order.append(url)
        if order.count > capacity {
            images[order.removeFirst()] = nil
        }
        return data
    }
}

/// Turns image data into a SwiftUI image on any platform.
func platformImage(_ data: Data) -> Image? {
    #if canImport(UIKit)
    UIImage(data: data).map(Image.init(uiImage:))
    #else
    NSImage(data: data).map(Image.init(nsImage:))
    #endif
}

/// An item's embedded cover image, with a symbol while loading or when there is none.
struct ArtworkView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The item whose artwork is shown.
    let item: Int
    /// The symbol shown without artwork.
    var placeholder = "film"
    /// The loaded image.
    @State private var image: Image?

    /// The image or the placeholder.
    var body: some View {
        // The image sits in an overlay so its own size never changes the frame the caller
        // gives this view (e.g. a 16:9 card showing square cover art).
        Rectangle()
            .fill(.quaternary)
            .overlay {
                if let image {
                    image.resizable().scaledToFill()
                } else {
                    Image(systemName: placeholder)
                        .font(.largeTitle)
                        .foregroundStyle(.secondary)
                }
            }
            .clipped()
        .task(id: item) {
            guard let client = model.client else { return }
            let headers = await client.playbackHeaders()
            if let data = await ArtworkCache.shared.data(for: client.artworkURL(item: item), headers: headers) {
                image = platformImage(data)
            }
        }
    }
}
