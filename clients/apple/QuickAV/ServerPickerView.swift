import QuickAVKit
import SwiftUI

/// The server screen (Design.md §4.1): the servers found on the network now, one tile each,
/// with the current one marked. Servers are found only by discovery (Q-UX-4).
struct ServerPickerView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// Goes back without changing (embedded, Q-UX-22).
    @Environment(\.dismiss) private var dismiss
    /// Shown inside a navigation stack (from the top-right button or the profile screen)
    /// rather than on its own.
    var embedded = false

    /// The tiles, in their own navigation stack unless embedded.
    var body: some View {
        if embedded {
            content
        } else {
            NavigationStack { content }
        }
    }

    /// The tiles, a connection error, or a searching indicator.
    private var content: some View {
        ScrollView {
            VStack(spacing: 24) {
                if case .failed(let message) = model.phase {
                    Label(message, systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.red)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                if model.discovery.servers.isEmpty {
                    searching
                }
                // One per row in layout A, a grid in layout B (Design.md §2.1).
                TileGrid {
                    ForEach(model.discovery.servers) { server in
                        Tile(name: server.name, icon: .symbol("server.rack"), selected: server.id == model.server?.id) {
                            choose(server)
                        }
                        .accessibilityIdentifier("servers.tile")
                    }
                }
            }
            .padding()
        }
        .navigationTitle("Servers")
        .onAppear { model.discovery.start() }
        .onDisappear {
            if embedded, model.phase == .ready { model.discovery.stop() }
        }
    }

    /// While nothing is found: the server symbol and an activity indicator, no sentence.
    private var searching: some View {
        VStack(spacing: 20) {
            Image(systemName: "server.rack")
                .font(.system(size: Platform.isTV ? 120 : 64))
                .foregroundStyle(.secondary)
            ProgressView()
        }
        .frame(maxWidth: .infinity)
        .padding(.top, 80)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Looking for servers")
        .accessibilityIdentifier("servers.searching")
    }

    /// Connects to a server; the one in use just goes back.
    private func choose(_ server: DiscoveredServer) {
        if embedded, server.id == model.server?.id, model.phase == .ready {
            dismiss()
        } else {
            Task { await model.connect(to: server) }
        }
    }
}
