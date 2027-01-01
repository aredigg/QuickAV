import AVFoundation
import Foundation
import Testing
@testable import QuickAVKit

/// Audio and subtitle switching: the system players build their audio and subtitle menus
/// from the asset's media selection groups, so these must come through when AVFoundation
/// streams a multi-track file from `quickavd` (over HTTP, with range requests).
@Suite(.enabled(if: FileManager.default.isExecutableFile(atPath: serverBinary.path)), .serialized)
struct MediaSelectionTests {
    /// Both audio languages and the English subtitles are offered for selection.
    @Test func offersAudioLanguagesAndSubtitles() async throws {
        let server = try await RunningServer(fixtures: ["movie_two_audio.mp4"])
        let client = APIClient(baseURL: server.url)
        let item = try #require(try await client.search("Two Languages").first)
        let asset = AVURLAsset(url: client.streamURL(item: item.id))

        let audible = try #require(try await asset.loadMediaSelectionGroup(for: .audible))
        let languages = audible.options.compactMap { $0.locale?.language.languageCode?.identifier }
        #expect(Set(languages) == ["en", "nb"], "got \(languages)")

        let legible = try #require(try await asset.loadMediaSelectionGroup(for: .legible))
        let subtitles = legible.options.filter { $0.mediaType == .text || $0.mediaType == .subtitle }
        #expect(subtitles.contains { $0.locale?.language.languageCode?.identifier == "en" }, "got \(legible.options)")

        // Choosing the Norwegian track is accepted by a player item.
        let norwegian = try #require(audible.options.first { $0.locale?.language.languageCode?.identifier == "nb" })
        ObservablePlayer.enable()
        let playerItem = AVPlayerItem(asset: asset)
        playerItem.select(norwegian, in: audible)
        #expect(playerItem.currentMediaSelection.selectedMediaOption(in: audible) == norwegian)
    }
}
