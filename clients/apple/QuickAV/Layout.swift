import SwiftUI
#if canImport(UIKit)
import UIKit
#endif

/// The two layouts of Design.md §2: chosen by the shape of the window, not the device.
enum ScreenLayout: Equatable {
    /// Vertical: phones held upright, any window taller than it is wide.
    case a
    /// Horizontal or square: phones held sideways, iPad, Mac, Apple TV; any window as wide
    /// as it is tall or wider.
    case b

    /// The layout of a window of `size` (width ≥ height → B). Apple TV is always B.
    static func of(_ size: CGSize) -> ScreenLayout {
        if Platform.isTV { return .b }
        return size.width >= size.height ? .b : .a
    }
}

extension EnvironmentValues {
    /// The layout of the window the view is in (Design.md §2).
    @Entry var screenLayout: ScreenLayout = Platform.isTV ? .b : .a
}

extension View {
    /// Works out the layout from the window's shape and hands it to every view inside,
    /// switching when the window or the phone turns.
    func readsScreenLayout() -> some View {
        modifier(ScreenLayoutReader())
    }
}

/// Measures the window and sets ``EnvironmentValues/screenLayout``.
private struct ScreenLayoutReader: ViewModifier {
    /// The layout of the measured size; Apple TV's from the first frame (always B), so its
    /// screens are not built twice at launch.
    @State private var layout: ScreenLayout = Platform.isTV ? .b : .a

    /// The content with the layout in its environment.
    func body(content: Content) -> some View {
        content
            .environment(\.screenLayout, layout)
            .onGeometryChange(for: ScreenLayout.self) { ScreenLayout.of($0.size) } action: { layout = $0 }
    }
}

extension Platform {
    /// Whether the app runs on an iPhone (a phone held sideways gets fewer columns).
    @MainActor static var isPhone: Bool {
        #if os(iOS)
        UIDevice.current.userInterfaceIdiom == .phone
        #else
        false
        #endif
    }

    /// Columns of tiles (servers, profiles, categories) in layout B (Design.md §2.1): 2 on a
    /// phone held sideways, 3 on iPad and Mac, 4 on Apple TV. Layout A has one per row.
    @MainActor static func tileColumns(_ layout: ScreenLayout) -> Int {
        guard layout == .b else { return 1 }
        if isTV { return 4 }
        return isPhone ? 2 : 3
    }
}

/// Tiles one per row in layout A, in a grid of ``Platform/tileColumns(_:)`` in layout B.
struct TileGrid<Content: View>: View {
    /// The layout.
    @Environment(\.screenLayout) private var layout
    /// The tiles.
    @ViewBuilder var content: () -> Content

    /// The grid.
    var body: some View {
        let spacing: CGFloat = Platform.isTV ? 48 : 24
        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: spacing, alignment: .top), count: Platform.tileColumns(layout)), alignment: .leading, spacing: spacing) {
            content()
        }
    }
}

/// Two views side by side from the top, sharing the width they are given (layout B's text
/// and artwork). The widths come only from the proposed width: `containerRelativeFrame` in
/// a scroll view reads the scroll view's size instead, and turning an iPhone could then
/// make the two change each other forever, which froze the app.
struct TwoColumns: Layout {
    /// The first view's share of the width, 0 to 1 (the space between is taken from both).
    var leading: CGFloat
    /// The space between the views.
    var spacing: CGFloat

    /// The widths of the two columns in `width`.
    private func widths(in width: CGFloat) -> [CGFloat] {
        let available = max(width - spacing, 0)
        return [available * leading, available * (1 - leading)]
    }

    /// The whole width, and the height of the taller column.
    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.replacingUnspecifiedDimensions(by: CGSize(width: 600, height: 0)).width
        // An unlimited width has no shares: each view's own size then.
        guard width.isFinite else {
            let sizes = subviews.map { $0.sizeThatFits(.unspecified) }
            return CGSize(width: sizes.map(\.width).reduce(spacing, +), height: sizes.map(\.height).max() ?? 0)
        }
        let heights = zip(subviews, widths(in: width)).map { $0.sizeThatFits(ProposedViewSize(width: $1, height: nil)).height }
        return CGSize(width: width, height: heights.max() ?? 0)
    }

    /// Places the columns next to each other, at the top.
    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var x = bounds.minX
        for (subview, width) in zip(subviews, widths(in: bounds.width)) {
            subview.place(at: CGPoint(x: x, y: bounds.minY), proposal: ProposedViewSize(width: width, height: nil))
            x += width + spacing
        }
    }
}
