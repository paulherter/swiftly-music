import SwiftlyDesign
import SwiftUI
import SwiftlyMusicCore

private typealias Pal = SwiftlyDesignTokens.Palette

/// The queue's measures on the player's page.
enum QueueMetric {
    /// Every row stands exactly this tall: the drag finds its row from it.
    static let rowHeight: CGFloat = 58      // token-lint: allow template: queue row
    static let cover = LibraryMetric.songCover
    static let side: CGFloat = 28           // token-lint: allow template: margin of the player's page
    static let trail: CGFloat = 16          // token-lint: allow template: handle's middle 38 from the edge, in its touch width
    static let coverGap: CGFloat = 12       // token-lint: allow template: cover to title
    static let handle = SwiftlyTokens.Size.controlHeight
    static let barTop: CGFloat = 8          // token-lint: allow the bar clear of the cover
    static let barHeight = SwiftlyTokens.Size.playerGlass
    static let headBottom: CGFloat = 12     // token-lint: allow template: "Als Nächstes" to the first row
    /// The Mac's column: the rows begin under the heading's own air.
    static let columnRise: CGFloat = 15.5   // token-lint: allow template: "Als Nächstes" to the first title
    static let columnHeading: CGFloat = 14  // token-lint: allow quiet heading inside the Mac's column
    static let emptyTop: CGFloat = 168      // token-lint: allow template: pane's top to the title of the empty queue
    /// The lifted card of iPad and Mac.
    static let card = Color(red: 0x3A / 255, green: 0x3A / 255, blue: 0x3E / 255)   // token-lint: allow template: lifted row
    /// The rows run out under the bar over this stretch.
    static let edge: CGFloat = 14           // token-lint: allow soft edge under the bar, inside the heading's air
}

/// **A row that is lifted by its handle** (`from` and `to` are indices among the upcoming rows, `y` the finger's way).
struct QueueDrag: Equatable {
    var id: UInt64
    var from: Int
    var to: Int
    var y: CGFloat
}

/// **The order the finger left behind, until the core has it too**: a dropped row stands in its slot at once and the next one
/// can be lifted right away, instead of waiting for the core's answer.
enum QueueOrder {
    /// `core` in the order of `left`. Anything but the same rows (a song began, one was removed): the core's own order.
    static func shown(_ core: [QueueRow], left: [UInt64]?) -> [QueueRow] {
        guard let left, left.count == core.count else { return core }
        let byEntry = Dictionary(core.map { ($0.entry, $0) }, uniquingKeysWith: { a, _ in a })
        let rows = left.compactMap { byEntry[$0] }
        return rows.count == core.count ? rows : core
    }

    static func moved(_ entries: [UInt64], from: Int, to: Int) -> [UInt64] {
        var out = entries
        out.insert(out.remove(at: from), at: to)
        return out
    }
}

/// **"Ähnliche Musik" over the songs the player added by itself.** Off by default (`-MusicSimilarHeading 1`); without it
/// every sum here is the plain row count. The heading stands between two rows, so the way of a lifted row crosses it.
enum QueueSplit {
    static let on = UserDefaults.standard.bool(forKey: "MusicSimilarHeading")
    static let height: CGFloat = 48   // token-lint: allow heading inside the queue: its line and its air

    /// The row under the heading: the first of those at the end that nobody chose. One moved up among the chosen ones counts as chosen.
    static func index(_ byItself: [Bool]) -> Int? {
        let first = (byItself.lastIndex(of: false) ?? -1) + 1
        return first < byItself.count ? first : nil
    }

    /// From the slot of row `from` to the slot of row `to`.
    static func way(from: Int, to: Int, split: Int?, row: CGFloat) -> CGFloat {
        let plain = CGFloat(to - from) * row
        guard let split, (from < split) != (to < split) else { return plain }
        return plain + (from < split ? height : -height)
    }

    /// The slot closest to a row lifted at `from` that has travelled `y`.
    static func place(from: Int, y: CGFloat, count: Int, split: Int?, row: CGFloat) -> Int {
        let last = max(count - 1, 0)
        let near = min(max(Int((CGFloat(from) + y / row).rounded()), 0), last)
        // `near` first: exactly between two slots it wins, with the heading and without.
        return [near, max(near - 1, 0), min(near + 1, last)].min {
            abs(way(from: from, to: $0, split: split, row: row) - y) < abs(way(from: from, to: $1, split: split, row: row) - y)
        } ?? near
    }

    /// The row at `y` under the first row's top.
    static func row(at y: CGFloat, count: Int, split: Int?, row: CGFloat) -> Int {
        var y = y
        if let split, y >= CGFloat(split) * row { y = max(y - height, CGFloat(split) * row) }
        return min(max(Int((y / row).rounded(.down)), 0), count - 1)
    }
}

/// The lifted row's travel from its slot. **A reference read only by the lifted row** (`QueueLiftOffset`): a finger
/// event moves that one row and does not run the pane's body, nor any other row's.
@Observable
final class QueueLift {
    var y: CGFloat = 0
}

/// What the drag and the edge scroll share (not observed: gestures and the display link read and write it).
final class QueueScroll {
    weak var view: UIScrollView?
    /// The list's offset when the lift began, and the finger's travel and place (window space) since then.
    var startOffset: CGFloat = 0
    var translation: CGFloat = 0
    var finger: CGFloat = 0
    var count = 0
    /// The row under "Ähnliche Musik" when the lift began (`QueueSplit`).
    var split: Int?
    var link: EdgeLink?
    /// `onEnded` ran for the current lift (so a reset of the handle's gesture state is the normal end, not a cancel).
    var released = false
    /// Counts the lifts: the end of an older glide must not end a newer one.
    var lifts = 0
    /// Where the first upcoming row starts in the list's content (the header's bottom), written by the header's geometry
    /// (a plain field: a layout of the header runs no body). The one handle gesture finds its row from it.
    var firstRowTop: CGFloat = 0
}

/// A display link that calls `step` with the length of a frame while the lifted row sits near the list's edge.
final class EdgeLink: NSObject {
    private var link: CADisplayLink?
    private let step: (CFTimeInterval) -> Void

    init(_ step: @escaping (CFTimeInterval) -> Void) {
        self.step = step
        super.init()
        let link = CADisplayLink(target: self, selector: #selector(fire(_:)))
        link.add(to: .main, forMode: .common)
        self.link = link
    }

    func stop() { link?.invalidate(); link = nil }
    @objc private func fire(_ link: CADisplayLink) { step(link.targetTimestamp - link.timestamp) }
}

/// Finds the `UIScrollView` the list lives in, so the edge scroll can move it by points without any SwiftUI state.
private struct ScrollFinder: UIViewRepresentable {
    let found: (UIScrollView) -> Void

    func makeUIView(context: Context) -> UIView {
        let view = Finder()
        view.found = found
        return view
    }
    func updateUIView(_ view: UIView, context: Context) {}

    private final class Finder: UIView {
        var found: ((UIScrollView) -> Void)?
        override func didMoveToWindow() {
            super.didMoveToWindow()
            if let scroll = sequence(first: superview, next: { $0?.superview }).compactMap({ $0 as? UIScrollView }).first { found?(scroll) }
        }
    }
}

/// The lifted row follows the finger; every other row stands in its slot and reads nothing.
private struct QueueLiftOffset: ViewModifier {
    let lift: QueueLift
    let active: Bool

    func body(content: Content) -> some View {
        let y = active ? lift.y : 0
        content
            .offset(y: y)
            #if DEBUG
            .background(BlattValueProbe(name: active ? "lift.y" : "-", v: y))
            #endif
    }
}

/// **The queue on the player's page**: what comes after the running song (that one is the head row).
///
/// - A fixed bar: the heading, "Leeren" on the right. The rows scroll under it. Shuffle and repeat stand beside the transport, the
///   sleep timer in the player's menu.
/// - Tap plays that row. A handle on the right lifts a row (it follows the finger 1:1, the others make room, a tick for
///   every slot); on release it glides into its slot and the move goes to the core.
/// - A swipe to the left shows "Entfernen"; a long swipe or a tap on it removes the row, and a notice with
///   "Rückgängig" stays for five seconds (`queue.undoTitle`).
/// Played rows are not shown (the queue starts at the running song).
struct QueuePane: View {
    /// Where the pane stands: on the phone's page, in the iPad's big player, or in the Mac's column (its heading then stands
    /// beside "Leeren" and stays over an empty queue; shuffle, repeat and sleep timer are the floating player's).
    enum Form { case phone, big, column }

    let now: NowPlayingSource
    let active: Bool
    var form = Form.phone
    /// The phone: how much of the list lies behind the player's controls.
    var below: CGFloat = 0
    /// The Mac's column: what stands over the heading; it scrolls with the heading and the rows, under the column's switch.
    var head: PaneHead?
    /// `.global` counts the points of a picture drawn smaller (the Mac's window).
    @Environment(\.swiftlyGlobalScale) private var scale

    @State private var drag: QueueDrag?
    @State private var lift = QueueLift()
    @State private var scroll = QueueScroll()
    /// The upcoming rows as the finger left them, until the core's order says the same (`QueueOrder`).
    @State private var left: [UInt64]?
    /// Counts the drops, so only the last one's patience ends the order above.
    @State private var drops = 0
    /// True while a finger holds a handle. SwiftUI resets it when the drag ends OR is taken away (a call, Control
    /// Center: the DragGesture is cancelled without `onEnded`): the reset is the only end such a
    /// drag gets, so `onChange` below drops the lift then.
    @GestureState private var holding = false

    private static let rowHeight = QueueMetric.rowHeight
    /// Rows making room.
    private static let settle = SwiftlyMotion.standard
    /// The list's content: the header's bottom and the rows are measured in it.
    private static let listSpace = "queue-list"

    private struct UndoTime: Equatable { let removal: Int; let offered: Bool }
    /// The removal whose notice had its time.
    @State private var undoOver: Int?

    private struct AnimKey: Equatable { let count: Int; let dragged: UInt64? }

    private var rows: [QueueRow] { now.queue.rows }
    private var coreUpcoming: [QueueRow] { rows.filter { $0.place == .upcoming } }
    private var upcoming: [QueueRow] { QueueOrder.shown(coreUpcoming, left: left) }
    /// Index of the first upcoming row among all rows (what the core's move counts in).
    private var base: Int { rows.firstIndex { $0.place == .upcoming } ?? rows.count }

    var body: some View {
        #if DEBUG
        let _ = BlattHook.count?("queue.body")
        #endif
        let _ = SheetProbe.body("QueuePane")
        let up = upcoming
        // ONE handle gesture for the whole pane (it finds its row from where the finger lands): a gesture per row would
        // make every row's inputs new on each pane body, and every drag tick would then run every row's body.
        let handle = self.handle
        ZStack(alignment: .bottom) {
            VStack(spacing: 0) {
                if head == nil { bar(clears: !up.isEmpty).zIndex(1) }
                ZStack(alignment: .top) {
                    if up.isEmpty, form != .phone {
                        PaneLine(title: now.mirrored ? Text("Was danach kommt, zeigt das Gerät, auf dem der Song läuft.") : Text("Danach kommt nichts mehr"))
                            .transition(.opacity)
                    } else if up.isEmpty {
                        PaneStatus(title: now.mirrored ? Text("Keine Warteschlange") : Text("Danach kommt nichts mehr"),
                                   text: now.mirrored ? Text("Was danach kommt, zeigt das Gerät, auf dem der Song läuft.") : nil,
                                   above: QueueMetric.emptyTop - QueueMetric.barTop - QueueMetric.barHeight)
                            .contentShape(Rectangle())
                            .transition(.opacity)
                    }
                    list(up, handle: handle)
                        .allowsHitTesting(!up.isEmpty || head != nil)
                        .padding(.top, head != nil ? 0 : -QueueMetric.columnRise)
                }
            }
            undo.padding(.bottom, below)
        }
        // Per removal, not per queue: the next song beginning meanwhile must not start the five seconds again.
        .task(id: UndoTime(removal: now.queueRemovals, offered: now.queue.undoTitle != nil)) {
            undoOver = nil
            guard now.queue.undoTitle != nil else { return }
            try? await Task.sleep(for: .seconds(PlaylistEditModel.time(hasAction: true, spoken: PlaylistEditModel.spoken)))
            guard !Task.isCancelled else { return }
            undoOver = now.queueRemovals
            // The core forgets once the notice has faded out: a finger that still saw the button is not ignored.
            try? await Task.sleep(for: .milliseconds(400))
            if !Task.isCancelled { now.onDismissUndo() }
        }
        .dynamicTypeSize(...playerTextCap)   // fixed rows and bar
        // The notice's transition only plays inside an animation (as the other notices do).
        .animation(Motion.noticeEase, value: now.queue.undoTitle)
        .animation(Motion.noticeEase, value: undoOver)
        // A drag cancelled by the system (or whose row went away) never reaches onEnded: drop the lift when the pane goes.
        .onDisappear {
            scroll.link?.stop()
            scroll.link = nil
            // Dropped already, only its glide was still running: the move counts.
            if scroll.released, let last = drag { finish(last) } else { endDrag() }
        }
        #if DEBUG
        .onChange(of: now.debugDrag) { _, new in drag = new; lift.y = new?.y ?? 0 }
        #endif
        .onChange(of: rows) { _, _ in
            // The core has the finger's order (a move still on its way keeps it), or the queue holds other rows now.
            guard let left else { return }
            let core = coreUpcoming.map(\.entry)
            if core == left || Set(core) != Set(left) { self.left = nil }
        }
        .onChange(of: holding) { _, on in
            // The gesture state fell back without `onEnded`: the system took the touch.
            // The row would stay lifted and the edge link running: drop both.
            guard !on, drag != nil, !scroll.released else { return }
            SheetProbe.mark("queue lift cancelled")
            scroll.link?.stop()
            scroll.link = nil
            endDrag()
        }
    }

    // MARK: Parts

    /// What comes next: the heading and the rows, running out softly under the bar.
    private func list(_ up: [QueueRow], handle: AnyGesture<DragGesture.Value>) -> some View {
        let split = Self.split(up)
        return ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                Group {
                    if let head {
                        VStack(spacing: 0) {
                            head.view
                            bar(clears: !up.isEmpty).padding(.bottom, QueueMetric.edge - QueueMetric.columnRise)
                        }
                    } else { Color.clear.frame(height: QueueMetric.edge) }
                }
                    .onGeometryChange(for: CGFloat.self, of: { $0.frame(in: .named(Self.listSpace)).maxY }) { scroll.firstRowTop = $0 }
                ForEach(Array(up.enumerated()), id: \.element.entry) { i, row in
                    if i == split { similarHeading(i) }
                    QueueRowView(row: row, now: now, index: i, handle: handle, shift: shift(of: i, entry: row.entry),
                                 lifted: drag?.id == row.entry, solid: form != .phone,
                                 canMoveUp: i > 0, canMoveDown: i < up.count - 1, move: moveByOne)
                        .equatable()
                        .modifier(QueueLiftOffset(lift: lift, active: drag?.id == row.entry))
                        .zIndex(drag?.id == row.entry ? 1 : 0)
                        .transition(.opacity)
                }
            }
            .padding(.bottom, max(below, 72))   // token-lint: allow the last row clears the undo notice
            .coordinateSpace(.named(Self.listSpace))
            .animation(Theme.motionReduced || drag != nil ? nil : Self.settle, value: AnimKey(count: up.count, dragged: drag?.id))
            .background(ScrollFinder { scroll.view = $0 })
        }
        .scrollIndicators(.hidden)
        .scrollDisabled(drag != nil)
        .mask {
            VStack(spacing: 0) {
                Color.clear.frame(height: head?.clear ?? 0)
                PaneEdge(rising: true).frame(height: head.map { $0.fade - $0.clear } ?? QueueMetric.edge)
                Color.black   // token-lint: allow soft edge mask
            }
        }
    }

    private var heading: some View {
        Text("Als Nächstes (Warteschlange)")
            .growing(form == .column ? QueueMetric.columnHeading : 17, .semibold)   // token-lint: allow template: heading of the queue
            .foregroundStyle(form == .column ? PlayerInk.quiet : PlayerInk.white)
            .lineLimit(1)
            .accessibilityAddTraits(.isHeader)
    }

    private static func split(_ up: [QueueRow]) -> Int? { QueueSplit.on ? QueueSplit.index(up.map(\.byItself)) : nil }

    /// Over row `i`; makes room with the rows when a lifted one passes it.
    private func similarHeading(_ i: Int) -> some View {
        let away: CGFloat = if let drag, drag.from < i, drag.to >= i { -Self.rowHeight }
            else if let drag, drag.from >= i, drag.to < i { Self.rowHeight } else { 0 }
        return Text("Ähnliche Musik")
            .growing(17, .semibold)   // token-lint: allow template: heading of the queue
            .foregroundStyle(PlayerInk.white)
            .lineLimit(1)
            .padding(.horizontal, QueueMetric.side)
            .padding(.bottom, QueueMetric.headBottom)
            .frame(height: QueueSplit.height, alignment: .bottomLeading)
            .offset(y: away)
            .animation(Theme.motionReduced ? nil : Self.settle, value: away)
            .accessibilityAddTraits(.isHeader)
    }

    /// Shuffle, repeat and sleep timer (what is on stands on the same soft white disc as the open pane's button at the
    /// bottom), "Leeren" on the right.
    private func bar(clears: Bool) -> some View {
        HStack(spacing: 0) {
            heading
            Spacer(minLength: 0)
            if clears {
                Button {
                    SwiftlyHaptics.tap(.medium)   // everything goes at once
                    now.queueRemovals += 1
                    now.onClearUpcoming()
                } label: {
                    Text("Leeren")
                        .growing(form == .column ? QueueMetric.columnHeading : 15)   // token-lint: allow template: quiet button of the queue
                        .foregroundStyle(PlayerInk.quiet)
                        .frame(minWidth: SwiftlyTokens.Size.controlHeight, minHeight: QueueMetric.barHeight, alignment: .trailing)
                        .contentShape(Rectangle().inset(by: -SwiftlyPlayerTheme.glyphReach))
                }
                .buttonStyle(Theme.PressButton())
                .transition(.opacity)
            }
        }
        .frame(height: QueueMetric.barHeight)
        .padding(.horizontal, QueueMetric.side)
        .padding(.top, QueueMetric.barTop)
        // Behind, not a content shape: that would cut the buttons' reach at the bar's edge.
        .background { Color.clear.contentShape(Rectangle()) }
        .animation(SwiftlyMotion.animation(.select, reduceMotion: Theme.motionReduced), value: clears)
    }

    /// The notice after a removal: the title, "Rückgängig", five seconds, then it is over.
    @ViewBuilder private var undo: some View {
        if let title = now.queue.undoTitle {
            // Its time is over: only the picture fades. A view on its way out takes no tap here, so the button stays until the core forgets.
            let over = undoOver == now.queueRemovals
            // Several, or cleared: the core names only the first song, all of them come back.
            let count = Int(now.queue.undoCount)
            let text = count > 1 ? String(localized: "\(count) Songs entfernt")
                : title.isEmpty ? String(localized: "Aus der Warteschlange entfernt") : String(localized: "„\(title)“ entfernt")
            HStack(spacing: 12) {   // token-lint: allow notice gap
                Text(verbatim: text)
                    .growing(Theme.bodyStep)
                    .foregroundStyle(PlayerInk.quiet)
                    .lineLimit(1)
                    .truncationMode(.middle)   // a long title gives way, "entfernt" stays readable
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .opacity(over ? 0 : 1)
                // Both white, the notice quieter: on the ground the accent stays out.
                Button { now.onRestoreRemoved() } label: {
                    Text("Rückgängig")
                        .growing(Theme.listTitleStep)
                        .foregroundStyle(PlayerInk.white)
                        .opacity(over ? 0 : 1)
                        .frame(minHeight: SwiftlyTokens.Size.controlHeight)
                        .contentShape(Rectangle())
                }
                .buttonStyle(Theme.PressButton())
            }
            .padding(.horizontal, 16)   // token-lint: allow notice inset, as the connect notice
            .background { Capsule().fill(Theme.raised).opacity(over ? 0 : 1) }
            .overlay { Capsule().strokeBorder(Theme.margin, lineWidth: 1).opacity(over ? 0 : 1) }
            .accessibilityHidden(over)
            .padding(.horizontal, Theme.edgeSpacing)
            .padding(.bottom, 12)   // token-lint: allow notice clear of the soft bottom edge
            .transition(Motion.notice)
            .onChange(of: text, initial: true) { _, text in
                // The notice appears without focus, so VoiceOver is told.
                if active { AccessibilityNotification.Announcement(text).post() }
            }
        }
    }

    // MARK: Reorder

    /// How far a row stands from its slot while another is lifted: the ones the lifted row passes make room.
    private func shift(of i: Int, entry: UInt64) -> CGFloat {
        guard let drag, drag.id != entry else { return 0 }
        if drag.from < drag.to, i > drag.from, i <= drag.to { return -Self.rowHeight }
        if drag.from > drag.to, i >= drag.to, i < drag.from { return Self.rowHeight }
        return 0
    }

    /// VoiceOver and Switch Control: the row at `index` moves one slot (`by` -1 or +1), the same core move as the drag.
    private func moveByOne(_ index: Int, _ by: Int) {
        let b = base
        now.onMoveInQueue(b + index, b + index + by)
    }

    /// The one handle gesture of the pane. Which row was lifted is read from where the finger landed: the handle column
    /// is `highPriorityGesture` on every row's handle only, so the landing point is on a row; its index is the way from
    /// the heading's bottom in row heights (every row stands `rowHeight` tall, `playerTextCap`).
    private var handle: AnyGesture<DragGesture.Value> {
        AnyGesture(DragGesture(minimumDistance: 0, coordinateSpace: .global)
            .updating($holding) { _, state, _ in state = true }
            .onChanged { value in
                // The last row still glides into its slot: it stands there now, the next one is the finger's.
                if scroll.released, let last = drag { finish(last) }
                if drag == nil {
                    guard let (row, i, count) = rowUnderFinger(value.startLocation) else { return }
                    SwiftlyDragHaptics.shared.tap(.light)   // and keeps the engine awake for the ticks of the places
                    SwiftlyDragHaptics.shared.prepareSelect()
                    SheetProbe.mark("queue lift row=\(i)")
                    beginLift(id: row.entry, from: i, count: count)
                }
                scroll.translation = value.translation.height / scale
                scroll.finger = value.location.y
                follow()
            }
            .onEnded { value in
                if scroll.released, drag != nil { return }
                scroll.released = true
                scroll.link?.stop()
                scroll.link = nil
                guard let d = drag else { return }
                let final = QueueSplit.way(from: d.from, to: d.to, split: scroll.split, row: Self.rowHeight)
                // The row glides into its slot at the speed the finger let go with.
                let remaining = final - lift.y
                // A tap on the handle moves nothing: no animation would run, so finish right away.
                guard remaining != 0 else { finish(d); return }
                let run = scroll.lifts
                let seed = remaining == 0 ? 0 : Double(max(-25, min(25, value.velocity.height / scale / remaining)))
                withAnimation(Theme.motionReduced ? nil : .interpolatingSpring(Spring(response: SwiftlyTokens.Motion.standard.response, dampingRatio: 1), initialVelocity: seed)) {   // lint-motion: allow the release keeps the finger's speed
                    lift.y = final
                } completion: { if run == scroll.lifts, drag != nil { finish(d) } }
            })
    }

    /// The upcoming row under a point of the window, with its index among the upcoming rows and their count.
    private func rowUnderFinger(_ point: CGPoint) -> (QueueRow, Int, Int)? {
        let up = upcoming
        guard !up.isEmpty else { return nil }
        guard let view = scroll.view else { return (up[0], 0, up.count) }
        let frame = view.convert(view.bounds, to: nil)
        let inContent = (point.y - frame.minY) / scale + view.contentOffset.y
        let i = QueueSplit.row(at: inContent - scroll.firstRowTop, count: up.count, split: Self.split(up), row: Self.rowHeight)
        return (up[i], i, up.count)
    }

    private func beginLift(id: UInt64, from: Int, count: Int) {
        scroll.link?.stop()   // a lift whose end never arrived must not leave its link running
        scroll.startOffset = scroll.view?.contentOffset.y ?? 0
        scroll.count = count
        scroll.split = Self.split(upcoming)
        scroll.released = false
        scroll.lifts += 1
        lift.y = 0
        drag = QueueDrag(id: id, from: from, to: from, y: 0)
        scroll.link = EdgeLink { dt in edgeScroll(dt) }
    }

    /// The lifted row sits where the finger is: its travel is the finger's plus what the list has scrolled since.
    private func follow() {
        guard let d = drag else { return }
        let scrolled = (scroll.view?.contentOffset.y ?? 0) - scroll.startOffset
        let y = scroll.translation + scrolled
        lift.y = y
        let to = QueueSplit.place(from: d.from, y: y, count: scroll.count, split: scroll.split, row: Self.rowHeight)
        if to != d.to {
            SwiftlyDragHaptics.shared.select()
            withAnimation(Theme.motionReduced ? nil : Self.settle) { drag?.to = to }
        }
    }

    /// While the lifted row is within 40 pt of the list's top or bottom edge the list scrolls under it, faster the
    /// closer the finger gets to the edge (600 pt/s at the edge), so a long queue can be reordered across the screen.
    private func edgeScroll(_ dt: CFTimeInterval) {
        guard drag != nil, let view = scroll.view else { return }
        let frame = view.convert(view.bounds, to: nil)
        let zone: CGFloat = 40   // token-lint: allow edge zone of the reorder scroll, no token yet
        let speed: CGFloat = 600   // token-lint: allow reorder scroll speed, no token yet
        let toTop = max(0, min(1, 1 - (scroll.finger - frame.minY) / zone))
        let toBottom = max(0, min(1, 1 - (frame.maxY - below * scale - scroll.finger) / zone))
        let direction = toBottom - toTop
        guard direction != 0 else { return }
        let low = -view.adjustedContentInset.top
        let high = max(view.contentSize.height + view.adjustedContentInset.bottom - view.bounds.height, low)
        let next = min(max(view.contentOffset.y + direction * speed * CGFloat(dt), low), high)
        guard next != view.contentOffset.y else { return }
        #if DEBUG
        BlattHook.count?("edge.step")
        #endif
        view.contentOffset.y = next
        follow()
    }

    /// The row stands in its slot: tell the core, keep the finger's order until its own arrives.
    private func finish(_ d: QueueDrag) {
        // The queue may have moved on during the hold: the row's place counts from where it stands now.
        let up = upcoming
        guard let from = up.firstIndex(where: { $0.entry == d.id }) else { endDrag(); return }
        let to = min(max(d.to + from - d.from, 0), up.count - 1)
        guard from != to else { endDrag(); return }
        SheetProbe.mark("queue move from=\(from) to=\(to) id=\(d.id)")
        endDrag(leaving: QueueOrder.moved(up.map(\.entry), from: from, to: to))
        now.onMoveInQueue(base + from, base + to)
        drops += 1
        let drop = drops
        Task {
            try? await Task.sleep(for: .milliseconds(600))   // the core answered long ago; its order is the truth
            if drops == drop { left = nil }
        }
    }

    private func endDrag(leaving order: [UInt64]? = nil) {
        var plain = Transaction(animation: nil)
        plain.disablesAnimations = true
        withTransaction(plain) {
            if let order { left = order }
            drag = nil
            lift.y = 0
        }
    }
}

/// Where the handle takes a finger. SwiftUI gives a gesture the touches that land up to 15 pt beside its shape: the strip then
/// reached into the title, and a swipe that began there, where a right thumb begins it, moved nothing.
private struct HandleReach: Shape {
    private static let slop: CGFloat = 15   // token-lint: allow measured reach of a SwiftUI gesture beyond its shape

    func path(in rect: CGRect) -> Path {
        Path(CGRect(x: rect.minX + Self.slop, y: rect.minY, width: rect.width - Self.slop, height: rect.height))
    }
}

/// One row of the queue: cover, title, artist and the handle; swipe left removes (the same swipe as in the song lists,
/// `SongSwipeRow`: the row follows the finger 1:1 with a rubber band, lets go at the finger's speed and leaves with it when it
/// is removed).
/// **Equatable on its values** (`==` ignores the gesture and the move closure, which are the pane's and the same for
/// every row): a drag tick or a slot change re-runs only the rows whose `shift` or `lifted` changed, not all of them.
private struct QueueRowView: View, Equatable {
    let row: QueueRow
    let now: NowPlayingSource
    /// The row's place among the upcoming rows (`moveByOne` counts from it).
    let index: Int
    let handle: AnyGesture<DragGesture.Value>
    let shift: CGFloat
    let lifted: Bool
    /// The lifted row is a plain card on iPad and Mac.
    var solid = false
    /// The same core move as the drag, one slot up (-1) or down (+1), for VoiceOver and Switch Control.
    let canMoveUp: Bool
    let canMoveDown: Bool
    let move: (Int, Int) -> Void

    nonisolated static func == (a: QueueRowView, b: QueueRowView) -> Bool {
        a.row == b.row && a.now === b.now && a.index == b.index && a.shift == b.shift && a.lifted == b.lifted && a.solid == b.solid
            && a.canMoveUp == b.canMoveUp && a.canMoveDown == b.canMoveDown
    }

    var body: some View {
        #if DEBUG
        let _ = BlattHook.count?("queue.row")
        #endif
        let _ = SheetProbe.body("QueueRow")
        let settle = Theme.motionReduced ? nil : SwiftlyMotion.standard
        // The handle's strip at the row's end is the handle's own: a tap there plays nothing (as the "…" in the song lists).
        SongSwipeRow(leading: nil, trailing: removal, endZone: QueueMetric.handle + QueueMetric.trail, onTap: { now.onPlayFromQueue(row.entry) }) {
            content
        }
        #if SWIFTLY_MUSIC_WIDE
        .modifier(QueueRowLink(artists: row.artists))
        #endif
        .frame(height: QueueMetric.rowHeight)
        // Blurs what it passes and so keeps the colour of the ground, whatever cover it came from.
        .background {
            if lifted, solid {
                QueueMetric.card
                    .clipShape(RoundedRectangle(cornerRadius: SwiftlyCorner.control, style: .continuous))
                    .padding(.horizontal, QueueMetric.side - 10)   // token-lint: allow template: card 10 wider than the row on each side
                    .transition(.opacity)
            } else if lifted {
                RoundedRectangle(cornerRadius: SwiftlyTokens.Radius.tile, style: .continuous)
                    .fill(.regularMaterial)
                    .padding(.horizontal, QueueMetric.side / 2)
                    .transition(.opacity)
            }
        }
        .scaleEffect(lifted && !solid && !Theme.motionReduced ? 1.02 : 1)
        .offset(y: shift)
        .animation(settle, value: shift)
        .animation(settle, value: lifted)
        .accessibilityElement(children: .combine)
        .accessibilityActions {
            if canMoveUp { Button("Nach oben") { move(index, -1) } }
            if canMoveDown { Button("Nach unten") { move(index, 1) } }
        }
    }

    private var removal: SwipeAct {
        SwipeAct(symbol: "minus.circle", label: "Entfernen", color: Color(token: Pal.stateError), destructive: true, leaves: true) {
            now.queueRemovals += 1
            now.onRemoveFromQueue(row.entry)
        }
    }

    private var content: some View {
        HStack(spacing: QueueMetric.coverGap) {
            CoverImage(urls: row.cover, tintKey: nil, side: QueueMetric.cover)
                .clipShape(RoundedRectangle(cornerRadius: SwiftlyTokens.Radius.thumb, style: .continuous))
            VStack(alignment: .leading, spacing: 2) {   // token-lint: allow template: title to artist
                Text(verbatim: row.title)
                    .growing(15, .semibold)   // token-lint: allow template: title of a queue row
                    .foregroundStyle(PlayerInk.white)
                if let artist = row.artist {
                    Text(verbatim: artist)
                        .growing(13)   // token-lint: allow template: artist of a queue row
                        .foregroundStyle(PlayerInk.white.opacity(0.7))   // token-lint: allow template: artist of a queue row
                        #if SWIFTLY_MUSIC_WIDE
                        .swiftlyWord(.line)
                        #endif
                }
            }
            .lineLimit(1)
            .frame(maxWidth: .infinity, alignment: .leading)
            Image("icon.equals")
                .font(.app(size: 20))   // token-lint: allow template: handle
                .foregroundStyle(PlayerInk.white.opacity(0.6))   // token-lint: allow template: handle
                .frame(width: QueueMetric.handle, height: QueueMetric.rowHeight)
                .contentShape(HandleReach())
                .highPriorityGesture(handle)
                .accessibilityHidden(true)
        }
        .padding(.leading, QueueMetric.side)
        .padding(.trailing, QueueMetric.trail)
        .frame(height: QueueMetric.rowHeight)
    }
}

#if SWIFTLY_MUSIC_WIDE
/// The artist of a queue row is a way of its own under the pointer (Mac).
private struct QueueRowLink: ViewModifier {
    let artists: [ArtistRef]
    @State private var hovers = false
    @Environment(\.musicPush) private var push

    func body(content: Content) -> some View {
        content
            .modifier(WideLinks(on: hovers, ways: SongActions(artists: artists, openArtist: { push(.artist(id: $0)) }).wordWays(line: nil, album: nil)))
            .modifier(WideHover(on: $hovers))
    }
}
#endif

/// The queue's first covers load while the player is open, before the queue pane is built: the pane then shows its rows
/// with their pictures in the first frame instead of grey squares that fill in 0.3 s later (Hauptchat 07.12., M4). A
/// modifier of its own, so a queue change re-runs only this, not the sheet.
struct QueueCoverWarmer: ViewModifier {
    let now: NowPlayingSource
    @Environment(\.displayScale) private var displayScale

    /// About two screens of rows; the rest loads as it scrolls in.
    private static let ahead = 16

    func body(content: Content) -> some View {
        let urls = now.queue.rows.lazy.filter { $0.place == .upcoming }.prefix(Self.ahead)
            .compactMap { $0.cover?.tier(pixels: QueueMetric.cover * displayScale) }
        // The next song's large cover too: the player then fades from picture to picture, never over an empty square.
        let next = now.queue.rows.first { $0.place == .upcoming }?.cover
        content
        .onChange(of: next.flatMap { $0.px1000 ?? $0.px600 ?? $0.px300 }.flatMap(URL.init(string:)), initial: true) { _, large in
            guard let large, ImageCache.shared.cachedCGImage(large) == nil else { return }
            Task { _ = await ImageCache.shared.loadCGImage(large) }
        }
        .onChange(of: Array(urls), initial: true) { _, urls in
            for url in urls where ImageCache.shared.image(url) == nil {
                // The size `Picture` decodes a cover of this side at, so the row finds this very image in memory.
                Task { _ = await ImageCache.shared.load(url, border: Int(QueueMetric.cover * 3.2)) }
            }
        }
    }
}
