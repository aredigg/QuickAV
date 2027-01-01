import MediaPlayer
import QuickAVKit
import SwiftUI

/// Where an item opens: a music track on its album's music screen, anything else on the
/// detail page.
struct ItemDestination: View {
    /// The item.
    let item: Item
    /// Start playing right away (links, Top Shelf).
    var autoplay = false

    /// The music screen or the detail page.
    var body: some View {
        if item.category == QuickAVKit.Category.music.rawValue {
            MusicScreen(artist: item.albumArtist ?? item.artist ?? "", album: item.album ?? "", start: item, autoplay: autoplay)
        } else {
            ItemDetailView(item: item, autoplay: autoplay)
        }
    }
}

/// The music screen (Design.md §5.9): the artwork, or the track list in its place; in
/// layout B the album's lines beside it (§5.9.1); the disc, the work or grouping, the track, the artist and composer, and length ·
/// genre · year; then the position, the controls and the volume. Opening an album does not
/// start it (Q-UX-41): until something from it plays, the lines show the first track (or
/// the one opened), and Play starts there.
struct MusicScreen: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The music player.
    @Environment(MusicPlayback.self) private var player
    /// The layout (Design.md §5.9.1, §5.9.2).
    @Environment(\.screenLayout) private var layout
    /// The album artist.
    let artist: String
    /// The album title.
    let album: String
    /// The track opened (a link or a search result), when not the whole album.
    var start: Item?
    /// Start playing `start` (or the first track) as soon as the tracks are loaded.
    var autoplay = false
    /// The album's tracks.
    @State private var tracks: [Item] = []
    /// Whether the track list shows in the artwork's place.
    @State private var showingList = false
    /// Whether the stream tags show.
    @State private var showingInfo = false
    /// The details of the track shown (stream tags, credits, copyright).
    @State private var detail: ItemDetail?
    /// Whether autoplay has happened.
    @State private var autoplayed = false

    /// Whether the player plays (or paused) a track of this album.
    private var playingHere: Bool {
        guard let current = player.current else { return false }
        return tracks.contains { $0.id == current.id }
    }

    /// The track the lines are about: the playing one, else the one opened, else the first.
    private var shown: Item? {
        if playingHere { return player.current }
        return tracks.first { $0.id == start?.id } ?? tracks.first ?? start
    }

    /// The screen.
    var body: some View {
        ScrollView {
            Group {
                if layout == .b {
                    // Layout B (Design.md §5.9.1): artwork (or the list) on the left; the
                    // album, the track and the controls on the right.
                    TwoColumns(leading: 0.42, spacing: Platform.isTV ? 60 : 32) {
                        // A view also while nothing is loaded, so the columns keep their places.
                        VStack(spacing: 0) { cover }
                        VStack(alignment: .leading, spacing: 16) {
                            albumLines
                            if let shown { lines(shown).padding(.top, 8) }
                            controls
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                    }
                } else {
                    VStack(alignment: .leading, spacing: 16) {
                        cover
                        if let shown { lines(shown) }
                        controls
                    }
                    .frame(maxWidth: 600, alignment: .leading)
                }
            }
            .padding()
            .frame(maxWidth: .infinity)
        }
        .background { PageBackground(item: shown?.id, scope: .album) }
        .navigationTitle(album)
        #if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
        #endif
        .sheet(isPresented: $showingInfo) { MusicInfoView(track: shown, detail: detail) }
        .task(id: model.libraryVersion) {
            let loaded = (try? await model.client?.tracks(artist: artist, album: album)) ?? []
            tracks = loaded.isEmpty ? (start.map { [$0] } ?? []) : loaded
            if autoplay, !autoplayed, !tracks.isEmpty {
                autoplayed = true
                play(from: shown)
            }
        }
        .task(id: shown?.id) {
            guard let id = shown?.id else { return }
            detail = try? await model.client?.item(id, profile: model.profile?.id)
        }
    }

    /// The artwork, or the track list in its place.
    @ViewBuilder private var cover: some View {
        if showingList {
            MusicTrackList(tracks: tracks, playing: playingHere ? player.current?.id : nil, detail: detail) { play(from: $0) }
        } else if let shown {
            ArtworkView(item: shown.id, placeholder: "music.note", size: .large)
                .aspectRatio(1, contentMode: .fit)
                .clipShape(RoundedRectangle(cornerRadius: 12))
                .accessibilityHidden(true)
        }
    }

    /// The controls.
    private var controls: some View {
        MusicControls(playingHere: playingHere, length: shown?.durationSeconds ?? 0, showingList: $showingList, showingInfo: $showingInfo) {
            play(from: shown)
        }
        .disabled(tracks.isEmpty && start == nil)
    }

    /// Lines 1–3 of Design.md §5.9.1 (layout B): the album with `Explicit` when a track is,
    /// the album artist, and the album's length · genre · year.
    @ViewBuilder private var albumLines: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(album).font(Platform.isTV ? .largeTitle.bold() : .title.bold()).lineLimit(2)
                if MusicText.albumIsExplicit(tracks) { TagChip(text: "Explicit") }
            }
            if !artist.isEmpty { Text(artist).font(.title3) }
            let facts = MusicText.albumFacts(tracks)
            if !facts.isEmpty { Text(facts).font(.subheadline).foregroundStyle(.secondary) }
        }
        .accessibilityIdentifier("music.album")
    }

    /// Lines 5–9 of Design.md §5.9.1: disc, work or grouping, the track, artist and
    /// composer, length · genre · year.
    private func lines(_ track: Item) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            if let disc = MusicText.disc(track, in: tracks) {
                Text(disc).font(.subheadline).foregroundStyle(.secondary)
            }
            if let heading = MusicText.heading(track) {
                Text(heading).font(.headline)
            }
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                if let number = track.track {
                    Text(String(number)).font(.title3).foregroundStyle(.secondary).monospacedDigit()
                }
                Text(MusicText.title(track)).font(.title3.bold()).lineLimit(2)
                if track.isExplicit { TagChip(text: "Explicit") }
            }
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("music.track")
            let people = MusicText.people(track)
            if !people.isEmpty { Text(people) }
            let facts = DetailText.facts(track)
            if !facts.isEmpty { Text(facts).font(.subheadline).foregroundStyle(.secondary) }
        }
    }

    /// Plays the album from a track (the first when `nil`).
    private func play(from track: Item?) {
        let list = tracks.isEmpty ? (start.map { [$0] } ?? []) : tracks
        let index = list.firstIndex { $0.id == track?.id } ?? 0
        player.play(list, from: index, model: model)
    }
}

/// The controls (Design.md §5.9.3): position, then previous, play or pause, stop and next,
/// then shuffle, repeat, info and the track list; the volume below.
struct MusicControls: View {
    /// The music player.
    @Environment(MusicPlayback.self) private var player
    /// Whether this screen's album is the one playing.
    let playingHere: Bool
    /// The length of the track shown (the playing one when this album plays), in seconds.
    let length: Double
    /// Whether the track list shows in the artwork's place.
    @Binding var showingList: Bool
    /// Whether the stream tags show.
    @Binding var showingInfo: Bool
    /// Starts the album (nothing of it playing yet).
    let start: () -> Void

    /// The control with the focus: Play first, on Apple TV.
    @FocusState private var focused: String?

    /// The length of the track shown: before anything plays, the remaining time is all of it.
    private var duration: Double { max(length, 0) }

    /// The controls.
    var body: some View {
        VStack(spacing: Platform.isTV ? 28 : 18) {
            position
            HStack(spacing: Platform.isTV ? 60 : 36) {
                button("Previous", "backward.fill", id: "music.previous") { player.previous() }
                    .disabled(!playingHere)
                button(playingHere && player.isPlaying ? "Pause" : "Play", playingHere && player.isPlaying ? "pause.fill" : "play.fill", id: "music.playPause", large: true) {
                    if playingHere { player.togglePlay() } else { start() }
                }
                button("Stop", "stop.fill", id: "music.stop") { player.stop() }
                    .disabled(!playingHere)
                button("Next", "forward.fill", id: "music.next") { player.next() }
                    .disabled(!playingHere)
            }
            HStack(spacing: Platform.isTV ? 60 : 36) {
                button("Shuffle", "shuffle", id: "music.shuffle") { player.setShuffle(!player.isShuffled) }
                    .foregroundStyle(player.isShuffled ? Color.accentColor : .secondary)
                    .accessibilityAddTraits(player.isShuffled ? .isSelected : [])
                    .accessibilityRemoveTraits(player.isShuffled ? [] : .isSelected)
                button("Repeat", player.repeatMode == .one ? "repeat.1" : "repeat", id: "music.repeat") { player.cycleRepeat() }
                    .foregroundStyle(player.repeatMode == .off ? .secondary : Color.accentColor)
                button("Info", "info.circle", id: "music.info") { showingInfo = true }
                button(showingList ? "Artwork" : "Track List", "list.bullet", id: "music.list") { showingList.toggle() }
                    .foregroundStyle(showingList ? Color.accentColor : .secondary)
            }
            volume
        }
        .frame(maxWidth: .infinity)
        .defaultFocus($focused, "music.playPause")
    }

    /// The position slider with the times (a bar on Apple TV, which has no slider).
    @ViewBuilder private var position: some View {
        let at = playingHere ? min(player.position, duration) : 0
        VStack(spacing: 2) {
            #if os(tvOS)
            ProgressView(value: duration > 0 ? at / duration : 0)
            #else
            Slider(value: Binding(get: { at }, set: { player.seek(to: $0) }), in: 0...max(duration, 1))
                .disabled(!playingHere || duration <= 0)
                .accessibilityIdentifier("music.position")
            #endif
            HStack {
                Text(DetailText.time(at))
                Spacer()
                Text("-" + DetailText.time(max(duration - at, 0)))
            }
            .font(.caption)
            .monospacedDigit()
            .foregroundStyle(.secondary)
        }
    }

    /// The volume: the system's slider on iPhone and iPad, the app's own on the Mac, none on
    /// Apple TV (the TV and remote handle it).
    @ViewBuilder private var volume: some View {
        #if os(iOS)
        SystemVolumeSlider()
            .frame(height: 34)
            .accessibilityIdentifier("music.volume")
        #elseif os(macOS)
        @Bindable var player = player
        HStack {
            Image(systemName: "speaker.fill").foregroundStyle(.secondary)
            Slider(value: $player.volume, in: 0...1)
                .accessibilityIdentifier("music.volume")
            Image(systemName: "speaker.wave.3.fill").foregroundStyle(.secondary)
        }
        #endif
    }

    /// An icon button with a spoken label.
    private func button(_ label: String, _ symbol: String, id: String, large: Bool = false, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Label(label, systemImage: symbol)
                .labelStyle(.iconOnly)
                .font(large ? .largeTitle : .title2)
                .frame(minWidth: 44, minHeight: 44)
        }
        .buttonStyle(.borderless)
        .focused($focused, equals: id)
        .accessibilityIdentifier(id)
    }
}

#if os(iOS)
/// The system volume slider (the same volume as the buttons, with the AirPlay route
/// button), as in the Music app.
struct SystemVolumeSlider: UIViewRepresentable {
    /// Creates the system's view.
    func makeUIView(context: Context) -> MPVolumeView {
        MPVolumeView(frame: .zero)
    }

    /// Nothing to update.
    func updateUIView(_ view: MPVolumeView, context: Context) {}
}
#endif

/// The track list (Design.md §5.9.4): headings for the disc and the work or grouping; each
/// track with its number, title (with `Explicit`) and length, the playing one marked; the
/// extra credits and the copyright at the end.
struct MusicTrackList: View {
    /// The album's tracks.
    let tracks: [Item]
    /// The ID of the playing track, when it is on this album.
    let playing: Int?
    /// The details of the track shown (credits and copyright).
    let detail: ItemDetail?
    /// Plays from a track.
    let play: (Item) -> Void

    /// The list.
    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            ForEach(Array(MusicText.sections(tracks).enumerated()), id: \.offset) { _, section in
                if let disc = section.disc {
                    Text(disc).font(.headline).padding(.top, 8)
                }
                if let heading = section.heading {
                    Text(heading).font(.subheadline.bold()).foregroundStyle(.secondary).padding(.top, 4)
                }
                ForEach(section.tracks) { track in row(track) }
            }
            if let detail { endNotes(detail) }
        }
        // A container of its own, so the children keep their identifiers.
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("music.trackList")
    }

    /// One track.
    private func row(_ track: Item) -> some View {
        Button { play(track) } label: {
            HStack(spacing: 10) {
                Group {
                    if track.id == playing {
                        Image(systemName: "speaker.wave.2.fill").foregroundStyle(Color.accentColor)
                    } else {
                        Text(track.track.map(String.init) ?? "").foregroundStyle(.secondary)
                    }
                }
                .frame(width: 28, alignment: .trailing)
                Text(MusicText.title(track)).lineLimit(1)
                if track.isExplicit { TagChip(text: "Explicit") }
                Spacer()
                if track.playable == false { Image(systemName: "nosign").foregroundStyle(.secondary) }
                Text(formatDuration(track.durationSeconds) ?? "").foregroundStyle(.secondary).monospacedDigit()
            }
            .padding(.vertical, 6)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(track.playable == false)
        .accessibilityIdentifier("music.row")
        .accessibilityAddTraits(track.id == playing ? .isSelected : [])
    }

    /// The extra credits and the copyright, when the file has them.
    @ViewBuilder private func endNotes(_ detail: ItemDetail) -> some View {
        let credits = MusicText.credits(detail.metadata.credits ?? [])
        if !credits.isEmpty || detail.metadata.copyright != nil {
            VStack(alignment: .leading, spacing: 4) {
                ForEach(credits, id: \.self) { Text($0) }
                if let copyright = detail.metadata.copyright { Text(copyright).padding(.top, 4) }
            }
            .font(.caption)
            .foregroundStyle(.secondary)
            .padding(.top, 16)
        }
    }
}

/// The stream tags of the track shown (Design.md §5.9.3), in a sheet.
struct MusicInfoView: View {
    /// Closes the sheet.
    @Environment(\.dismiss) private var dismiss
    /// The track.
    let track: Item?
    /// Its details, once loaded.
    let detail: ItemDetail?

    /// The sheet's contents.
    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    if let detail { StreamTagsView(detail: detail) }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding()
            }
            .navigationTitle(track.map(MusicText.title) ?? "")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } }
            }
        }
        #if os(macOS)
        .frame(minWidth: 420, minHeight: 240)
        #elseif os(iOS)
        .presentationDetents([.medium])
        #endif
        .accessibilityIdentifier("music.infoView")
    }
}
