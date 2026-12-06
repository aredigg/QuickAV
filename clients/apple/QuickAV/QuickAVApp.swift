import QuickAVKit
import SwiftUI

/// The QuickAV app for macOS, iOS, iPadOS and tvOS.
@main
struct QuickAVApp: App {
    /// The shared app state.
    @State private var model = AppModel(clientInfo: Platform.clientInfo)

    /// The single window (scene) of the app.
    var body: some Scene {
        WindowGroup {
            RootView()
                .environment(model)
                .task { await model.start() }
        }
    }
}
