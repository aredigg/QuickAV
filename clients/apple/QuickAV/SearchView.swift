import QuickAVKit
import SwiftUI

/// Searches titles, shows, artists, albums and keywords.
struct SearchView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The search text.
    @State private var query = ""
    /// The results.
    @State private var results: [Item] = []

    /// The search field and result grid.
    var body: some View {
        ScrollView {
            if results.isEmpty && !query.isEmpty {
                ContentUnavailableView.search(text: query)
            }
            ItemGrid(items: results)
        }
        .searchable(text: $query, prompt: "Movies, shows, music")
        .task(id: query) {
            // Wait for typing to pause before asking the server.
            try? await Task.sleep(for: .milliseconds(300))
            guard !Task.isCancelled else { return }
            results = query.isEmpty ? [] : ((try? await model.client?.search(query)) ?? [])
        }
    }
}
