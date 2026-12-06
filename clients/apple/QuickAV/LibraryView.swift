import QuickAVKit
import SwiftUI

/// The library: home and one tab per category, plus search and settings.
struct LibraryView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model

    /// A sidebar on macOS and iPad, a tab bar on iPhone and Apple TV.
    var body: some View {
        TabView {
            Tab("Home", systemImage: "house") {
                Text("Home")
            }
        }
        .tabViewStyle(.sidebarAdaptable)
    }
}
