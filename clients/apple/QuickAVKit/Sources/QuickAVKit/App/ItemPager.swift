import Foundation
import Observation

/// A list of items loaded page by page, such as a category grid.
///
/// Loads never overlap: a request for more while a page is loading is ignored (it would
/// ask for the same offset and add the page twice). A reload starts a new list; a page
/// still on its way for the old list is dropped when it arrives. Items whose ID is already
/// in the list are skipped, so a list that changed on the server between two pages never
/// shows an item twice. A refresh (the library changed) loads the list again as far as it
/// was loaded and swaps it in at once, so a grid keeps its place.
@MainActor
@Observable
public final class ItemPager {
    /// The items loaded so far.
    public private(set) var items: [Item] = []
    /// Whether more pages may exist.
    public private(set) var hasMore = true

    /// Items per page.
    @ObservationIgnored private let pageSize: Int
    /// Fetches `limit` items starting at `offset`; an empty result on errors.
    @ObservationIgnored private let fetch: @MainActor (Int, Int) async -> [Item]
    /// Whether a page is loading.
    @ObservationIgnored private var loading = false
    /// Grows with every reload; pages for an older list are dropped.
    @ObservationIgnored private var generation = 0

    /// Creates a pager; `fetch(offset, limit)` loads one page.
    public init(pageSize: Int, fetch: @escaping @MainActor (Int, Int) async -> [Item]) {
        self.pageSize = pageSize
        self.fetch = fetch
    }

    /// Starts the list again and loads the first page.
    public func reload() async {
        generation += 1
        items = []
        hasMore = true
        loading = false
        await loadMore()
    }

    /// Loads the list again, page by page, as far as it was loaded (at least one page), and
    /// replaces it once complete: until then the old list stays.
    public func refresh() async {
        generation += 1
        let started = generation
        let target = max(items.count, pageSize)
        loading = true
        var fresh: [Item] = []
        var known = Set<Int>()
        var more = true
        while more, fresh.count < target {
            let page = await fetch(fresh.count, pageSize)
            guard started == generation else { return }
            fresh += page.filter { known.insert($0.id).inserted }
            more = page.count == pageSize
        }
        loading = false
        items = fresh
        hasMore = more
    }

    /// Loads the next page, unless one is loading or the list is complete.
    public func loadMore() async {
        guard hasMore, !loading else { return }
        loading = true
        let started = generation
        let page = await fetch(items.count, pageSize)
        guard started == generation else { return }
        loading = false
        var known = Set(items.map(\.id))
        items += page.filter { known.insert($0.id).inserted }
        hasMore = page.count == pageSize
    }
}
