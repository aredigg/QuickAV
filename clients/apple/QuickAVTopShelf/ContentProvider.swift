import QuickAVKit
import TVServices

/// The tvOS Top Shelf: Continue Watching and Up Next of the profile last used in the app.
///
/// tvOS calls this whenever QuickAV is in the top row of the home screen (and again after
/// the app calls `TVTopShelfContentProvider.topShelfContentDidChange()`). The server and
/// profile come from the app's `ServerStore`, shared through the App Group. Without a
/// server, or when it cannot be reached, it returns `nil` and tvOS shows the static Top
/// Shelf image from the asset catalog. Locked media never appears (see `TopShelfFeed`).
final class ContentProvider: TVTopShelfContentProvider {
    /// Loads the feed and answers with the sectioned content.
    ///
    /// The completion-handler form is overridden (not the `async` one) because the SDK's
    /// content types are not `Sendable`: the content is built on the loading task and handed
    /// straight to the handler.
    override func loadTopShelfContent(completionHandler: @escaping ((any TVTopShelfContent)?) -> Void) {
        let reply = Reply(handler: completionHandler)
        Task {
            let sections = await TopShelfFeed(store: ServerStore(suite: ServerStore.appGroup)).load()
            reply.handler(sections.isEmpty ? nil : TVTopShelfSectionedContent(sections: sections.map(Self.collection)))
        }
    }

    /// Carries the completion handler into the loading task. TVServices accepts the answer
    /// on any thread, and the handler is called exactly once.
    private struct Reply: @unchecked Sendable {
        /// The handler from `loadTopShelfContent(completionHandler:)`.
        let handler: ((any TVTopShelfContent)?) -> Void
    }

    /// One row.
    private static func collection(_ section: TopShelfFeed.Section) -> TVTopShelfItemCollection<TVTopShelfSectionedItem> {
        let collection = TVTopShelfItemCollection(items: section.entries.map(Self.item))
        collection.title = section.title
        return collection
    }

    /// One tile: 16:9 artwork, the title, progress, and links for select and play.
    private static func item(_ entry: TopShelfFeed.Entry) -> TVTopShelfSectionedItem {
        let item = TVTopShelfSectionedItem(identifier: String(entry.id))
        item.title = entry.title
        item.imageShape = .hdtv
        item.setImageURL(entry.imageURL, for: .screenScale1x)
        item.setImageURL(entry.imageURL, for: .screenScale2x)
        item.displayAction = TVTopShelfAction(url: entry.displayURL)
        item.playAction = TVTopShelfAction(url: entry.playURL)
        if let progress = entry.progress { item.playbackProgress = progress }
        return item
    }
}
