import QuickAVKit
import SwiftUI

/// The profile screen (Design.md §4.2): one tile per profile with its emoji, the current one
/// marked, and a last tile to create one. Swipe to delete and long press to rename on
/// iPhone and iPad; a long-press menu on Apple TV; icons beside the name on the Mac (Q-UX-23).
struct ProfilePickerView: View {
    /// The shared app state.
    @Environment(AppModel.self) private var model
    /// The layout: a list in A, a grid in B (Design.md §2.1).
    @Environment(\.screenLayout) private var layout
    /// Goes back to the library after choosing (embedded).
    @Environment(\.dismiss) private var dismiss
    /// Shown inside the library's navigation (from the top-right button) rather than on its
    /// own.
    var embedded = false
    /// The new profile's name.
    @State private var newName = ""
    /// The new profile's emoji: random until another is chosen.
    @State private var newEmoji = ProfileEmoji.random()
    /// Whether the emoji grid is open for the new profile.
    @State private var choosingEmoji = false
    /// The profile getting another emoji.
    @State private var changingEmoji: Profile?
    /// The profile being renamed.
    @State private var renaming: Profile?
    /// The name typed while renaming.
    @State private var renameText = ""
    /// An error from the server (a taken name, say).
    @State private var error: String?
    /// Whether the new profile is being created (it must be sent once).
    @State private var creating = false

    /// The tiles, in their own navigation stack with a server button unless embedded.
    var body: some View {
        if embedded {
            content
        } else {
            NavigationStack {
                content.toolbar {
                    NavigationLink {
                        ServerPickerView(embedded: true)
                    } label: {
                        Label("Server", systemImage: "server.rack")
                    }
                    .accessibilityIdentifier("profiles.server")
                }
            }
        }
    }

    /// The profile tiles, the new-profile tile and any error: a list in layout A (swipe to
    /// delete), a grid in layout B.
    private var content: some View {
        tiles
        .navigationTitle("Profiles")
        .sheet(isPresented: $choosingEmoji) { EmojiPickerView(selection: $newEmoji) }
        .sheet(item: $changingEmoji) { profile in
            EmojiPickerView(selection: Binding(get: { profile.emoji ?? "" }, set: { emoji in
                run { try await model.setEmoji(emoji, for: profile) }
            }))
        }
        .alert("Rename", isPresented: Binding(get: { renaming != nil }, set: { if !$0 { renaming = nil } })) {
            TextField("Name", text: $renameText)
            Button("Cancel", role: .cancel) {}
            Button("Rename") { rename() }
        }
    }

    /// The tiles in the layout's container.
    @ViewBuilder private var tiles: some View {
        if layout == .b {
            ScrollView {
                VStack(alignment: .leading, spacing: 24) {
                    TileGrid {
                        ForEach(model.profiles) { profile in row(profile) }
                        newProfile
                    }
                    if let error { Text(error).foregroundStyle(.red) }
                }
                .padding()
            }
        } else {
            List {
                ForEach(model.profiles) { profile in
                    row(profile)
                }
                newProfile
                if let error {
                    Text(error)
                        .foregroundStyle(.red)
                        .hiddenRowSeparator()
                }
            }
            .listStyle(.plain)
        }
    }

    /// One profile's tile, with its gestures.
    private func row(_ profile: Profile) -> some View {
        Tile(name: profile.name, icon: .emoji(profile.emoji ?? "🙂"), selected: profile.id == model.profile?.id) {
            choose(profile)
        } accessory: {
            #if os(macOS)
            HStack(spacing: 12) {
                Button("Change Emoji", systemImage: "face.smiling") { changingEmoji = profile }
                Button("Rename", systemImage: "pencil") { startRenaming(profile) }
                Button("Delete", systemImage: "trash") { delete(profile) }
            }
            .labelStyle(.iconOnly)
            .buttonStyle(.borderless)
            #endif
        }
        .contextMenu {
            Button("Change Emoji", systemImage: "face.smiling") { changingEmoji = profile }
            Button("Rename", systemImage: "pencil") { startRenaming(profile) }
            #if os(tvOS)
            Button("Delete", systemImage: "trash", role: .destructive) { delete(profile) }
            #elseif os(iOS)
            // A grid cannot be swiped: in layout B, Delete is in the long-press menu.
            if layout == .b {
                Button("Delete", systemImage: "trash", role: .destructive) { delete(profile) }
            }
            #endif
        }
        #if os(iOS)
        .swipeActions(edge: .trailing, allowsFullSwipe: true) {
            Button("Delete", systemImage: "trash", role: .destructive) { delete(profile) }
        }
        #endif
        .hiddenRowSeparator()
        .accessibilityIdentifier("profiles.tile")
    }

    /// The last tile: a random emoji (tapped to choose another) and a field for the name.
    private var newProfile: some View {
        VStack(alignment: .leading, spacing: 8) {
            Button {
                choosingEmoji = true
            } label: {
                TileFace(icon: .emoji(newEmoji))
            }
            .cardButtonStyle()
            .accessibilityLabel("Emoji \(newEmoji)")
            .accessibilityIdentifier("profiles.newEmoji")
            nameField
                .platformTextFieldStyle()
                .onSubmit(create)
                .accessibilityIdentifier("profiles.newName")
        }
        .hiddenRowSeparator()
    }

    /// The new profile's name. On Apple TV the keyboard is a screen of its own, and leaving
    /// it with Menu does not submit: leaving it in any way with a name typed creates the
    /// profile, since the field is the tile's only action there.
    private var nameField: some View {
        #if os(tvOS)
        TextField("New profile", text: $newName, onEditingChanged: { editing in
            if !editing { create() }
        })
        #else
        TextField("New profile", text: $newName)
        #endif
    }

    /// Chooses a profile; embedded, goes back to the library.
    private func choose(_ profile: Profile) {
        Task {
            await model.choose(profile)
            if embedded { dismiss() }
        }
    }

    /// Opens the rename alert with the current name.
    private func startRenaming(_ profile: Profile) {
        renameText = profile.name
        renaming = profile
    }

    /// Renames the profile being renamed to the typed name.
    private func rename() {
        guard let profile = renaming else { return }
        let name = renameText
        renaming = nil
        run { try await model.renameProfile(profile, to: name) }
    }

    /// Deletes a profile, without asking (Q-UX-23).
    private func delete(_ profile: Profile) {
        run { try await model.deleteProfile(profile) }
    }

    /// Creates the new profile with its name and emoji, and chooses it. Once: on Apple TV,
    /// Done both submits and ends editing.
    private func create() {
        let name = newName.trimmingCharacters(in: .whitespaces)
        guard !name.isEmpty, !creating else { return }
        creating = true
        let emoji = newEmoji
        run {
            defer { creating = false }
            try await model.createProfile(named: name, emoji: emoji)
            newName = ""
            newEmoji = ProfileEmoji.random()
            if embedded { dismiss() }
        }
    }

    /// Runs a change on the server, showing its error.
    private func run(_ work: @escaping @MainActor () async throws -> Void) {
        Task {
            do {
                try await work()
                error = nil
            } catch {
                self.error = error.localizedDescription
            }
        }
    }
}

/// The emoji grid for a profile (Design.md §4.2). Apps cannot open a system emoji picker on
/// iPhone, iPad or Apple TV, so every platform shows this one.
struct EmojiPickerView: View {
    /// The chosen emoji.
    @Binding var selection: String
    /// Closes the grid.
    @Environment(\.dismiss) private var dismiss

    /// The emoji, in a grid that fits the screen.
    var body: some View {
        NavigationStack {
            ScrollView {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: Platform.isTV ? 140 : 60))], spacing: Platform.isTV ? 40 : 12) {
                    ForEach(ProfileEmoji.choices, id: \.self) { emoji in
                        Button {
                            selection = emoji
                            dismiss()
                        } label: {
                            Text(emoji)
                                .font(.system(size: Platform.isTV ? 80 : 40))
                                .fixedSize()
                                .frame(maxWidth: .infinity)
                                .padding(.vertical, 4)
                                .background {
                                    if emoji == selection {
                                        RoundedRectangle(cornerRadius: 10).fill(.tint.opacity(0.25))
                                    }
                                }
                        }
                        .cardButtonStyle()
                        .accessibilityIdentifier("emoji.\(emoji)")
                    }
                }
                .padding()
            }
            .navigationTitle("Emoji")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
            }
        }
        #if os(macOS)
        .frame(minWidth: 420, minHeight: 420)
        #endif
    }
}
