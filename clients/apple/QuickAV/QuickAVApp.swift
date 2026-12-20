import QuickAVKit
import SwiftUI

/// The QuickAV app for macOS, iOS, iPadOS and tvOS.
@main
struct QuickAVApp: App {
    /// The shared app state.
    @State private var model = AppModel(clientInfo: Platform.clientInfo, store: Platform.serverStore)
    /// Foreground, inactive or background.
    @Environment(\.scenePhase) private var scenePhase
    /// Whether the app has been in the background since it was last active.
    @State private var wasInBackground = false
    #if os(macOS)
    /// Saves playback before quitting.
    @NSApplicationDelegateAdaptor private var delegate: AppDelegate
    #endif

    /// The single window (scene) of the app.
    var body: some Scene {
        WindowGroup {
            RootView()
                .readsScreenLayout()
                .environment(model)
                // `quickav://item/<id>` links from the tvOS Top Shelf.
                .onOpenURL { model.open($0) }
                .task {
                    // `-QuickAVServer <address> [-QuickAVProfile <name>]` (UI tests, screenshots).
                    if let address = UserDefaults.standard.string(forKey: "QuickAVServer") {
                        await model.startAutomatically(address: address, profileName: UserDefaults.standard.string(forKey: "QuickAVProfile"))
                    } else {
                        await model.start()
                    }
                }
        }
        // In the background (or asleep) the event connection is dropped; coming back, the
        // app catches up with what changed meanwhile.
        .onChange(of: scenePhase) { old, phase in
            NowPlaying.shared.scenePhaseChanged(from: old, to: phase)
            switch phase {
            case .background:
                wasInBackground = true
                model.suspend()
            case .active where wasInBackground:
                wasInBackground = false
                Task { await model.resume() }
            default:
                break
            }
        }
    }
}

#if os(macOS)
import AppKit

/// Delays quitting until the playing video's position is saved (at most two seconds);
/// macOS does not report the background phase before it terminates an app.
final class AppDelegate: NSObject, NSApplicationDelegate {
    /// Saves playback first when a video is playing.
    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        guard let playback = MainActor.assumeIsolated({ PlaybackController.current }) else { return .terminateNow }
        Task { @MainActor in
            await playback.finalSave()
            sender.reply(toApplicationShouldTerminate: true)
        }
        return .terminateLater
    }
}
#endif
