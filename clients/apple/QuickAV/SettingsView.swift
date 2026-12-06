import QuickAVKit
import SwiftUI

/// Server, profile, PIN unlock, playback preferences and duplicates.
struct SettingsView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The PIN being typed.
    @State private var pin = ""
    /// The result of the last unlock attempt.
    @State private var unlockMessage: String?
    /// Duplicate groups, when loaded.
    @State private var duplicates: [[Item]] = []

    /// The settings form.
    var body: some View {
        @Bindable var model = model
        Form {
            Section("Server") {
                LabeledContent("Name", value: model.info?.name ?? "–")
                LabeledContent("Address", value: model.server?.url.absoluteString ?? "–")
                LabeledContent("Version", value: model.info?.version ?? "–")
                Button("Change Server") { model.forgetServer() }
            }
            Section("Profile") {
                LabeledContent("Profile", value: model.profile?.name ?? "–")
                Button("Switch Profile") { model.switchProfile() }
            }
            if model.info?.pinRequired == true {
                Section("Protected media") {
                    if model.isUnlocked {
                        Label("Unlocked on this device for 24 hours", systemImage: "lock.open")
                    } else {
                        SecureField("PIN", text: $pin)
                        Button("Unlock") { unlock() }.disabled(pin.count < 4)
                    }
                    if let unlockMessage { Text(unlockMessage).foregroundStyle(.secondary) }
                }
            }
            Section("Playback") {
                Toggle("Hide what this device can't play", isOn: $model.playableOnly)
            }
            Section("Duplicates") {
                if duplicates.isEmpty {
                    Text("No duplicates").foregroundStyle(.secondary)
                }
                ForEach(duplicates.indices, id: \.self) { index in
                    ForEach(duplicates[index]) { item in
                        HStack {
                            Text(item.title)
                            Spacer()
                            Button(item.hidden == true ? "Show" : "Hide") { toggle(item) }
                        }
                    }
                }
            }
        }
        .navigationTitle("Settings")
        .task(id: model.libraryVersion) { duplicates = (try? await model.client?.duplicates()) ?? [] }
    }

    /// Tries the typed PIN.
    private func unlock() {
        let entered = pin
        Task {
            do {
                try await model.unlock(pin: entered)
                unlockMessage = nil
                pin = ""
            } catch {
                unlockMessage = error.localizedDescription
            }
        }
    }

    /// Hides or shows a duplicate.
    private func toggle(_ item: Item) {
        Task {
            try? await model.client?.setHidden(item.hidden != true, item: item.id)
            duplicates = (try? await model.client?.duplicates()) ?? []
        }
    }
}
