import AVFoundation
import QuickAVKit
import SwiftUI

/// Whether all sound in the app is muted (the top-right mute button, Design.md §3.2,
/// Q-UX-13). One state for the whole app; the music player and the video player follow it.
@MainActor
@Observable
final class AppAudio {
    /// The app's one audio state.
    static let shared = AppAudio()

    /// Mutes or unmutes every player.
    var muted = false {
        didSet {
            music?.setMuted(muted)
            PlaybackController.current?.player.isMuted = muted
        }
    }

    /// The music player, once the library has made it.
    @ObservationIgnored weak var music: MusicPlayer?
}

/// The buttons at the top right of every library screen (Design.md §3.2): PIN unlock (only
/// when the server has a PIN), mute, server and profile. Icons only.
struct LibraryButtons: ViewModifier {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The app's audio state.
    @State private var audio = AppAudio.shared
    /// Whether the PIN pad is shown.
    @State private var askingPIN = false

    /// The screen with the buttons in its toolbar.
    func body(content: Content) -> some View {
        content
            .toolbar {
                ToolbarItemGroup(placement: .primaryAction) {
                    if model.info?.pinRequired == true {
                        Button(model.isUnlocked ? "Unlocked" : "Unlock", systemImage: model.isUnlocked ? "lock.open.fill" : "lock.fill") {
                            if !model.isUnlocked { askingPIN = true }
                        }
                        .accessibilityIdentifier("library.unlock")
                    }
                    Button(audio.muted ? "Unmute" : "Mute", systemImage: audio.muted ? "speaker.slash.fill" : "speaker.wave.2.fill") {
                        audio.muted.toggle()
                    }
                    .accessibilityIdentifier("library.mute")
                    NavigationLink(value: Route.servers) {
                        Label("Server", systemImage: "server.rack")
                    }
                    .accessibilityIdentifier("library.server")
                    NavigationLink(value: Route.profiles) {
                        // The profile's own emoji, like its tile (Design.md §4.2).
                        if let emoji = model.profile?.emoji {
                            // A toolbar shows a label's title unless its icon is an image.
                            Text(emoji).accessibilityLabel("Profile")
                        } else {
                            Label("Profile", systemImage: "person.crop.circle.fill")
                        }
                    }
                    .accessibilityIdentifier("library.profile")
                }
            }
            .sheet(isPresented: $askingPIN) { PinUnlockView() }
    }
}

extension View {
    /// Adds the top-right library buttons.
    func libraryButtons() -> some View {
        modifier(LibraryButtons())
    }
}

/// Asks for the server's PIN and unlocks protected media for 24 hours on this device.
struct PinUnlockView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// Closes the sheet.
    @Environment(\.dismiss) private var dismiss
    /// The digits typed.
    @State private var pin = ""
    /// Whether the last attempt failed.
    @State private var failed = false

    /// A PIN field and the unlock button.
    var body: some View {
        NavigationStack {
            Form {
                SecureField("PIN", text: $pin)
                    #if os(iOS)
                    .keyboardType(.numberPad)
                    #endif
                    .onSubmit(unlock)
                if failed {
                    Label("Try again", systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.red)
                }
            }
            .navigationTitle("PIN")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel", systemImage: "xmark") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Unlock", systemImage: "lock.open.fill", action: unlock).disabled(pin.count < 4)
                }
            }
        }
    }

    /// Tries the PIN; closes on success.
    private func unlock() {
        let entered = pin
        Task {
            do {
                try await model.unlock(pin: entered)
                dismiss()
            } catch {
                failed = true
                pin = ""
            }
        }
    }
}

/// The Current/Last tab (Design.md §5.3): while music plays, its track; while a video goes
/// on after its player closed, that video (tapped to open the player again); otherwise the
/// last item, opened in its player.
struct CurrentView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The music player.
    @Environment(MusicPlayer.self) private var music
    /// The player, opened again for the video going on.
    @State private var playing: PlayerSource?

    /// The playing track or the last item.
    var body: some View {
        if let track = music.current {
            // A first version; the music screen (Design.md §5.9) replaces it.
            VStack(spacing: 24) {
                ArtworkView(item: track.id, placeholder: "music.note")
                    .aspectRatio(1, contentMode: .fit)
                    .clipShape(RoundedRectangle(cornerRadius: 12))
                    .frame(maxWidth: 500)
                MiniPlayer()
            }
            .padding()
            .navigationTitle("Current")
        } else if let video = NowPlaying.shared.video {
            VStack(alignment: .leading, spacing: 16) {
                Button { playing = .resume(video) } label: {
                    TileFace { VideoSurface(player: video.player) }
                }
                .cardButtonStyle()
                .accessibilityLabel(video.item.title)
                .accessibilityIdentifier("current.video")
                Text(video.item.title).font(.headline)
                Spacer()
            }
            .padding()
            .navigationTitle("Current")
            #if os(macOS)
            .sheet(item: $playing) { PlayerView(source: $0).frame(minWidth: SystemPlayer.initialSize.width, minHeight: SystemPlayer.initialSize.height) }
            #else
            .fullScreenCover(item: $playing) { PlayerView(source: $0) }
            #endif
        } else if let last = model.lastItem {
            ItemDetailView(item: last, autoplay: true)
                .id(last.id)
        } else {
            ContentUnavailableView("Nothing played", systemImage: "play.circle")
        }
    }
}
