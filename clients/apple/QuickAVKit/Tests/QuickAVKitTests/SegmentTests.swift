import Accelerate
import AVFoundation
import Testing
@testable import QuickAVKit

/// Videos in segments (HTTP Live Streaming) as Apple's player sees them: every kind of
/// picture and sound, languages, subtitles, chapters and jumps. What the segments contain is
/// tested sample by sample in the server.
@MainActor
@Suite(.serialized, .enabled(if: FileManager.default.isExecutableFile(atPath: serverBinary.path)))
struct SegmentTests {
    /// Waits until `condition` holds.
    private func wait(_ what: Comment, seconds: Double = 10, until condition: () -> Bool) async throws {
        let deadline = ContinuousClock.now + .seconds(seconds)
        while !condition() {
            try #require(ContinuousClock.now < deadline, what)
            try await Task.sleep(for: .milliseconds(10))
        }
    }

    /// The segments of a server's only video.
    private func segments(_ server: RunningServer) async throws -> MediaStream {
        let client = APIClient(baseURL: server.url)
        let video = try #require(try await client.items(in: .standalone).first)
        return await client.segments(item: video.id)
    }

    /// A playback with somewhere to show its pictures: without that, the player does not even
    /// fetch the pictures of segments.
    private func watch(_ stream: MediaStream, start: Double = 0, prepare: @escaping (AVPlayerItem) -> Void = { _ in }) -> (VideoPlayback, AVPlayerItemVideoOutput) {
        let screen = AVPlayerItemVideoOutput(pixelBufferAttributes: CVPixelBufferAttributes())
        let playback = VideoPlayback(stream: stream, start: start, prepare: {
            $0.outputs.forEach($0.remove)
            $0.add(screen)
            prepare($0)
        })
        return (playback, screen)
    }

    /// Waits until a picture of the current time (at most `age` seconds old) is shown.
    private func picture(_ what: Comment, on screen: AVPlayerItemVideoOutput, of player: AVPlayer, age: Double = 0.2) async throws {
        try await wait(what) {
            let now = player.currentTime()
            let shown = screen.pixelBufferAndDisplayTime(forItemTime: now)
            return shown.pixelBuffer != nil && abs(now.seconds - shown.itemTimeForDisplay.seconds) < age
        }
    }

    /// Plays from just before the border of two segments across it, then from a jump back to
    /// its end, without a stall or an error.
    @Test(arguments: [
        ("hls_h264.m4v", 20.0), ("hls_hevc_hlg.mp4", 14), ("hls_hevc_hdr10.mp4", 14), ("playback_12s.mp4", 12),
    ])
    func playsAcrossSegmentsAndJumps(fixture: String, length: Double) async throws {
        let server = try await RunningServer(fixtures: [fixture])
        defer { server.discard() }
        let (playback, screen) = watch(try await segments(server), start: 5)
        playback.begin()
        try await wait("starts") { playback.phase == .started }
        let player = playback.player
        let item = try #require(player.currentItem)
        // HDR10 plays from the file when the screen does not show HDR; all else never does.
        let fromFile = (item.asset as? AVURLAsset)?.url.lastPathComponent == "stream"
        #expect(!fromFile || (fixture == "hls_hevc_hdr10.mp4" && !AVPlayer.eligibleForHDRPlayback))
        #expect(abs(item.duration.seconds - length) < 0.1, "\(item.duration.seconds)")
        // A start may move to the next key frame, at most two seconds later.
        #expect((4.9 ... 7.6).contains(player.currentTime().seconds))
        try await picture("a picture at the start", on: screen, of: player)
        try await wait("plays into another segment") { player.currentTime().seconds > 8.3 }
        try await picture("a picture in another segment", on: screen, of: player)
        #expect(item.presentationSize == CGSize(width: 320, height: 180))

        await player.seek(to: CMTime(seconds: 1, preferredTimescale: 600), toleranceBefore: .zero, toleranceAfter: .zero)
        #expect(abs(player.currentTime().seconds - 1) < 0.05)
        try await wait("plays after a jump back") { player.currentTime().seconds > 1.7 }
        try await picture("a picture after a jump back", on: screen, of: player)
        await player.seek(to: CMTime(seconds: length - 1.5, preferredTimescale: 600), toleranceBefore: .zero, toleranceAfter: .zero)
        try await wait("plays to its end") { playback.phase == .finished }

        let errors = await item.errorLog?.events ?? []
        #expect(errors.isEmpty, "\(errors.map { "\($0.errorStatusCode) \($0.errorComment ?? "")" })")
        playback.stop()
        await VideoPlayback.settle()
    }

    /// Every sound track, put together from its segments, decodes to the same sound as in the
    /// file, at the same time; and the pictures come at the same times.
    @Test(arguments: ["hls_h264.m4v", "hls_hevc_hlg.mp4", "hls_hevc_hdr10.mp4"])
    func soundAndPictureEqualTheFile(fixture: String) async throws {
        let server = try await RunningServer(fixtures: [fixture])
        defer { server.discard() }
        let main = try await segments(server).url
        let original = AVURLAsset(url: RunningServer.fixtureFile(fixture))
        for track in try await original.load(.tracks) where [.audio, .video].contains(track.mediaType) {
            let folder = main.deletingLastPathComponent().appending(path: "\(track.trackID)")
            let list = String(decoding: try await URLSession.shared.data(from: folder.appending(path: "index.m3u8")).0, as: UTF8.self)
            var file = try await URLSession.shared.data(from: folder.appending(path: "init.mp4")).0
            for name in list.split(separator: "\n") where name.hasSuffix(".m4s") {
                file += try await URLSession.shared.data(from: folder.appending(path: String(name))).0
            }
            let joined = server.directory.appending(path: "\(track.trackID).mp4")
            try file.write(to: joined)
            let copy = AVURLAsset(url: joined)
            let found = try #require(try await copy.load(.tracks).first)
            if track.mediaType == .video {
                let expected = try await times(of: track, in: original), seen = try await times(of: found, in: copy)
                #expect(expected.count == seen.count)
                #expect(zip(expected, seen).allSatisfy { abs($0 - $1) < 0.001 })
            } else {
                let expected = try await sound(of: track, in: original), seen = try await sound(of: found, in: copy)
                let rate = Double(expected.rate)
                #expect(expected.samples.map(abs).max() ?? 0 > 0.0005, "there is sound")
                #expect(abs(expected.samples.count - seen.samples.count) < 4096)
                // The sound rises all the time, so it fits in one place only.
                for second in [2, 7, Int(expected.samples.count) / expected.rate - 2] {
                    let (shift, likeness) = try #require(place(of: expected, at: second, in: seen))
                    #expect(likeness > 0.95, "track \(track.trackID) at \(second) s: other sound (\(likeness))")
                    #expect(abs(Double(shift) / rate) < 0.003, "track \(track.trackID) at \(second) s: \(Double(shift) / rate) s off")
                }
            }
        }
    }

    /// Gives every decoded piece of a track, in order, to `body`.
    private func decode(_ track: AVAssetTrack, in asset: AVAsset, as settings: sending [String: Any], _ body: (CMReadySampleBuffer<CMSampleBuffer.DynamicContent>) throws -> Void) async throws {
        let reader = try AVAssetReader(asset: asset)
        let output = reader.outputProvider(for: AVAssetReaderTrackOutput(track: track, outputSettings: settings))
        try reader.start()
        while let piece = try await output.next() { try body(piece) }
        #expect(reader.status == .completed)
    }

    /// The times of all pictures of a track, in order.
    private func times(of track: AVAssetTrack, in asset: AVAsset) async throws -> [Double] {
        var times: [Double] = []
        try await decode(track, in: asset, as: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange]) { picture in
            if case .pixelBuffer = picture.content { times.append(picture.presentationTimeStamp.seconds) }
        }
        return times
    }

    /// Decoded sound.
    private struct Sound {
        /// The first channel.
        var samples: [Float] = []
        /// Samples per second.
        var rate = 0
        /// When the first sample is heard, in samples.
        var start = 0
    }

    /// Where a tenth of a second of `expected` is heard in `seen`: how many samples later,
    /// and how alike they are there (1 is the same).
    private func place(of expected: Sound, at second: Int, in seen: Sound) -> (Int, Float)? {
        let length = expected.rate / 10, from = second * expected.rate - expected.start
        let piece = Array(expected.samples[from ..< from + length])
        let own = vDSP.sumOfSquares(piece)
        return (-4000 ... 4000).compactMap { shift -> (Int, Float)? in
            let at = second * expected.rate + shift - seen.start
            guard at >= 0, at + length <= seen.samples.count else { return nil }
            let there = seen.samples[at ..< at + length]
            return (shift, vDSP.dot(piece, there) / (own * vDSP.sumOfSquares(there)).squareRoot())
        }.max { $0.1 < $1.1 }
    }

    /// The decoded sound of a track, and when it is heard.
    private func sound(of track: AVAssetTrack, in asset: AVAsset) async throws -> Sound {
        var sound = Sound()
        try await decode(track, in: asset, as: [
            AVFormatIDKey: kAudioFormatLinearPCM, AVLinearPCMBitDepthKey: 32, AVLinearPCMIsFloatKey: true,
            AVLinearPCMIsNonInterleaved: false, AVLinearPCMIsBigEndianKey: false, AVNumberOfChannelsKey: 1,
        ]) { piece in
            guard let bytes = try piece.withUnsafeSampleBuffer({ try $0.dataBuffer?.dataBytes() }) else { return }
            if sound.samples.isEmpty {
                sound.rate = Int(piece.formatDescription?.audioStreamBasicDescription?.mSampleRate ?? 0)
                sound.start = Int((piece.outputPresentationTimeStamp.seconds * Double(sound.rate)).rounded())
            }
            sound.samples += bytes.withUnsafeBytes { Array($0.bindMemory(to: Float.self)) }
        }
        return sound
    }

    /// The menus offer all languages; changing the sound while it plays goes on playing; and
    /// chosen subtitles appear at their time, in the chosen language, with their styles.
    @Test func languagesAndSubtitles() async throws {
        /// Collects the subtitles shown.
        final class Shown: NSObject, AVPlayerItemLegibleOutputPushDelegate {
            nonisolated(unsafe) var texts: [(String, Double)] = []
            nonisolated func legibleOutput(_ output: AVPlayerItemLegibleOutput, didOutputAttributedStrings strings: [NSAttributedString], nativeSampleBuffers: [Any], forItemTime time: CMTime) {
                texts += strings.map { ($0.string, time.seconds) }
            }
        }
        let server = try await RunningServer(fixtures: ["hls_h264.m4v"])
        defer { server.discard() }
        let shown = Shown(), output = AVPlayerItemLegibleOutput()
        output.setDelegate(shown, queue: .main)
        let (playback, _) = watch(try await segments(server)) { $0.add(output) }
        playback.begin()
        try await wait("starts") { playback.phase == .started }
        let player = playback.player, item = try #require(player.currentItem)

        let sounds = try #require(try await item.asset.loadMediaSelectionGroup(for: .audible))
        #expect(sounds.options.map(\.displayName).count == 3)
        #expect(sounds.options.compactMap { $0.locale?.language.languageCode?.identifier } == ["en", "nb", "en"])
        // The player begins with the same sound as from the file (it follows the system's language).
        let file = AVURLAsset(url: RunningServer.fixtureFile("hls_h264.m4v"))
        let fileSounds = try #require(try await file.loadMediaSelectionGroup(for: .audible))
        let other = ObservablePlayer.make(), fileItem = AVPlayerItem(asset: file)
        other.replaceCurrentItem(with: fileItem)
        try await wait("the file is ready") { fileItem.status == .readyToPlay }
        let usual = fileItem.currentMediaSelection.selectedMediaOption(in: fileSounds)
        #expect(item.currentMediaSelection.selectedMediaOption(in: sounds)?.locale?.language.languageCode == usual?.locale?.language.languageCode)
        let subtitles = try #require(try await item.asset.loadMediaSelectionGroup(for: .legible))
        #expect(subtitles.options.compactMap { $0.locale?.language.languageCode?.identifier } == ["en", "nb"])

        item.select(subtitles.options[0], in: subtitles)
        item.select(sounds.options[1], in: sounds)
        try await wait("plays on in Norwegian") { player.currentTime().seconds > 6.5 }
        item.select(sounds.options[2], in: sounds)
        try await wait("plays on in surround") { player.currentTime().seconds > 8 }
        let welcome = try #require(shown.texts.first { $0.0 == "Hello & welcome" }, "\(shown.texts)")
        #expect(abs(welcome.1 - 1) < 0.3, "at \(welcome.1)")
        #expect(shown.texts.contains { $0.0 == "Across the border\nof two segments" }, "\(shown.texts)")

        item.select(subtitles.options[1], in: subtitles)
        await player.seek(to: CMTime(seconds: 14, preferredTimescale: 600))
        try await wait("Norwegian subtitles") { shown.texts.contains { $0.0 == "Ha det så bra" } }
        #expect(await item.errorLog?.events.isEmpty ?? true)
        playback.stop()
        await VideoPlayback.settle()
    }

    /// The chapters become the player's own kind (the Apple TV's player shows them): each
    /// lasts until the next one.
    @Test func chapters() async throws {
        let server = try await RunningServer(fixtures: ["hls_h264.m4v"])
        defer { server.discard() }
        let client = APIClient(baseURL: server.url)
        let video = try #require(try await client.items(in: .standalone).first)
        let chapters = try await client.item(video.id).chapters
        let markers = Chapter.markers(chapters, until: 20)
        #expect(markers.map(\.timeRange.start.seconds) == [0, 7, 14])
        #expect(markers.map(\.timeRange.end.seconds) == [7, 14, 20])
        var titles: [String?] = []
        for marker in markers { titles.append(try await marker.items.first?.load(.stringValue)) }
        #expect(titles == chapters.map(\.title))
        #expect(Chapter.markers([], until: 20).isEmpty)
        #expect(Chapter.markers(chapters, until: 10).count == 2, "a chapter after the end is left out")
    }

    /// A video of more than three hours is played in segments without being asked to, and
    /// plays at once from near its end.
    @Test func longVideosPlayInSegments() async throws {
        let server = try await RunningServer(fixtures: ["hls_long.mp4", "hls_h264.m4v"])
        defer { server.discard() }
        let client = APIClient(baseURL: server.url)
        for video in try await client.items(in: .standalone) {
            let stream = await client.video(item: video.id), long = video.title == "Long Course"
            #expect(stream.url.lastPathComponent == (long ? "main.m3u8" : "stream"))
            #expect(stream.file == (long ? client.streamURL(item: video.id) : nil))
            guard long else { continue }
            let (playback, screen) = watch(stream, start: 11000)
            playback.begin()
            try await wait("plays near the end") { playback.phase == .started && playback.player.currentTime().seconds > 11001 }
            try await picture("a picture near the end", on: screen, of: playback.player, age: 5.1)
            #expect((playback.player.currentItem?.asset as? AVURLAsset)?.url == stream.url)
            #expect(playback.player.currentItem?.duration.seconds == 11400)
            playback.stop()
            await VideoPlayback.settle()
        }
    }

    /// Locked videos play in segments only with the unlock token.
    @Test func lockedVideosPlayWhenUnlocked() async throws {
        let server = try await RunningServer(fixtures: ["playback_12s.mp4"])
        defer { server.discard() }
        try server.admin("lock", "add", server.media.path)
        try server.admin("pin", "set", input: "2468\n2468\n")
        let client = APIClient(baseURL: server.url)
        _ = try await client.unlock(pin: "2468")
        let clip = try #require(try await client.items(in: .standalone).first)
        let stream = await client.segments(item: clip.id)
        let (playback, screen) = watch(stream, start: 5)
        playback.begin()
        try await wait("plays") { playback.phase == .started && playback.player.currentTime().seconds > 6.5 }
        try await picture("a picture", on: screen, of: playback.player)
        playback.stop()
        await VideoPlayback.settle()

        let locked = VideoPlayback(stream: MediaStream(url: stream.url))
        locked.begin()
        try await wait("stays locked") { locked.phase == .failed }
        locked.stop()
        await VideoPlayback.settle()
    }

    /// When the segments cannot start, the file plays from the same position; without a file,
    /// playback fails.
    @Test func playsTheFileWhenSegmentsCannotStart() async throws {
        let server = try await RunningServer(fixtures: ["playback_12s.mp4"])
        defer { server.discard() }
        var stream = MediaStream(url: server.url.appending(path: "api/v1/missing.m3u8"))
        stream.file = try await segments(server).file
        let playback = VideoPlayback(stream: stream, start: 5)
        playback.begin()
        try await wait("plays the file") { playback.phase == .started && playback.player.currentTime().seconds > 5.3 }
        playback.stop()
        await VideoPlayback.settle()

        stream.file = nil
        let failing = VideoPlayback(stream: stream)
        failing.begin()
        try await wait("fails") { failing.phase == .failed }
        failing.stop()
        await VideoPlayback.settle()
    }

    /// When a file turns out not to be fit for segments, its address leads to the file, and
    /// the player plays that. Ordinary videos are played from the file to begin with.
    @Test func otherVideosPlayFromTheFile() async throws {
        let server = try await RunningServer(fixtures: ["fragmented.mp4"])
        defer { server.discard() }
        let client = APIClient(baseURL: server.url)
        let video = try #require(try await client.items(in: .standalone).first)
        #expect(await client.video(item: video.id).url == client.streamURL(item: video.id))
        let playback = VideoPlayback(stream: await client.segments(item: video.id))
        playback.begin()
        try await wait("plays") { playback.phase == .finished || playback.player.currentTime().seconds > 1 }
        playback.stop()
        await VideoPlayback.settle()
    }
}
