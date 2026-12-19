import QuickAVKit
import SwiftUI

/// Lists the servers found on the network and lets the user type an address.
struct ServerPickerView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The address typed by the user.
    @State private var address = ""
    /// Shown inside the library's navigation (from the top-right button) rather than on its
    /// own.
    var embedded = false

    /// The server list, manual entry and any connection error.
    var body: some View {
        if embedded {
            form
        } else {
            NavigationStack { form }
        }
    }

    /// The list of servers.
    private var form: some View {
        Form {
            if case .failed(let message) = model.phase {
                Section {
                    Label(message, systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.red)
                }
            }
            Section("On this network") {
                if model.discovery.servers.isEmpty {
                    HStack(spacing: 12) {
                        ProgressView()
                        Text("Looking for QuickAV servers…")
                            .foregroundStyle(.secondary)
                    }
                }
                ForEach(model.discovery.servers) { server in
                    Button {
                        Task { await model.connect(to: server) }
                    } label: {
                        HStack {
                            Label(server.name, systemImage: "server.rack")
                            Spacer()
                            if server.id == model.server?.id { Image(systemName: "checkmark") }
                        }
                    }
                }
            }
            Section("Address") {
                TextField("192.168.1.10 or nas.local", text: $address)
                    .autocorrectionDisabled()
                    .onSubmit(connect)
                Button("Connect", action: connect)
                    .disabled(address.trimmingCharacters(in: .whitespaces).isEmpty)
            }
        }
        .navigationTitle("Servers")
        .onAppear { model.discovery.start() }
    }

    /// Connects to the typed address.
    private func connect() {
        Task { await model.connect(address: address) }
    }
}
