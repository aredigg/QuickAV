import Foundation
import Testing
@testable import QuickAVKit

/// The music queue (Design.md §5.9.3): order, next and previous, repeat and shuffle.
struct PlayQueueTests {
    /// Five tracks with IDs 1…5.
    private let tracks = (1...5).map { testItem(id: $0) }

    /// A generator with a fixed sequence, so shuffles are repeatable.
    private struct Fixed: RandomNumberGenerator {
        /// The state.
        var state: UInt64 = 42
        /// The next number (SplitMix64).
        mutating func next() -> UInt64 {
            state &+= 0x9E37_79B9_7F4A_7C15
            var z = state
            z = (z ^ (z >> 30)) &* 0xBF58_476D_1CE4_E5B9
            z = (z ^ (z >> 27)) &* 0x94D0_49BB_1331_11EB
            return z ^ (z >> 31)
        }
    }

    /// Starts at the chosen track; an unknown one starts at the first.
    @Test func startsAtTheChosenTrack() {
        #expect(PlayQueue(tracks, startingAt: 3).current?.id == 3)
        #expect(PlayQueue(tracks, startingAt: 99).current?.id == 1)
        #expect(PlayQueue([], startingAt: nil).current == nil)
    }

    /// At the end of a track: the next one; at the end of the queue it stops unless
    /// repeating; repeat one plays the same track again.
    @Test func advancesFollowingTheRepeatMode() {
        var queue = PlayQueue(tracks, startingAt: 4)
        #expect(queue.advance() && queue.current?.id == 5)
        #expect(!queue.advance() && queue.current?.id == 5, "the end: stops")
        queue.repeatMode = .all
        #expect(queue.advance() && queue.current?.id == 1)
        queue.repeatMode = .one
        #expect(queue.advance() && queue.current?.id == 1)
    }

    /// Next wraps around; back stops at the first track.
    @Test func nextAndBack() {
        var queue = PlayQueue(tracks, startingAt: 5)
        queue.next()
        #expect(queue.current?.id == 1)
        queue.back()
        #expect(queue.current?.id == 1)
        queue.next()
        queue.back()
        #expect(queue.current?.id == 1)
    }

    /// Repeat cycles off → all → one → off.
    @Test func repeatCycles() {
        var queue = PlayQueue(tracks, startingAt: nil)
        #expect(queue.repeatMode == .off)
        queue.cycleRepeat()
        #expect(queue.repeatMode == .all)
        queue.cycleRepeat()
        #expect(queue.repeatMode == .one)
        queue.cycleRepeat()
        #expect(queue.repeatMode == .off)
    }

    /// Shuffle keeps the playing track first and mixes the rest; turning it off brings the
    /// album order back at the same track.
    @Test func shuffleKeepsThePlayingTrack() {
        var queue = PlayQueue(tracks, startingAt: 3)
        var generator = Fixed()
        queue.setShuffle(true, using: &generator)
        #expect(queue.isShuffled)
        #expect(queue.current?.id == 3)
        #expect(queue.tracks.first?.id == 3)
        #expect(Set(queue.tracks.map(\.id)) == Set(1...5))
        #expect(queue.tracks.map(\.id) != [3, 1, 2, 4, 5], "mixed (with this generator)")
        queue.next()
        let playing = queue.current?.id
        queue.setShuffle(false, using: &generator)
        #expect(!queue.isShuffled)
        #expect(queue.tracks.map(\.id) == [1, 2, 3, 4, 5])
        #expect(queue.current?.id == playing)
    }

    /// Shuffle chosen before anything plays is kept (the player carries it to the next
    /// queue).
    @Test func shuffleOnAnEmptyQueueIsKept() {
        var queue = PlayQueue([], startingAt: nil)
        queue.setShuffle(true)
        #expect(queue.isShuffled)
        queue.setShuffle(false)
        #expect(!queue.isShuffled)
    }
}
