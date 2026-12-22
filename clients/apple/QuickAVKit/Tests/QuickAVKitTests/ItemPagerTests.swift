import Foundation
import Testing
@testable import QuickAVKit

/// A fetch function that holds every request until the test releases it.
@MainActor
final class HeldFetch {
    /// Requests waiting: (offset, continuation).
    var waiting: [(offset: Int, continuation: CheckedContinuation<[Item], Never>)] = []
    /// Offsets requested, in order.
    var requested: [Int] = []

    /// The fetch function for the pager.
    func fetch(offset: Int, limit: Int) async -> [Item] {
        requested.append(offset)
        return await withCheckedContinuation { continuation in
            waiting.append((offset, continuation))
        }
    }

    /// Answers the oldest waiting request with items `from..<to`.
    func release(_ range: Range<Int>) {
        let request = waiting.removeFirst()
        request.continuation.resume(returning: range.map { testItem(id: $0) })
    }

    /// Lets queued tasks run until `condition` holds.
    func settle(until condition: () -> Bool) async {
        for _ in 0..<100 where !condition() {
            await Task.yield()
        }
    }
}

/// A minimal item with an ID.
func testItem(id: Int) -> Item {
    let json = #"{"id": \#(id), "category": "movies", "title": "Item \#(id)", "addedAt": 0}"#
    return try! JSONDecoder().decode(Item.self, from: Data(json.utf8))
}

/// Paged lists: no duplicates however loads overlap. A regression must fail, not hang:
/// every request is answered, and the suite has a time limit.
@Suite(.timeLimit(.minutes(1)))
@MainActor
struct ItemPagerTests {
    /// A second request while one is loading is ignored (it would ask for the same offset).
    @Test func overlappingLoadsDoNotDuplicate() async {
        let fetch = HeldFetch()
        let pager = ItemPager(pageSize: 2, fetch: fetch.fetch)
        async let first: Void = pager.loadMore()
        async let second: Void = pager.loadMore()
        await fetch.settle { !fetch.waiting.isEmpty }
        // Answer every request made (an overlapping load would ask for offset 0 again).
        await fetch.settle { fetch.waiting.count > 1 }
        while !fetch.waiting.isEmpty { fetch.release(0..<2) }
        _ = await (first, second)
        #expect(fetch.requested == [0])
        #expect(pager.items.map(\.id) == [0, 1])
    }

    /// A page that arrives after a reload belongs to the old list and is dropped.
    @Test func reloadDropsPagesInFlight() async {
        let fetch = HeldFetch()
        let pager = ItemPager(pageSize: 2, fetch: fetch.fetch)
        async let stale: Void = pager.loadMore()
        await fetch.settle { fetch.waiting.count == 1 }
        async let fresh: Void = pager.reload()
        await fetch.settle { fetch.waiting.count == 2 }
        fetch.release(0..<2)  // the stale answer
        fetch.release(0..<2)  // the reload's answer
        _ = await (stale, fresh)
        #expect(pager.items.map(\.id) == [0, 1])
    }

    /// A refresh (the library changed) loads the list again as far as it was loaded, and
    /// keeps the old one until the new one is complete: a grid keeps its place instead of
    /// emptying.
    @Test func refreshKeepsItsPlace() async {
        let fetch = HeldFetch()
        let pager = ItemPager(pageSize: 2, fetch: fetch.fetch)
        async let one: Void = pager.loadMore()
        await fetch.settle { !fetch.waiting.isEmpty }
        fetch.release(0..<2)
        await one
        async let two: Void = pager.loadMore()
        await fetch.settle { !fetch.waiting.isEmpty }
        fetch.release(2..<4)
        await two

        async let refreshed: Void = pager.refresh()
        await fetch.settle { !fetch.waiting.isEmpty }
        #expect(pager.items.map(\.id) == [0, 1, 2, 3])
        fetch.release(10..<12)
        await fetch.settle { !fetch.waiting.isEmpty }
        #expect(pager.items.map(\.id) == [0, 1, 2, 3], "still the old list")
        fetch.release(12..<14)
        await refreshed
        #expect(pager.items.map(\.id) == [10, 11, 12, 13])
        #expect(pager.hasMore)
        #expect(fetch.requested == [0, 2, 0, 2])
    }

    /// Pages follow each other; a short page ends the list; IDs never repeat.
    @Test func pagesAndEnd() async {
        let fetch = HeldFetch()
        let pager = ItemPager(pageSize: 2, fetch: fetch.fetch)
        async let one: Void = pager.loadMore()
        await fetch.settle { !fetch.waiting.isEmpty }
        fetch.release(0..<2)
        await one
        async let two: Void = pager.loadMore()
        await fetch.settle { !fetch.waiting.isEmpty }
        fetch.release(1..<2)  // overlaps the first page (the list changed meanwhile)
        await two
        #expect(pager.items.map(\.id) == [0, 1])
        #expect(!pager.hasMore)
        await pager.loadMore()
        #expect(fetch.requested == [0, 2])
    }
}
