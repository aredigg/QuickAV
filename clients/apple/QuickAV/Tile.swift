import SwiftUI

/// What a tile shows in the middle of its rectangle.
enum TileIcon: Equatable {
    /// An SF Symbol, by name.
    case symbol(String)
    /// An emoji (profiles).
    case emoji(String)
}

/// The common building block for servers, profiles and categories (Design.md §3.1): a big
/// icon centered on a 16:9 rounded rectangle, with the name below it, left-aligned, on one
/// line. Nothing else: no addresses, versions or counts.
///
/// The whole tile is one button. `accessory` sits at the right of the name, outside the
/// button, for the Mac's rename and delete icons (Q-UX-23).
struct Tile<Accessory: View>: View {
    /// The name below the rectangle.
    let name: String
    /// The icon on the rectangle.
    let icon: TileIcon
    /// Whether this is the current one (the server or profile in use).
    var selected = false
    /// What choosing the tile does.
    let action: () -> Void
    /// Controls at the right of the name.
    @ViewBuilder var accessory: () -> Accessory

    /// The rectangle and name as a button, with the accessory beside the name.
    var body: some View {
        ZStack(alignment: .bottomTrailing) {
            Button(action: action) {
                VStack(alignment: .leading, spacing: 8) {
                    TileFace(icon: icon, selected: selected)
                    Text(name)
                        .font(.headline)
                        .fontWeight(selected ? .bold : .regular)
                        .lineLimit(1)
                        .truncationMode(.tail)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .contentShape(Rectangle())
            }
            .cardButtonStyle()
            .accessibilityLabel(name)
            .accessibilityAddTraits(selected ? .isSelected : [])
            accessory()
        }
    }
}

extension Tile where Accessory == EmptyView {
    /// A tile with nothing beside its name.
    init(name: String, icon: TileIcon, selected: Bool = false, action: @escaping () -> Void) {
        self.init(name: name, icon: icon, selected: selected, action: action, accessory: { EmptyView() })
    }
}

/// A tile's 16:9 rectangle with its icon, sized to the rectangle (also used alone for the
/// new profile's emoji).
struct TileFace: View {
    /// The icon in the middle.
    let icon: TileIcon
    /// Whether the tile is the current one: outlined in the accent colour.
    var selected = false

    /// The rounded rectangle and its icon.
    var body: some View {
        let shape = RoundedRectangle(cornerRadius: Platform.isTV ? 24 : 18, style: .continuous)
        shape
            .fill(.fill.tertiary)
            .aspectRatio(16 / 9, contentMode: .fit)
            .overlay {
                GeometryReader { geometry in
                    iconView(height: geometry.size.height)
                        .frame(width: geometry.size.width, height: geometry.size.height)
                }
            }
            .overlay {
                if selected { shape.strokeBorder(.tint, lineWidth: 3) }
            }
    }

    /// The symbol or emoji, scaled to the rectangle's height.
    @ViewBuilder
    private func iconView(height: CGFloat) -> some View {
        switch icon {
        case .symbol(let name):
            Image(systemName: name)
                .font(.system(size: height * 0.38))
                .foregroundStyle(.secondary)
        case .emoji(let emoji):
            // Emoji fonts draw below their nominal size; a fixed line keeps them unclipped.
            Text(emoji)
                .font(.system(size: height * 0.45))
                .fixedSize()
        }
    }
}
