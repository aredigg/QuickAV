import QuickAVKit
import SwiftUI

/// Everything about one item: artwork, description, technical details, playability, play
/// buttons, chapters and the profile's state.
struct ItemDetailView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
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

    /// The detail page.
    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                ArtworkView(item: item.id, placeholder: item.category == "music" ? "music.note" : "film")
                    .aspectRatio(16 / 9, contentMode: .fit)
                    .frame(maxWidth: Platform.isTV ? 900 : 700)
                    .clipShape(RoundedRectangle(cornerRadius: 12))
                Text(item.title).font(.largeTitle.bold())
                Text(subtitle(of: item)).foregroundStyle(.secondary)
                actions
                if let detail {
                    playability(detail)
                    if let text = detail.metadata.longDescription ?? detail.metadata.description {
                        Text(text).frame(maxWidth: 800, alignment: .leading)
                    }
                    technical(detail)
                    if !detail.chapters.isEmpty { chapters(detail) }
                }
            }
            .padding()
        }
        .navigationTitle(item.title)
        #if os(iOS)
        // The page shows the title itself; a large navigation title would repeat it.
        .navigationBarTitleDisplayMode(.inline)
        #endif
        .task(id: model.libraryVersion) {
            detail = try? await model.client?.item(item.id, profile: model.profile?.id)
            if autoplay, !autoplayed, let detail, detail.playability?.playable != false {
                autoplayed = true
                play(from: detail.item.state?.positionSeconds ?? 0)
            }
        }
        #if os(macOS)
        .sheet(item: $playing) { request in PlayerView(request: request).frame(minWidth: SystemPlayer.initialSize.width, minHeight: SystemPlayer.initialSize.height) }
        #else
        .fullScreenCover(item: $playing) { request in PlayerView(request: request) }
        #endif
    }

    /// The profile's state, refreshed with the details.
    private var state: ItemState? { detail?.item.state ?? item.state }

    /// Play, resume, watched and favourite buttons.
    private var actions: some View {
        HStack(spacing: 16) {
            let position = state?.positionSeconds ?? 0
            if position > 0 {
                Button("Resume", systemImage: "play.fill") { play(from: position) }
                Button("Start Over", systemImage: "arrow.counterclockwise") { play(from: 0) }
            } else {
                Button("Play", systemImage: "play.fill") { play(from: 0) }
            }
            Button(state?.watched == true ? "Mark Unwatched" : "Mark Watched", systemImage: state?.watched == true ? "eye.slash" : "eye") {
                Task {
                    await model.update(item: item.id, watched: state?.watched != true)
                    detail = try? await model.client?.item(item.id, profile: model.profile?.id)
                }
            }
            Button(state?.favorite == true ? "Unfavorite" : "Favorite", systemImage: state?.favorite == true ? "heart.fill" : "heart") {
                Task {
                    await model.update(item: item.id, favorite: state?.favorite != true)
                    detail = try? await model.client?.item(item.id, profile: model.profile?.id)
                }
            }
        }
        .disabled(detail?.playability?.playable == false)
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
                item: item,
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

    /// Resolution, HDR, codecs, audio and subtitle tracks.
    private func technical(_ detail: ItemDetail) -> some View {
        Grid(alignment: .leading, horizontalSpacing: 16, verticalSpacing: 6) {
            ForEach(detail.videoTracks) { track in
                GridRow {
                    Text("Video").foregroundStyle(.secondary)
                    Text([track.width.flatMap { w in track.height.map { "\(w)×\($0)" } }, track.dynamicRange?.uppercased(), track.dolbyVisionCodec.map { _ in "Dolby Vision" }, track.frameRate.map { String(format: "%.3g fps", $0) }, track.codec].compactMap { $0 }.joined(separator: " · "))
                }
            }
            ForEach(detail.audioTracks) { track in
                GridRow {
                    Text("Audio").foregroundStyle(.secondary)
                    Text([track.language, track.title, track.channels.map { "\($0) ch" }, track.atmos == true ? "Atmos" : nil, track.codec].compactMap { $0 }.joined(separator: " · "))
                }
            }
            ForEach(detail.subtitleTracks) { track in
                GridRow {
                    Text("Subtitles").foregroundStyle(.secondary)
                    Text([track.language, track.title, track.forced == true ? "forced" : nil].compactMap { $0 }.joined(separator: " · "))
                }
            }
            GridRow {
                Text("File").foregroundStyle(.secondary)
                Text(ByteCountFormatter.string(fromByteCount: Int64(detail.size), countStyle: .file))
            }
        }
        .font(.callout)
    }

    /// The chapter list; choosing one starts playback there.
    private func chapters(_ detail: ItemDetail) -> some View {
        VStack(alignment: .leading) {
            Text("Chapters").font(.title3.bold())
            ForEach(Array(detail.chapters.enumerated()), id: \.offset) { _, chapter in
                Button {
                    play(from: chapter.startSeconds)
                } label: {
                    HStack {
                        Text(formatDuration(chapter.startSeconds) ?? "0:00").monospacedDigit().foregroundStyle(.secondary)
                        Text(chapter.title)
                    }
                }
                .buttonStyle(.borderless)
            }
        }
    }
}
