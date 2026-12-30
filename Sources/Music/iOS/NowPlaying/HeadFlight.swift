import SwiftlyDesign
import SwiftUI

// Title, artist, heart and "…" fly with the cover between their place under the big cover and their place beside the small
// one. Everything is placed from the same `head` the cover is placed from (`SheetCoverFlight`), so it runs on the cover's
// spring, frame by frame, and a tap in the middle turns it round with the speed it has.
//
// **Every line is ONE drawing.** It is laid out once, for the large size, and only scaled on the way: the same letters, the
// same weight and the same "…" at both places. Two drawings that faded into each other showed every letter twice.

/// This frame's `head` as the parts of the head see it, or a fixed place (landscape; Reduce Motion, where the two places
/// cross-fade and nothing travels).
struct HeadPosition {
    let sheet: SheetState
    var fixed: CGFloat?

    @MainActor var now: CGFloat { fixed ?? sheet.head }
}

/// A part's way: its left edge and its middle, under the big cover and beside the small one.
struct HeadWay: Equatable {
    let large: CGPoint
    let small: CGPoint
    /// Its size beside the small cover, as a share of the size under the big one.
    var shrink: CGFloat = 1

    func place(_ head: CGFloat) -> CGPoint {
        CGPoint(x: SheetMix.value(large.x, small.x, head), y: SheetMix.value(large.y, small.y, head))
    }

    func scale(_ head: CGFloat) -> CGFloat { SheetMix.value(1, shrink, head) }

    /// The size the letters are drawn at: at rest beside the small cover their own, so they are sharp there; on the way the large
    /// one, scaled by the display.
    func drawn(_ head: CGFloat) -> CGFloat { head >= 1 ? shrink : 1 }

    /// The width a line is laid out with, so the same letters fit at both places.
    static func layoutWidth(large: CGFloat, small: CGFloat, shrink: CGFloat) -> CGFloat {
        max(min(large, small / shrink), 1)
    }
}

/// Moves a part of the head along its way (transform only). `height` is the part's own at the large place.
struct HeadTravel: ViewModifier {
    let head: HeadPosition
    let way: HeadWay
    let height: CGFloat

    func body(content: Content) -> some View {
        let h = head.now
        let place = way.place(h), drawn = way.drawn(h)
        content
            .scaleEffect(way.scale(h) / drawn, anchor: .leading)
            .offset(x: place.x, y: place.y - height * drawn / 2)
    }
}

/// How a line of the head is set.
struct HeadType: Equatable {
    let size: CGFloat
    let weight: Font.Weight
    let height: CGFloat
    /// The width it is laid out with (`HeadWay.layoutWidth`).
    let width: CGFloat
}

/// One line of the head: laid out for the large place, drawn at `HeadWay.drawn`.
struct HeadLine: View {
    let text: String
    let type: HeadType
    let color: Color
    let head: HeadPosition
    let way: HeadWay

    var body: some View {
        let drawn = way.drawn(head.now)
        Text(verbatim: text)
            .growing(type.size, type.weight)
            .foregroundStyle(color)
            .lineLimit(1)
            .textRenderer(HeadGlyphs(scale: drawn))
            .frame(width: type.width, height: type.height, alignment: .leading)
            // What takes the touches and what VoiceOver outlines is as large as the letters are seen.
            .frame(width: type.width * drawn, height: type.height * drawn, alignment: .leading)
    }
}

/// Draws a laid-out line smaller about its left middle: other than a smaller font it keeps every letter where it was.
nonisolated private struct HeadGlyphs: TextRenderer {
    let scale: CGFloat

    func draw(layout: Text.Layout, in context: inout GraphicsContext) {
        let bounds = layout.map(\.typographicBounds.rect).reduce(CGRect.null) { $0.union($1) }
        guard !bounds.isNull else { return }
        context.translateBy(x: bounds.minX, y: bounds.midY)
        context.scaleBy(x: scale, y: scale)
        context.translateBy(x: -bounds.minX, y: -bounds.midY)
        for line in layout { context.draw(line) }
    }
}

/// **What is seen of the pane under the head**: from below the flying cover and its lines down to the seek bar. The head
/// uncovers the rows as it rises and covers them again on the way back, so they never stand on the cover or in the title.
struct PaneMask: View {
    let sheet: SheetState
    /// The lower edge of the head at both places, counted from the pane's top; `nil` where the head stays (landscape).
    let below: (large: CGFloat, small: CGFloat)?
    /// The seen height of the pane.
    let visible: CGFloat
    /// How high the soft lower edge is; none where the lyrics end over their credit.
    var bottom = PaneEdge.bottom
    /// The phone: the pane runs out above the seek bar; full-screen lyrics go on to the lower edge of the screen.
    var run: PaneRun?

    /// Where the pane begins to show at this place of the head.
    static func start(_ head: CGFloat, below: (large: CGFloat, small: CGFloat)) -> CGFloat {
        max(SheetMix.value(below.large, below.small, head), 0)
    }

    var body: some View {
        let start = Theme.motionReduced ? 0 : below.map { Self.start(sheet.head, below: $0) } ?? 0
        let edge = min(start, PaneEdge.top)
        let clear = run?.clear ?? visible - bottom
        VStack(spacing: 0) {
            Color.clear.frame(height: start)
            PaneEdge(rising: true).frame(height: edge)
            Color.black   // token-lint: allow soft edge mask
                .frame(height: max(clear - start - edge, 0))
            if let run {
                PaneRunOut(run: run).frame(height: run.height - run.clear)
            } else {
                PaneEdge(rising: false).frame(height: bottom)
            }
            Spacer(minLength: 0)
        }
    }
}

/// **The way of the phone's pane above the controls**, counted from the pane's top: full down to `clear`, gone where the seek bar
/// begins. Nothing of it shows behind the buttons or under the glass of the switch.
struct PaneRun: Equatable {
    let seek: CGFloat
    let height: CGFloat
    /// Full-screen lyrics: no controls, only the soft edge over the home indicator.
    let full: Bool

    static let soft: CGFloat = 76            // token-lint: allow template: runs out from 76 above the seek bar
    static let fullBottom: CGFloat = 24      // token-lint: allow full-screen lyrics bottom gap
    var clear: CGFloat { max(seek - Self.soft, 0) }
}

private struct PaneRunOut: View {
    let run: PaneRun

    var body: some View {
        ZStack(alignment: .top) {
            LinearGradient(stops: veil, startPoint: .top, endPoint: .bottom).opacity(run.full ? 0 : 1)
            VStack(spacing: 0) {
                Color.black   // token-lint: allow soft edge mask
                PaneEdge(rising: false).frame(height: PaneEdge.bottom)
                Color.clear.frame(height: PaneRun.fullBottom)
            }
            .opacity(run.full ? 1 : 0)
        }
    }

    private var veil: [Gradient.Stop] {
        let whole = max(run.height - run.clear, 1), soft = run.seek - run.clear
        let steps = 8
        return (0 ... steps).map { i -> Gradient.Stop in
            let t = Double(i) / Double(steps)
            return .init(color: .black.opacity(PaneEdge.opacity(at: 1 - t)), location: t * soft / whole)   // token-lint: allow soft edge mask
        }
    }
}
