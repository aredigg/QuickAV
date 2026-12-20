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
/// button, for the Mac's profile icons (Q-UX-23).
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
                TileLabel(name: name, selected: selected) { TileIconView(icon: icon) }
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

/// A tile's rectangle with the name below it, for use as a button's or link's label.
struct TileLabel<Face: View>: View {
    /// The name below the rectangle.
    let name: String
    /// Whether this is the current one: outlined, with the name in bold.
    var selected = false
    /// What fills the rectangle.
    @ViewBuilder var face: () -> Face

    /// The rectangle and the name.
    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            TileFace(selected: selected, content: face)
            Text(name)
                .font(.headline)
                .fontWeight(selected ? .bold : .regular)
                .lineLimit(1)
                .truncationMode(.tail)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .contentShape(Rectangle())
    }
}

extension TileLabel where Face == TileIconView {
    /// A label with an icon on the rectangle.
    init(name: String, icon: TileIcon, selected: Bool = false) {
        self.init(name: name, selected: selected) { TileIconView(icon: icon) }
    }
}

/// A tile's 16:9 rounded rectangle, filled with `content` (an icon, artwork, a frame or a
/// playing video), clipped to its corners.
struct TileFace<Content: View>: View {
    /// Whether the tile is the current one: outlined in the accent colour.
    var selected = false
    /// What fills the rectangle.
    @ViewBuilder var content: () -> Content

    /// The rounded rectangle and its content.
    var body: some View {
        let shape = RoundedRectangle(cornerRadius: Platform.isTV ? 24 : 18, style: .continuous)
        shape
            .fill(.fill.tertiary)
            .aspectRatio(16 / 9, contentMode: .fit)
            .overlay { content() }
            .clipShape(shape)
            .overlay {
                if selected { shape.strokeBorder(.tint, lineWidth: 3) }
            }
    }
}

extension TileFace where Content == TileIconView {
    /// A rectangle with an icon (also used alone for the new profile's emoji).
    init(icon: TileIcon, selected: Bool = false) {
        self.init(selected: selected) { TileIconView(icon: icon) }
    }
}

/// A symbol or emoji scaled to the rectangle it sits on.
struct TileIconView: View {
    /// The icon.
    let icon: TileIcon

    /// The icon, sized from the space it is given.
    var body: some View {
        GeometryReader { geometry in
            let height = geometry.size.height
            Group {
                switch icon {
                case .symbol(let name):
                    Image(systemName: name)
                        .font(.system(size: height * 0.38))
                        .foregroundStyle(.secondary)
                case .emoji(let emoji):
                    // Emoji fonts draw below their nominal size; a fixed size keeps them
                    // unclipped.
                    Text(emoji)
                        .font(.system(size: height * 0.45))
                        .fixedSize()
                }
            }
            .frame(width: geometry.size.width, height: height)
        }
    }
}

/// Home's Current/Last tile in layout B (Design.md §2.1): a wide band across the top with
/// the playback, frame or artwork, and the name over its lower-left corner.
struct BandLabel<Face: View>: View {
    /// The name over the corner.
    let name: String
    /// What fills the band.
    @ViewBuilder var face: () -> Face

    /// The band.
    var body: some View {
        let shape = RoundedRectangle(cornerRadius: Platform.isTV ? 24 : 18, style: .continuous)
        shape
            .fill(.fill.tertiary)
            .aspectRatio(Platform.isTV ? 3 : 2.4, contentMode: .fit)
            .overlay { face() }
            .overlay(alignment: .bottomLeading) {
                Text(name)
                    .font(Platform.isTV ? .title2.bold() : .title3.bold())
                    .foregroundStyle(.white)
                    .shadow(color: .black.opacity(0.6), radius: 6)
                    .padding(Platform.isTV ? 28 : 16)
            }
            .clipShape(shape)
            .contentShape(shape)
    }
}

/// Home's first tile in either layout: a tile in A, a band in B.
struct HomeTileLabel<Face: View>: View {
    /// The layout.
    @Environment(\.screenLayout) private var layout
    /// The name.
    let name: String
    /// What fills the rectangle.
    @ViewBuilder var face: () -> Face

    /// The tile or the band.
    var body: some View {
        if layout == .b {
            BandLabel(name: name, face: face)
        } else {
            TileLabel(name: name, face: face)
        }
    }
}
