import QuickAVKit
import SwiftUI

/// The QuickAV app for macOS, iOS, iPadOS and tvOS.
@main
struct QuickAVApp: App {
    /// The shared app state.
    @State private var model = AppModel(clientInfo: Platform.clientInfo, store: Platform.serverStore)

    /// The single window (scene) of the app.
    var body: some Scene {
        WindowGroup {
            RootView()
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
    }
}
