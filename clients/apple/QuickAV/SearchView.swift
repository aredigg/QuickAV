import QuickAVKit
import SwiftUI

/// Searches titles, shows, artists, albums and keywords.
struct SearchView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The search text, owned by the library so it survives switching tabs.
    @Binding var query: String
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
        #if os(iOS)
        .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Movies, shows, music")
        #else
        .searchable(text: $query, prompt: "Movies, shows, music")
        #endif
        .task(id: query) {
            // Wait for typing to pause before asking the server.
            try? await Task.sleep(for: .milliseconds(300))
            guard !Task.isCancelled else { return }
            results = query.isEmpty ? [] : ((try? await model.client?.search(query)) ?? [])
        }
    }
}
