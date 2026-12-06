import QuickAVKit
import SwiftUI

/// The start page: continue watching, up next, recently added and the categories.
struct HomeView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model

    /// The rows of the start page.
    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 32) {
                ItemRow(title: "Continue Watching", items: model.continueWatching)
                ItemRow(title: "Up Next", items: model.upNext)
                ItemRow(title: "Recently Added", items: model.recent)
                if model.continueWatching.isEmpty && model.upNext.isEmpty && model.recent.isEmpty {
                    ContentUnavailableView("Nothing here yet", systemImage: "tray", description: Text("Add MP4 files to the server's media folders."))
                }
            }
            .padding()
        }
        .navigationTitle(model.profile.map { "Hi, \($0.name)" } ?? "Home")
        .refreshable { await model.refreshHome() }
        .task(id: model.libraryVersion) { await model.refreshHome() }
    }
}
