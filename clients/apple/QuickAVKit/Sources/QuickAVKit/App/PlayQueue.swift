import Foundation

/// The music queue (Design.md §5.9.3): the tracks in play order, the current one, repeat
/// and shuffle. A value type so the rules are tested apart from the player.
public struct PlayQueue: Sendable, Equatable {
    /// How the queue repeats.
    public enum Repeat: Sendable, Equatable {
        /// Stop at the end.
        case off
        /// Start the queue again.
        case all
        /// Repeat the current track.
        case one
    }

    /// The tracks in play order (shuffled when shuffle is on).
    public private(set) var tracks: [Item]
    /// The index of the current track in ``tracks``.
    public private(set) var index: Int
    /// The repeat mode.
    public var repeatMode = Repeat.off
    /// Whether shuffle is on.
    public private(set) var isShuffled = false
    /// The tracks in album order, for turning shuffle off.
    private var original: [Item]

    /// A queue of `tracks` starting at the track with ID `start` (the first when `nil` or
    /// not in the list).
    public init(_ tracks: [Item], startingAt start: Int?) {
        self.tracks = tracks
        original = tracks
        index = tracks.firstIndex { $0.id == start } ?? 0
    }

    /// The current track; `nil` for an empty queue.
    public var current: Item? { tracks.indices.contains(index) ? tracks[index] : nil }

    /// Moves on after a track ended, following the repeat mode. Returns whether to play
    /// (`false` at the end of the queue without repeat).
    public mutating func advance() -> Bool {
        guard !tracks.isEmpty else { return false }
        switch repeatMode {
        case .one:
            return true
        case .all:
            index = (index + 1) % tracks.count
            return true
        case .off:
            guard index + 1 < tracks.count else { return false }
            index += 1
            return true
        }
    }

    /// The next track, wrapping around to the first.
    public mutating func next() {
        guard !tracks.isEmpty else { return }
        index = (index + 1) % tracks.count
    }

    /// The previous track; stays on the first.
    public mutating func back() {
        index = max(index - 1, 0)
    }

    /// Off → all → one → off.
    public mutating func cycleRepeat() {
        repeatMode = switch repeatMode {
        case .off: .all
        case .all: .one
        case .one: .off
        }
    }

    /// Turns shuffle on (the playing track first, the rest mixed) or off (album order, at
    /// the same track). On an empty queue it is only noted, for the next queue.
    public mutating func setShuffle(_ on: Bool, using generator: inout some RandomNumberGenerator) {
        guard on != isShuffled, let playing = current else {
            isShuffled = on
            return
        }
        isShuffled = on
        if on {
            var rest = original.filter { $0.id != playing.id }
            rest.shuffle(using: &generator)
            tracks = [playing] + rest
            index = 0
        } else {
            tracks = original
            index = original.firstIndex { $0.id == playing.id } ?? 0
        }
    }

    /// Turns shuffle on or off with the system's random numbers.
    public mutating func setShuffle(_ on: Bool) {
        var generator = SystemRandomNumberGenerator()
        setShuffle(on, using: &generator)
    }
}
