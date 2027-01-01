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
    @ObservationIgnored weak var music: MusicPlayback?
}

/// The buttons at the top right of every library screen (Design.md §3.2): PIN unlock (only
/// when the server has a PIN), mute, server and profile. Icons only: their labels are images
/// with a spoken name, since an Apple TV toolbar shows a label's title (cut to "…").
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
                        Button {
                            if !model.isUnlocked { askingPIN = true }
                        } label: {
                            Image(systemName: model.isUnlocked ? "lock.open.fill" : "lock.fill")
                        }
                        .accessibilityLabel(model.isUnlocked ? "Unlocked" : "Unlock")
                        .accessibilityIdentifier("library.unlock")
                    }
                    Button {
                        audio.muted.toggle()
                    } label: {
                        Image(systemName: audio.muted ? "speaker.slash.fill" : "speaker.wave.2.fill")
                    }
                    .accessibilityLabel(audio.muted ? "Unmute" : "Mute")
                    .accessibilityIdentifier("library.mute")
                    NavigationLink(value: Route.servers) {
                        Image(systemName: "server.rack")
                    }
                    .accessibilityLabel("Server")
                    .accessibilityIdentifier("library.server")
                    NavigationLink(value: Route.profiles) {
                        // The profile's own emoji, like its tile (Design.md §4.2).
                        if let emoji = model.profile?.emoji {
                            Text(emoji)
                        } else {
                            Image(systemName: "person.crop.circle.fill")
                        }
                    }
                    .accessibilityLabel("Profile")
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

/// The Current/Last tab (Design.md §5.3): while music plays, its album's music screen;
/// otherwise the last item, opened in its player. On Apple TV a tab is chosen by moving the
/// focus over it, so there Last only opens the page.
struct CurrentView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The music player.
    @Environment(MusicPlayback.self) private var music
    /// The item that was the last one when the tab was chosen: only that one starts by itself.
    /// When it has played to its end, or another video is played, a different item becomes the
    /// last one; its page shows without playing.
    @State private var chosen: Int?

    /// The playing track or the last item.
    var body: some View {
        content
            .onChange(of: model.lastItem?.id) { chosen = nil }
            .onAppear { chosen = model.lastItem?.id }
    }

    /// The music screen, the last item's page, or a note that nothing was played.
    @ViewBuilder private var content: some View {
        if let track = music.current {
            // While music plays, Current is the music screen of its album (Design.md §5.9).
            MusicScreen(artist: track.albumArtist ?? track.artist ?? "", album: track.album ?? "", start: track)
                .id("\(track.albumArtist ?? track.artist ?? "")\u{1F}\(track.album ?? "")")
        } else if let last = model.lastItem {
            ItemDetailView(item: last, autoplay: !Platform.isTV && chosen == last.id)
                .id(last.id)
        } else {
            ContentUnavailableView("Nothing played", systemImage: "play.circle")
        }
    }
}
