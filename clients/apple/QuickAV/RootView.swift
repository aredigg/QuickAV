import QuickAVKit
import SwiftUI

/// Chooses the screen for the current phase: server choice, profile choice, or the library.
struct RootView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model

    /// The screen for the current phase.
    var body: some View {
        switch model.phase {
        case .choosingServer, .failed:
            ServerPickerView()
        case .connecting:
            ProgressView("Connecting…")
        case .choosingProfile:
            ProfilePickerView()
        case .ready:
            LibraryView()
        }
    }
}
