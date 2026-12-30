import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI
import UIKit

/// **The songs of a playlist, a mix or the like, and the way to put them in another order.** On the Mac a row is dragged as it
/// stands; on the iPad the page's edit mode brings a grip at the end and a minus in front. While a row is held, its old place
/// stands pale, a line shows the new one and a small card follows the hand; the list runs on at its edges.
struct WideSongList<Row: View>: View {
    let rows: [SongRow]
    /// The list belongs to the listener.
    let movable: Bool
    /// The iPad's edit mode.
    let editing: Bool
    let bottomClearance: CGFloat
    /// A row is held: the page may not scroll under it by itself.
    @Binding var holds: Bool
    /// From one place to another, both counted in the finished order.
    let move: (Int, Int) -> Void
    let remove: (SongRow) -> Void
    @ViewBuilder let row: (SongRow) -> Row

    @State private var held: WideHeldRow?
    @State private var hand = WideHand()
    @State private var scroll = WideListScroll()
    /// Falls back by itself when the system takes the touch away.
    @GestureState private var touching = false

    private static var space: String { "wide-songs" }
    private static var pale: Double { 0.35 }     // token-lint: allow template: the old place
    private static var reach: CGFloat { WideMetric.desktop ? 6 : 0 }   // token-lint: allow a click is no drag; the grip lifts at once

    private var drags: Bool { movable && (WideMetric.desktop || editing) }

    var body: some View {
        LazyVStack(spacing: 0) {
            ForEach(rows, id: \.rowKey) { row in
                Group {
                    if editing { WideEditRow(row: row, grip: drag(row)) { remove(row) } } else { self.row(row).modifier(WideRowDrag(gesture: drags ? drag(row) : nil)) }
                }
                .opacity(held?.row.rowKey == row.rowKey ? Self.pale : 1)
                .accessibilityActions {
                    if movable {
                        if row.index > 0 { Button { move(Int(row.index), Int(row.index) - 1) } label: { Text("Nach oben") } }
                        if Int(row.index) < rows.count - 1 { Button { move(Int(row.index), Int(row.index) + 1) } label: { Text("Nach unten") } }
                    }
                }
            }
        }
        .scrollTargetLayout()
        // The places are counted in rows of one height.
        .dynamicTypeSize(...(movable ? DynamicTypeSize.xxLarge : .accessibility5))
        .coordinateSpace(.named(Self.space))
        .overlay(alignment: .topLeading) {
            if let held {
                if held.moves { WidePlaceLine().offset(y: CGFloat(held.gap) * WideMetric.songRow) }
                WideHeldCard(row: held.row, hand: hand)
            }
        }
        .background { if drags { WideScrollFinder(scroll: scroll) } }
        // A removed song's gap closes in one move. Only the count: a new order stands at once.
        .animation(movable ? Motion.noticeMove : nil, value: rows.count)
        .onChange(of: rows.count, initial: true) { _, count in scroll.count = count }
        .onChange(of: touching) { _, on in if !on, held != nil { end() } }
        .onDisappear { end() }
    }

    // MARK: Holding a row

    private func drag(_ row: SongRow) -> AnyGesture<DragGesture.Value> {
        AnyGesture(DragGesture(minimumDistance: Self.reach, coordinateSpace: .named(Self.space))
            .updating($touching) { _, on, _ in on = true }
            .onChanged { value in
                if held == nil { lift(row) }
                hand.at = value.location
                follow()
            }
            .onEnded { _ in drop() })
    }

    private func lift(_ row: SongRow) {
        SwiftlyDragHaptics.shared.tap(.light)
        SwiftlyDragHaptics.shared.prepareSelect()
        held = WideHeldRow(row: row, gap: Int(row.index))
        holds = true
        scroll.link?.stop()
        scroll.link = EdgeLink { edge($0) }
    }

    private func follow() {
        guard let held else { return }
        let gap = min(max(Int((hand.at.y / WideMetric.songRow).rounded()), 0), scroll.count)
        guard gap != held.gap else { return }
        SwiftlyDragHaptics.shared.select()
        self.held?.gap = gap
    }

    /// Near the edge of what is seen the list runs on, faster the nearer.
    private func edge(_ time: CFTimeInterval) {
        guard held != nil, let step = scroll.step(hand: hand.at.y, bottom: bottomClearance, time: time) else { return }
        hand.at.y += step
        follow()
    }

    private func drop() {
        guard let held else { return }
        end()
        // A list that changed meanwhile keeps its order.
        let from = Int(held.row.index)
        if held.moves, rows.indices.contains(from), rows[from].rowKey == held.row.rowKey { move(from, held.to) }
    }

    private func end() {
        scroll.link?.stop()
        scroll.link = nil
        held = nil
        if holds { holds = false }
    }
}

private struct WideHeldRow {
    let row: SongRow
    /// The gap the row would go into: 0 is above the first song.
    var gap: Int

    private var from: Int { Int(row.index) }
    var moves: Bool { gap != from && gap != from + 1 }
    /// Its place once it has left the old one.
    var to: Int { gap > from ? gap - 1 : gap }
}

/// Where the hand is in the list; only the card reads it, so a drag redraws nothing else.
@MainActor
@Observable
private final class WideHand {
    var at = CGPoint.zero
}

/// The scroll view around the list, for running on at its edges.
@MainActor
private final class WideListScroll {
    weak var list: UIView?
    var link: EdgeLink?
    var count = 0

    private static let zone: CGFloat = 40     // token-lint: allow edge zone, as the queue's
    private static let speed: CGFloat = 600   // token-lint: allow speed, as the queue's

    /// Scrolls on and says by how much; `nil` away from the edges or at the end.
    func step(hand: CGFloat, bottom: CGFloat, time: CFTimeInterval) -> CGFloat? {
        guard let list, let view = sequence(first: list.superview, next: { $0?.superview }).compactMap({ $0 as? UIScrollView }).first else { return nil }
        // In the scroll view's own points, so the Mac's scale does not matter.
        let y = list.convert(CGPoint(x: 0, y: hand), to: view).y - view.bounds.minY
        let inset = view.adjustedContentInset
        let up = max(0, min(1, 1 - (y - inset.top) / Self.zone))
        let down = max(0, min(1, 1 - (view.bounds.height - max(inset.bottom, bottom) - y) / Self.zone))
        guard up != down else { return nil }
        let low = -inset.top, high = max(view.contentSize.height + inset.bottom - view.bounds.height, low)
        let old = view.contentOffset.y
        let new = min(max(old + (down - up) * Self.speed * CGFloat(time), low), high)
        guard new != old else { return nil }
        view.contentOffset.y = new
        return new - old
    }
}

/// An unseen view as big as the list: from it the scroll view is found.
private struct WideScrollFinder: UIViewRepresentable {
    let scroll: WideListScroll

    func makeUIView(context: Context) -> UIView {
        let view = UIView()
        view.isUserInteractionEnabled = false
        scroll.list = view
        return view
    }

    func updateUIView(_ view: UIView, context: Context) { scroll.list = view }
}

/// The Mac's row is its own handle.
private struct WideRowDrag: ViewModifier {
    let gesture: AnyGesture<DragGesture.Value>?

    func body(content: Content) -> some View {
        if let gesture { content.highPriorityGesture(gesture) } else { content }
    }
}

/// The line between two rows where the held one would go.
private struct WidePlaceLine: View {
    private static let height: CGFloat = 3   // token-lint: allow template: line at the new place

    var body: some View {
        Capsule()
            .fill(Theme.accent)
            .frame(height: Self.height)
            .offset(y: -Self.height / 2)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }
}

/// The song under the hand.
private struct WideHeldCard: View {
    let row: SongRow
    let hand: WideHand

    private static let width: CGFloat = 300    // token-lint: allow template: held song
    private static let height: CGFloat = 58    // token-lint: allow template: held song
    private static let corner = SwiftlyTokens.Radius.tile
    private static let inset: CGFloat = 7      // token-lint: allow template: 44 in 58

    var body: some View {
        WideSongFace(song: WideSong(row))
            .padding(.horizontal, Self.inset)
            .frame(width: Self.width, height: Self.height)
            .swiftlyGlass(.menue, in: RoundedRectangle(cornerRadius: Self.corner, style: .continuous))
            // Beside the grip on the iPad, under the pointer on the Mac.
            .offset(x: max(WideMetric.desktop ? hand.at.x - Self.width / 2 : hand.at.x - Self.width - SwiftlyTokens.Size.controlHeight / 2, 0),
                    y: hand.at.y - Self.height / 2)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }
}

/// A song on the iPad's edit page: a minus takes it out, the grip moves it.
private struct WideEditRow: View {
    let row: SongRow
    let grip: AnyGesture<DragGesture.Value>
    let remove: () -> Void

    private static let minus: CGFloat = 22       // token-lint: allow template: minus centred at 18
    private static let lead: CGFloat = 40        // token-lint: allow template: cover at 40
    private static let handle: CGFloat = 20      // token-lint: allow template: grip

    var body: some View {
        HStack(spacing: 0) {
            Button(action: remove) {
                Image(icon: "minus.circle", size: Self.minus)
                    .font(.app(size: Self.minus))
                    .foregroundStyle(Theme.error)
                    .frame(width: Self.lead, height: SwiftlyTokens.Size.controlHeight)
                    .contentShape(Rectangle())
            }
            .buttonStyle(Theme.PressButton())
            .accessibilityLabel(Text(verbatim: row.title + ", " + String(localized: "Aus Playlist entfernen")))
            WideSongFace(song: WideSong(row))
            Image("icon.equals")
                .font(.app(size: Self.handle))
                .foregroundStyle(Theme.fontQuiet)
                .frame(width: SwiftlyTokens.Size.controlHeight, height: WideMetric.songRow)
                .contentShape(Rectangle())
                .highPriorityGesture(grip)
                .accessibilityLabel(Text("Verschieben"))
        }
        .frame(minHeight: WideMetric.songRow)
    }
}
