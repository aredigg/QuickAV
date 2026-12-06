import QuickAVKit
import SwiftUI

/// Lets the user pick (or create) a profile on the connected server.
struct ProfilePickerView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The name of a new profile.
    @State private var newName = ""
    /// An error from creating a profile.
    @State private var error: String?

    /// The profiles as large buttons, plus a field to add one.
    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 32) {
                    Text("Who is watching?")
                        .font(.largeTitle.bold())
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: Platform.isTV ? 240 : 140))], spacing: 24) {
                        ForEach(model.profiles) { profile in
                            Button {
                                Task { await model.choose(profile) }
                            } label: {
                                VStack {
                                    Image(systemName: "person.crop.circle.fill")
                                        .font(.system(size: Platform.isTV ? 120 : 64))
                                    Text(profile.name)
                                        .font(.headline)
                                }
                                .frame(maxWidth: .infinity)
                                .padding()
                            }
                            .buttonStyle(.borderless)
                        }
                    }
                    VStack {
                        TextField("New profile", text: $newName)
                            .platformTextFieldStyle()
                            .frame(maxWidth: 400)
                            .onSubmit(create)
                        Button("Add Profile", action: create)
                            .disabled(newName.trimmingCharacters(in: .whitespaces).isEmpty)
                        if let error {
                            Text(error).foregroundStyle(.red)
                        }
                    }
                }
                .padding()
            }
            .navigationTitle(model.info?.name ?? "")
            .toolbar {
                Button("Change Server", systemImage: "server.rack") { model.forgetServer() }
            }
        }
    }

    /// Creates the typed profile and chooses it.
    private func create() {
        let name = newName
        Task {
            do {
                try await model.createProfile(named: name)
                newName = ""
            } catch {
                self.error = error.localizedDescription
            }
        }
    }
}
