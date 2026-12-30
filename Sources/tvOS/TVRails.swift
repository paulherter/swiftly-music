import SwiftUI
import SwiftlyDesign

// The rows of the Apple TV pages without the app model, so Swiftly Music stands on the same ones.

// MARK: - The row section

/// Header and strip of a row, with the layout's spacing.
/// **A function, not a `View` struct**, and that is not taste. tvOS keeps a
/// row title clear on focus only if it is a `Section` header (WWDC24, "Migrate
/// your TVML app to SwiftUI"). With the `Section` inside the `body` of its own
/// struct, the stack above sees only that struct and the section property is
/// lost. A function returning `some View` passes the section through
/// unchanged.
/// Spacing, in one place:
///
///     above title      railsHeaderPadding   24
///     title to tiles   titleSpacing     36  (16 + railsPadding)
///     row to row       railsSpacing    72  (28 + 20 + 24)
///
/// Home, movie and series pages use the same function. Copying it lets the
/// pages drift apart, as already happened with `loadMore()`.
func railsSection<Header: View, ContentBody: View>(
    tuck: CGFloat = 0,
    @ViewBuilder header: () -> Header,
    @ViewBuilder content: () -> ContentBody
) -> some View {
    Section {
        content()
            .padding(.bottom, Theme.railsSpacing - Theme.railsPadding - Theme.railsHeaderPadding)
    } header: {
        header()
            .padding(.horizontal, Theme.edgePage)
            .padding(.top, Theme.railsHeaderPadding)
            .padding(.bottom, Theme.titleSpacing - Theme.railsPadding - tuck)
    }
}

/// The horizontal surface under a row header.
/// `scrollClipDisabled` is a requirement, not polish: the focused tile grows
/// by 1.08 beyond its layout size and the surface would clip it at its edge.
/// `railsPadding` absorbs the same growth vertically **inside** the row, which
/// is the only reason the vertical surface above may clip without cutting a
/// tile.
/// **`height` makes the row independent of focus.** Without it SwiftUI
/// measures the row by its content, which grows once a tile is focused
/// (`focusMagnifier` 1.08). The row was measured at different heights depending on
/// focus, and its gap to the row header changed on entering and leaving. It
/// looked like a difference **between seasons** but was one between focused
/// and not. A fixed height on the container did not help: the horizontal
/// strip is greedy there and centers its content. It belongs on the surface
/// itself. `railsPadding` still absorbs the growth so the larger tile fits
/// inside this height instead of being clipped.
func strip<ContentBody: View>(state: Binding<String?>? = nil,
                            height: CGFloat? = nil,
                            runOut: CGFloat? = nil,
                            spacing: CGFloat = Theme.tileSpacing,
                            @ViewBuilder _ content: () -> ContentBody) -> some View {
    let area = ScrollView(.horizontal) {
        // Horizontally the lazy stack stays: nobody sets focus from outside here,
        // so no assignment can go to a tile not yet created. The home page differs
        // and uses an `HStack` for exactly that reason.
        LazyHStack(alignment: .top, spacing: spacing, content: content)
            // Only so `scrollPosition` can say which tile is at the front. No
            // `scrollTargetBehavior` on purpose: nothing should snap.
            .scrollTargetLayout()
    }
    .frame(height: height)
    // **The focus margin sits outside, not in the content.**
    // As `padding` on the `LazyHStack` it was **inside** the scroll surface,
    // where it takes effect only once the surface really measures its content,
    // which happens when focus enters. On opening it was missing and the tiles
    // sat 20 pt too high; on first focus it appeared and everything shifted.
    // Measured from two screenshots: the row title stays at 683 in both, the
    // tiles at 742 and 762. The difference is exactly `railsPadding`, so it was
    // never scrolling or section behavior, though both looked likely.
    // Outside, it is part of the layout and always applies. The grown tile is
    // still not clipped, thanks to `scrollClipDisabled`.
    .padding(.vertical, Theme.railsPadding)
    // **Fade out at the left edge, do not cut.**
    // When the row is scrolled forward, the previous tile sits in the side margin
    // and would be cut off hard, label included. Painting over does not work: the
    // background is tinted, and a #0B0B0D surface would show as a patch. So a
    // mask as wide as the margin. It costs nothing when not scrolled: the first
    // tile starts at `edgePage`, exactly where the mask is fully opaque.
    // **No mask at the left**: rows run under the side margin to the screen edge, as in Apple's TV app. The hard edge
    // cut the focus shadow and the tiles scrolling past it.
    .scrollClipDisabled()
    // A page that holds itself still (`scrollDisabled` on the series page) must not freeze its rows: the modifier is
    // inherited, and later episodes would not scroll into view.
    .scrollDisabled(false)
    .scrollIndicators(.hidden)
    // **The side margin is a content margin, not padding.**
    // As `padding` on the stack it was *inside* the scroll surface, and
    // `scrollPosition(anchor: .leading)` below aligns the target tile to the
    // **surface** edge, not the margin: the 80 pt scrolled out too and the
    // episode row stuck to the screen edge. Visible only where a binding is
    // passed; the home page without `state` always looked right.
    // `contentMargins` belongs to the surface, not the content, and is counted
    // when scrolling to a target.
    .contentMargins(.leading, Theme.edgePage, for: .scrollContent)
    // **Enough room on the right for the last tile to sit at the front**
    // (`runOut`). Without it the surface ended as soon as the last tile hit the
    // right edge: in a season of ten episodes E8 could not be scrolled to the
    // first position, and `scrollPosition` stopped short.
    .contentMargins(.trailing, runOut ?? Theme.edgePage, for: .scrollContent)
    // Without this tvOS searches vertically for a tile in the same column, and
    // rows of different length let focus fall two rows deep. As a section the
    // row counts as a whole.
    .focusSection()

    // **Pre-scrolled where there is a start that is not the first.**
    // The episode row should stand where playback continues, not at E1. Focus
    // falls on the frontmost tile on entry anyway, same rule as on the home
    // page, so the scroll position decides which episode is offered.
    // **`scrollPosition`, not `ScrollViewReader`.** The reader hands its proxy to
    // an escaping closure that is not `Sendable`, which does not compile under
    // Swift 6. It would also force picking the right moment to scroll yourself:
    // `scrollTo` on a tile the lazy stack has not created does nothing. The
    // binding instead carries the request until it can be honored.
    // Only where a binding is passed: the other strips should leave scrolling to
    // the focus engine.
    return Group {
        if let state {
            area.scrollPosition(id: state, anchor: .leading)
        } else {
            area
        }
    }
}

// MARK: - Row pages

/// Start's rows are pages of one height; a scroll ends on the row page nearest to where the system wanted to go. A
/// sideways focus move proposes (almost) the same offset and so stays put; up and down land a whole row further.
struct RowPages: ScrollTargetBehavior {
    let page: CGFloat
    func updateTarget(_ target: inout ScrollTarget, context: TargetContext) {
        let end = max(0, context.contentSize.height - context.containerSize.height)
        target.rect.origin.y = min(end, max(0, (target.rect.minY / page).rounded() * page))
    }
}
