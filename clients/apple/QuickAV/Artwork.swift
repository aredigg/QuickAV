import QuickAVKit
import SwiftUI
#if canImport(UIKit)
import UIKit
#else
import AppKit
#endif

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
    /// How large the picture is decoded.
    var size = ArtworkSize.card
    /// The loaded picture.
    @State private var image: CGImage?

    /// The image or the placeholder.
    var body: some View {
        // The image sits in an overlay so its own size never changes the frame the caller
        // gives this view (e.g. a 16:9 card showing square cover art).
        Rectangle()
            .fill(.quaternary)
            .overlay {
                if let image {
                    Image(decorative: image, scale: 1).resizable().scaledToFill()
                } else {
                    Image(systemName: placeholder)
                        .font(.largeTitle)
                        .foregroundStyle(.secondary)
                }
            }
            .clipped()
        .task(id: item) {
            guard let client = model.client else { return }
            image = await ArtworkCache.shared.image(for: client.artworkURL(item: item), headers: await client.playbackHeaders(), size: size)
        }
    }
}
