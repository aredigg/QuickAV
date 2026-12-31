import QuickAVKit
import SwiftUI

/// The detail page of every video (Design.md §5.5): the summary (``DetailSummary``, in
/// layout A or B), "can't play" with the reason, and the background image behind it.
struct ItemDetailView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The layout: a column in A, the whole width in B.
    @Environment(\.screenLayout) private var layout
    /// The music player (audio items play there).
    @Environment(MusicPlayer.self) private var music
    /// The item from the list.
    let item: Item
    /// Start playing (resuming) as soon as the details are loaded (Top Shelf play button).
    var autoplay = false
    /// Whether autoplay has happened, so returning from the player does not restart it.
    @State private var autoplayed = false
    /// The full details.
    @State private var detail: ItemDetail?
    /// The video being played, when the player is open.
    @State private var playing: PlaybackRequest?

    /// The item with the latest state.
    private var current: Item { detail?.item ?? item }

    /// Where the background image is looked up: the show's or channel's for episodes.
    private var backgroundScope: APIClient.BackgroundScope {
        switch item.category {
        case QuickAVKit.Category.shows.rawValue: .show
        case QuickAVKit.Category.channels.rawValue: .channel
        default: .item
        }
    }

    /// The detail page.
    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                DetailSummary(
                    item: current,
                    detail: detail,
                    description: detail?.metadata.longDescription ?? detail?.metadata.description,
                    play: play(from:),
                    changed: load
                )
                if let detail { playability(detail) }
            }
            .frame(maxWidth: layout == .b ? .infinity : 700, alignment: .leading)
            .padding()
            .frame(maxWidth: .infinity)
        }
        .background { PageBackground(item: item.id, scope: backgroundScope) }
        .navigationTitle(DetailText.title(item))
        #if os(iOS)
        // The page shows the title itself; a large navigation title would repeat it.
        .navigationBarTitleDisplayMode(.inline)
        #endif
        .task(id: "\(model.libraryVersion)-\(model.stateVersion)-\(autoplay)") {
            await load()
            if autoplay, !autoplayed, let detail, detail.playability?.playable != false {
                autoplayed = true
                let state = detail.item.state
                play(from: state?.watched == true ? 0 : state?.positionSeconds ?? 0)
            }
        }
        .videoPlayer($playing)
        .onChange(of: playing == nil) { _, closed in if closed { Task { await load() } } }
    }

    /// Loads the details with the profile's state.
    private func load() async {
        detail = (try? await model.client?.item(item.id, profile: model.profile?.id)) ?? detail
    }

    /// Opens the player (or the music player for audio).
    private func play(from position: Double) {
        guard let client = model.client else { return }
        if let detail, detail.videoTracks.isEmpty {
            music.play([item], from: 0, model: model)
            return
        }
        Task {
            playing = PlaybackRequest(
                item: current,
                url: client.streamURL(item: item.id),
                headers: await client.playbackHeaders(),
                start: position,
                description: detail?.metadata.longDescription ?? detail?.metadata.description
            )
        }
    }

    /// Explains why the item cannot be played, when it cannot.
    @ViewBuilder private func playability(_ detail: ItemDetail) -> some View {
        if let playability = detail.playability, !playability.playable {
            let reasons = playability.tracks.flatMap { $0.reasons ?? [] }.map(describe)
            Label {
                VStack(alignment: .leading) {
                    Text("This device can't play this file").bold()
                    ForEach(Array(Set(reasons)).sorted(), id: \.self) { Text($0).font(.callout) }
                }
            } icon: {
                Image(systemName: "nosign")
            }
            .padding()
            .background(.orange.opacity(0.15), in: RoundedRectangle(cornerRadius: 10))
        }
    }

    /// A sentence for a reason.
    private func describe(_ reason: Unplayable) -> String {
        switch reason {
        case .codec(let codec): "Unsupported format \(codec)"
        case .resolution(let width, let height): "Picture too large (\(width)×\(height))"
        case .frameRate(let fps): "Frame rate too high (\(Int(fps)) fps)"
        case .other(let text): text
        }
    }
}
