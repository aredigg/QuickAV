import CoreGraphics
import Foundation
import ImageIO
import Testing
@testable import QuickAVKit

/// The frames the app takes from streams for Home's Last tile (Design.md §5.1, Q-UX-33).
struct FrameStoreTests {
    /// A store in its own temporary folder.
    private func store() -> FrameStore {
        FrameStore(directory: FileManager.default.temporaryDirectory.appending(path: "quickav-frames-\(UUID().uuidString)"))
    }

    /// A frame is found again by server, item and position (whole seconds); nothing else
    /// matches it.
    @Test func keepsFramesByServerItemAndPosition() throws {
        let frames = store()
        #expect(frames.data(server: "a", item: 1, position: 12) == nil)
        try frames.save(Data([1, 2, 3]), server: "a", item: 1, position: 12.4)
        #expect(frames.data(server: "a", item: 1, position: 12.0) == Data([1, 2, 3]))
        #expect(frames.data(server: "a", item: 1, position: 13) == nil)
        #expect(frames.data(server: "a", item: 2, position: 12) == nil)
        #expect(frames.data(server: "b", item: 1, position: 12) == nil)
    }

    /// A new position replaces the item's older frame, leaving other items alone.
    @Test func newPositionReplacesTheOldFrame() throws {
        let frames = store()
        try frames.save(Data([1]), server: "a", item: 1, position: 10)
        try frames.save(Data([9]), server: "a", item: 2, position: 10)
        try frames.save(Data([2]), server: "a", item: 1, position: 20)
        #expect(frames.data(server: "a", item: 1, position: 10) == nil)
        #expect(frames.data(server: "a", item: 1, position: 20) == Data([2]))
        #expect(frames.data(server: "a", item: 2, position: 10) == Data([9]))
    }

    /// Server IDs are used safely as file names.
    @Test func oddServerIDs() throws {
        let frames = store()
        try frames.save(Data([7]), server: "../x/y z", item: 3, position: 1)
        #expect(frames.data(server: "../x/y z", item: 3, position: 1) == Data([7]))
    }
}

/// Taking a frame from a real server's stream.
@Suite(.enabled(if: FileManager.default.isExecutableFile(atPath: serverBinary.path)))
struct FrameGrabberTests {
    /// A JPEG of the video at the asked position, no larger than asked.
    @Test func grabsAFrameFromTheStream() async throws {
        let server = try await RunningServer(fixtures: ["movie_h264_aac.mp4"])
        defer { server.stop() }
        let client = APIClient(baseURL: server.url)
        let movie = try #require(try await client.items(in: .movies).first)
        let jpeg = try await FrameGrabber.jpeg(url: client.streamURL(item: movie.id), headers: await client.playbackHeaders(), at: 1, maxPixelSize: 160)
        let source = try #require(CGImageSourceCreateWithData(jpeg as CFData, nil))
        #expect(CGImageSourceGetType(source) as String? == "public.jpeg")
        let image = try #require(CGImageSourceCreateImageAtIndex(source, 0, nil))
        #expect(image.width == 160)
        #expect(image.height == 90)
    }

    /// A stream that cannot be read throws rather than returning an empty image.
    @Test func unreadableStreamThrows() async throws {
        await #expect(throws: (any Error).self) {
            _ = try await FrameGrabber.jpeg(url: URL(string: "http://127.0.0.1:1/none.mp4")!, headers: [:], at: 1)
        }
    }
}
