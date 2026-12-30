import SwiftUI
import SwiftlyDesign
import UIKit

/// One action behind a swipe: the glyph and word that show when the row is pulled aside.
struct SwipeAct {
    let symbol: String
    let label: LocalizedStringKey
    var color: Color = Theme.accent
    /// A destructive action gets the stronger tap.
    var destructive = false
    /// The row slides out of the screen with the finger's speed when this fires (a removal), and `run` follows once it
    /// has left. Without it the row springs shut after `run`, as the song lists do.
    var leaves = false
    let run: () -> Void
}

enum SwipeSide: Hashable { case leading, trailing }

/// **A song row with swipe actions on both sides**, built without a scroll view of its own, so it is as cheap as a plain
/// row and works in a `LazyVStack`. (The first build made every row a horizontal `ScrollView`; such an area always starts
/// at offset 0 = the pulled-open row and needs an imperative start offset from UIKit, which a lazily built row never
/// got: rows 2+ stood blank.) Here the content is moved by `offset` and nothing has a start position to be put on.
///
/// The drag is a UIKit pan (`RowPan`) that begins only for a mostly horizontal move that does not start at the left
/// screen edge, so the list keeps its vertical scrolling and the page keeps its back swipe. While the finger is down the
/// content follows 1:1; past the action width it stretches with growing resistance. On release the landing point is
/// projected from the velocity and the row springs (seeded with that velocity) to shut or fully open. A pull past
/// `threshold` arms the action (a tick), a pull back disarms it (a tick again), releasing fires it and the row springs shut. One row is open at a
/// time and a touch anywhere else closes it (`SwipeOpen`). Reduce Motion swaps the spring for a short ease-out.
///
/// Swipe right shows `leading` (Als Nächstes), swipe left shows `trailing` (Entfernen, in a playlist). A tap on the
/// content is the row's own action; on an open row a tap on the shown button fires it, a tap on the content only closes
/// the row (the pan reads the tap with its place, the SwiftUI button under it never got one). VoiceOver gets both
/// actions as custom actions.
struct SongSwipeRow<Content: View>: View {
    var leading: SwipeAct?
    var trailing: SwipeAct?
    /// DEBUG proof only: pulls the row open to this side (nil in the app).
    var proofOpen: SwipeSide?
    /// The width at the row's end that belongs to its own button (the song's "…"): a tap there is that button's, never
    /// the row's (the "…" started the song).
    var endZone: CGFloat = 0
    let onTap: () -> Void
    @ViewBuilder var content: () -> Content

    /// Where the content stands: positive to the right (shows `leading`), negative to the left (shows `trailing`).
    @State private var x: CGFloat = 0
    /// Where the row rests when nobody touches it: 0, `width` or `-width`.
    @State private var rest: CGFloat = 0
    /// `x` before the finger came, as the pull is measured from it.
    @State private var origin: CGFloat = 0
    @State private var armed: SwipeSide?
    @State private var probe = SwipeProbe()
    @State private var id = UUID()
    /// The finger is down on the row and has not moved off into a scroll or a swipe: the row shows its press wash.
    @State private var press = PressBox()
    /// The row's way out after a removal was let go; a finger that comes back in time stops it.
    @State private var leaving = SwipeLeave()
    /// This touch caught the row on its way out: it follows the finger from where it was caught, without the rubber band.
    @State private var caught = false
    /// This touch came after the action had run: the row is not the finger's any more.
    @State private var ignored = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private let width: CGFloat = 96
    /// From here the pull commits by itself, without hitting the button.
    private let threshold: CGFloat = 168
    /// An armed action lets go this much further back, so a finger resting on the line does not tick back and forth.
    private let slack: CGFloat = 12   // token-lint: allow gesture hysteresis
    /// How far the content may stretch past the action width (the asymptote of the rubber band).
    private let stretch: CGFloat = 120

    private func act(_ side: SwipeSide) -> SwipeAct? { side == .leading ? leading : trailing }

    /// The rubber band: 1:1 up to the action width, then growing resistance. A side without an action gives a short band.
    private func band(_ raw: CGFloat) -> CGFloat {
        let side: SwipeSide = raw >= 0 ? .leading : .trailing
        let limit: CGFloat = act(side) == nil ? 0 : width
        let reach: CGFloat = act(side) == nil ? 36 : stretch
        let pull = abs(raw)
        let shown = pull <= limit ? pull : limit + reach * (1 - 1 / ((pull - limit) / reach + 1))
        return raw >= 0 ? shown : -shown
    }

    private func place(_ value: CGFloat) {
        var transaction = Transaction()
        transaction.disablesAnimations = true
        withTransaction(transaction) { x = value }
    }

    /// The spring of a released row, at the finger's speed. It never runs past its target: a closing row that did showed a
    /// sliver of the other side's colour. Critically damped, and the relative speed stays under the spring's own
    /// (2 pi / response), above which even a critically damped spring overshoots.
    private func release(to target: CGFloat, velocity: CGFloat, _ token: MotionToken) -> Animation {
        guard !reduceMotion else { return SwiftlyMotion.reducedFade }
        let distance = target - x
        let most = 2 * Double.pi / token.response * 0.95   // token-lint: allow just under the overshoot limit
        let seed = abs(distance) < 0.5 ? 0 : max(-most, min(most, Double(velocity / distance)))
        // lint-motion: allow the release keeps the finger's speed
        return .interpolatingSpring(Spring(response: token.response, dampingRatio: 1), initialVelocity: seed)
    }

    private func settle(to target: CGFloat, velocity: CGFloat = 0) {
        let animation = velocity == 0 ? SwiftlyMotion.animation(.emphasizedLand, reduceMotion: reduceMotion)
            : release(to: target, velocity: velocity, SwiftlyMotion.token(for: .emphasized))
        withAnimation(animation) { x = target }
        rest = target
        if target == 0 {
            SwipeOpen.shared.closed(id)
        } else {
            SwipeOpen.shared.opened(id) { [self] in settle(to: 0) }
        }
    }

    /// A removal: the row carries on out of the screen at the speed it was let go with, then the action runs.
    private func leave(_ side: SwipeSide, _ act: SwipeAct, velocity: CGFloat) {
        let target: CGFloat = side == .trailing ? -600 : 600   // token-lint: allow a row leaves the screen
        withAnimation(release(to: target, velocity: velocity, SwiftlyMotion.token(for: .emphasizedLand))) { x = target }
        rest = target
        armed = nil
        SwipeOpen.shared.closed(id)
        // Still here after the action (it did not remove the row): come back.
        leaving.start(after: .milliseconds(reduceMotion ? 0 : 160), run: act.run) { settle(to: 0) }
    }

    private func fire(_ side: SwipeSide, tick: Bool, velocity: CGFloat = 0) {
        guard let act = act(side), !leaving.isOn else { return }   // on its way out: it has fired already
        #if DEBUG
        SwipeLog.add("fire \(side) tick=\(tick) x=\(Int(x))")
        #endif
        if tick { SwiftlyDragHaptics.shared.tap(act.destructive ? .medium : .light) }
        if act.leaves { leave(side, act, velocity: velocity); return }
        act.run()
        armed = nil
        settle(to: 0, velocity: velocity)
    }

    private func began() {
        #if DEBUG
        SwipeLog.add("began rest=\(Int(rest)) x=\(Int(probe.x))")
        #endif
        let wasLeaving = leaving.isOn
        caught = leaving.stop()
        ignored = wasLeaving && !caught
        guard !ignored else { return }
        if caught { rest = 0 }
        SwipeOpen.shared.close(except: id)
        // Grab the row where it is on screen, also in the middle of a spring.
        let live = caught ? probe.x : max(-width, min(width, probe.x))
        place(live)
        origin = live
        armed = nil
        // Wake the engine now, so the tick at the commit point is not late.
        SwiftlyDragHaptics.shared.prepare(.light)
        if leading?.destructive == true || trailing?.destructive == true { SwiftlyDragHaptics.shared.prepare(.medium) }
    }

    private func changed(_ translation: CGFloat) {
        guard !ignored else { return }
        let raw = origin + translation
        place(caught ? raw : band(raw))
        let now: SwipeSide? = raw > threshold - (armed == .leading ? slack : 0) && leading != nil ? .leading
            : raw < -threshold + (armed == .trailing ? slack : 0) && trailing != nil ? .trailing : nil
        if now != armed {
            armed = now
            #if DEBUG
            SwipeLog.add("armed \(String(describing: now)) raw=\(Int(raw))")
            #endif
            // Once over the line, once back: the finger feels whether letting go now does something.
            SwiftlyDragHaptics.shared.tap(now.flatMap(act)?.destructive == true ? .medium : .light)
        }
    }

    private func ended(_ translation: CGFloat, velocity: CGFloat) {
        guard !ignored else { return }
        let raw = origin + translation
        if let armed { fire(armed, tick: false, velocity: velocity); return }
        // A row grabbed open only closes or stays: the flick that closes it never reaches the other side. Within the slack it
        // counts as closed (the last points of a closing spring).
        let opensLeading = leading != nil && origin >= -slack
        let opensTrailing = trailing != nil && origin <= slack
        // A hard flick that is past the action width commits as well.
        if velocity > 1400, raw > width * 0.9, opensLeading { fire(.leading, tick: true, velocity: velocity); return }
        if velocity < -1400, raw < -width * 0.9, opensTrailing { fire(.trailing, tick: true, velocity: velocity); return }
        // Otherwise the nearest resting place to where the flick would land, among the sides it may open.
        let landing = x + velocity * 0.3
        var spots: [CGFloat] = [0]
        if opensLeading { spots.append(width) }
        if opensTrailing { spots.append(-width) }
        let target = spots.min { abs($0 - landing) < abs($1 - landing) } ?? 0
        settle(to: target, velocity: velocity)
    }

    /// A lift that never moved, at `x` of the row's `rowWidth` (nil: VoiceOver's activate, the content).
    private func tap(at x: CGFloat?, rowWidth: CGFloat) {
        #if DEBUG
        SwipeLog.add("row tap rest=\(Int(rest)) x=\(x.map { Int($0) } ?? -1)")
        #endif
        if leaving.isOn {
            return   // on its way out: a tap neither fires again nor plays
        } else if rest > 0 {
            // Open to the right: the leading button stands in the first `width` points.
            if let x, x < width { fire(.leading, tick: true) } else { settle(to: 0) }
        } else if rest < 0 {
            if let x, x > rowWidth - width { fire(.trailing, tick: true) } else { settle(to: 0) }
        } else if SwipeOpen.shared.isOpen {
            // Another row is open: this tap only closes it (a tap beside an open row played the tapped song).
            SwipeOpen.shared.closeAny()
        } else {
            #if DEBUG
            SwipeLog.add("row play")
            #endif
            onTap()
        }
    }

    private func cancelled() {
        guard !ignored else { return }
        armed = nil
        settle(to: rest)
    }

    var body: some View {
        // A row without actions has nothing to swipe: no UIKit pan, a plain button (the list scrolls untouched).
        if leading == nil && trailing == nil && proofOpen == nil {
            Button {
                SwipeOpen.shared.closeAny()
                onTap()
            } label: {
                content().frame(maxWidth: .infinity).contentShape(Rectangle())
            }
            .buttonStyle(SwiftlyWashPressStyle(.dim))
        } else {
            swipeBody
        }
    }

    @ViewBuilder private var swipeBody: some View {
        #if DEBUG
        let _ = BlattHook.count?("swipe.row")
        #endif
        SwipeLayer(
            x: x, probe: probe, tag: id.uuidString, leading: leading, trailing: trailing, width: width, armed: armed,
            content: {
                // Not a `Button`: SwiftUI holds a child button's tap behind the row's UIKit pan, so a quick tap never
                // reached it. The pan reads the tap itself (a lift that never moved), the button traits stay for VoiceOver.
                content()
                    .frame(maxWidth: .infinity)
                    .contentShape(Rectangle())
                    .background { PressWash(box: press) }
                    .accessibilityElement(children: .combine)
                    .accessibilityAddTraits(.isButton)
                    .accessibilityAction { tap(at: nil, rowWidth: 0) }
            },
            fire: { fire($0, tick: true) }
        )
        .gesture(RowPan(
            allowsRight: leading != nil || rest != 0, allowsLeft: trailing != nil || rest != 0,
            began: began, changed: changed, ended: ended, cancelled: cancelled,
            // The "…" is only where it is while the row is shut; open, the row's end is the action button.
            endZone: rest == 0 ? endZone : 0, isOpenRow: rest != 0,
            pressed: { down in
                guard press.down != down else { return }
                press.down = down
                #if DEBUG
                SwipeLog.add(String(format: "wash \(down ? "on" : "off") %.3f", CACurrentMediaTime()))
                #endif
            }, tapped: tap
        ))
        .background {
            // Only an open row tracks where it is, so the touch-away check knows its place.
            if rest != 0 {
                Color.clear.onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { SwipeOpen.shared.frame = $0 }
            }
        }
        .onDisappear { SwipeOpen.shared.closed(id) }
        #if DEBUG
        .onAppear { applyProof() }
        .onChange(of: proofOpen) { applyProof() }
        #endif
        .modifier(SwipeVoiceOver(leading: leading, trailing: trailing))
    }

    #if DEBUG
    private func applyProof() {
        switch proofOpen {
        case .leading: settle(to: width)
        case .trailing: settle(to: -width)
        case nil: if rest != 0 { settle(to: 0) }
        }
    }
    #endif
}

/// Whether the finger is down on a row. Only `PressWash` reads it, so a touch redraws the wash and not the row.
@Observable
private final class PressBox {
    var down = false
}

/// The row's press wash, in its own view so the row's body does not depend on `down`.
private struct PressWash: View {
    let box: PressBox

    var body: some View {
        RoundedRectangle(cornerRadius: SwiftlyCorner.control, style: .continuous)
            .fill(Theme.font.opacity(box.down ? 0.06 : 0))   // token-lint: allow press wash
            .padding(.horizontal, Theme.edgeSpacing - SwiftlyTokens.Spacing.sm)
            .animation(Theme.pressCurve(box.down), value: box.down)
    }
}

/// The row's picture at a given content position. An `Animatable` view, so a spring on `x` redraws only this layer
/// each frame; the content closure is built once.
private struct SwipeLayer<Content: View>: View, Animatable {
    var x: CGFloat
    let probe: SwipeProbe
    /// Names the row in the DEBUG meter.
    let tag: String
    let leading: SwipeAct?
    let trailing: SwipeAct?
    let width: CGFloat
    let armed: SwipeSide?
    @ViewBuilder let content: () -> Content
    let fire: (SwipeSide) -> Void

    /// SwiftUI reads this on its render thread, so it must not be main-actor bound (it traps there).
    nonisolated var animatableData: CGFloat {
        get { x }
        set { x = newValue }
    }

    var body: some View {
        let _ = { probe.x = x }()
        content()
            // Opaque only while pulled, so the action colour does not show through.
            .background(abs(x) > 0.5 ? Theme.reason : .clear)
            .offset(x: x)
            // Behind the row's own frame (a background takes no room, so the row keeps the content's height).
            .background { actions }
            .clipped()
            #if DEBUG
            .background(BlattValueProbe(name: "swipe.x.\(tag)", v: x))
            #endif
    }

    @ViewBuilder
    private var actions: some View {
        if x > 0.5, let leading {
            leading.color
                .overlay(alignment: .leading) { field(leading, .leading).offset(x: x - width) }
        } else if x < -0.5, let trailing {
            trailing.color
                .overlay(alignment: .trailing) { field(trailing, .trailing).offset(x: x + width) }
        }
    }

    private func field(_ act: SwipeAct, _ side: SwipeSide) -> some View {
        Button { fire(side) } label: {
            VStack(spacing: 4) {   // token-lint: allow glyph to word, as the Player's SwipeRow
                Image(icon: act.symbol, size: 17)
                    .font(Theme.glyphRow)
                Text(act.label).growing(Theme.captionDefaultStep)
            }
            .foregroundStyle(Theme.reason)
            .scaleEffect(armed == side && !Theme.motionReduced ? 1.12 : 1)
            .animation(Theme.motionReduced ? nil : SwiftlyMotion.select, value: armed == side)
            .frame(width: width)
            .frame(maxHeight: .infinity)
        }
        .buttonStyle(Theme.PressButton())
        .accessibilityHidden(true)
    }
}

/// Where the content stands right now, also in the middle of a spring: the layer writes it each frame, a new grab reads it.
private final class SwipeProbe {
    var x: CGFloat = 0
}

/// **A row's way out after a removal**: a moment later the action runs, and if the row is still there after that it comes
/// back. Until the action has run, a finger that grabs the row calls the removal off (`stop`).
@MainActor
final class SwipeLeave {
    private var task: Task<Void, Never>?
    private var ran = false
    /// From letting go until the row is gone or has come back.
    private(set) var isOn = false

    func start(after delay: Duration, answer: Duration = .milliseconds(600), run: @escaping () -> Void, back: @escaping () -> Void) {
        guard !isOn else { return }
        isOn = true
        ran = false
        task = Task { @MainActor in
            try? await Task.sleep(for: delay)
            guard !Task.isCancelled else { return }
            ran = true
            run()
            // The list answers a moment later.
            try? await Task.sleep(for: answer)
            isOn = false
            back()
        }
    }

    /// The finger is back on the row. `true`: in time, the action will not run.
    func stop() -> Bool {
        guard isOn, !ran else { return false }
        task?.cancel()
        isOn = false
        return true
    }
}

private struct SwipeVoiceOver: ViewModifier {
    let leading: SwipeAct?
    let trailing: SwipeAct?

    func body(content: Content) -> some View {
        content
            .accessibilityActions {
                if let leading { Button(action: leading.run) { Text(leading.label) } }
                if let trailing { Button(action: trailing.run) { Text(trailing.label) } }
            }
    }
}

/// **One open row at a time.** The open row registers here; opening another one or touching anywhere outside the open row
/// closes it. The touch-away check is a recognizer on the window: a touch outside the open row closes it, and **if it
/// stays a tap it is swallowed**, so the thing under the finger (another row, a tile, the mini
/// player) gets no tap from it (the tap that closed a row also played the song it landed on). A touch that
/// moves on (a scroll, a swipe on another row) is left to the list and the rows; a touch on the open row itself is left
/// alone from the start.
@MainActor
final class SwipeOpen {
    static let shared = SwipeOpen()

    /// The open row's place in the window (kept up to date by that row only).
    var frame: CGRect = .zero
    private var openID: UUID?
    /// Whether any row stands open right now.
    var isOpen: Bool { openID != nil }
    /// A touch that began beside an open row and closed it is still down: it belongs to the closing, to nothing else.
    private(set) var closingTouch = false
    private var close: (() -> Void)?
    private var watcher: TouchAway?

    func opened(_ id: UUID, close: @escaping () -> Void) {
        if let openID, openID != id { self.close?() }
        openID = id
        self.close = close
        let windows = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.flatMap(\.windows)
        guard watcher == nil, let window = windows.first(where: \.isKeyWindow) ?? windows.first else { return }
        let watcher = TouchAway { [weak self] point in
            guard let self, !self.frame.contains(point) else { return false }
            #if DEBUG
            SwipeLog.add("touch-away close at \(Int(point.x)),\(Int(point.y)) frame=\(self.frame)")
            #endif
            self.closingTouch = true
            self.closeAny()
            return true
        } done: { [weak self] in self?.closingEnded() }
        window.addGestureRecognizer(watcher)
        self.watcher = watcher
    }

    func closed(_ id: UUID) {
        guard openID == id else { return }
        openID = nil
        close = nil
        // The watcher stays until its touch has ended, so a closing tap is still swallowed.
        if let watcher, !closingTouch {
            watcher.view?.removeGestureRecognizer(watcher)
            self.watcher = nil
        }
    }

    /// The closing touch has ended: a watcher that only waited for this goes.
    private func closingEnded() {
        closingTouch = false
        if openID == nil, let watcher {
            watcher.view?.removeGestureRecognizer(watcher)
            self.watcher = nil
        }
    }

    func close(except id: UUID) {
        if let openID, openID != id { close?() }
    }

    func closeAny() { close?() }
}

/// The window's watcher while a row is open. `touched` says whether the touch lies outside the open row (and closes it);
/// then the recognizer waits: a lift without movement recognizes, and with `cancelsTouchesInView` the touch is cancelled
/// in every view under it, so no button, tile or row acts on it. A move of more than the slop fails it, and the list or a
/// row takes the touch as always. A touch on the open row fails at once. `done` runs when the touch is over, however.
private final class TouchAway: UIGestureRecognizer {
    private let touched: (CGPoint) -> Bool
    private let done: () -> Void
    private var start: CGPoint = .zero

    init(_ touched: @escaping (CGPoint) -> Bool, done: @escaping () -> Void) {
        self.touched = touched
        self.done = done
        super.init(target: nil, action: nil)
        cancelsTouchesInView = true
        delaysTouchesBegan = false
        delaysTouchesEnded = false
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
        guard let touch = touches.first, touched(touch.location(in: nil)) else { state = .failed; return }
        start = touch.location(in: nil)
    }
    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent) {
        guard state == .possible, let point = touches.first?.location(in: nil) else { return }
        if max(abs(point.x - start.x), abs(point.y - start.y)) > 10 { state = .failed }
    }
    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent) {
        state = state == .possible ? .ended : .failed
    }
    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent) {
        state = .cancelled
    }
    override func reset() {
        super.reset()
        done()
    }
}

/// The row's horizontal drag, a UIKit pan so it can decline: it begins only when the move is more sideways than up or
/// down, and not when it starts at the left screen edge (that is the page's back swipe). Declining leaves the touch to
/// the list's own vertical scrolling and to the navigation controller.
private struct RowPan: UIGestureRecognizerRepresentable {
    let allowsRight: Bool
    let allowsLeft: Bool
    let began: () -> Void
    let changed: (CGFloat) -> Void
    let ended: (CGFloat, CGFloat) -> Void
    let cancelled: () -> Void
    /// The row's end that is its own button's: no wash, no tap there.
    let endZone: CGFloat
    /// This row is the open one: a touch on it is its own, not the closing of another row.
    let isOpenRow: Bool
    /// The finger went down on the row (`true`) or left it, scrolled away or lifted (`false`).
    let pressed: (Bool) -> Void
    /// A lift that never moved: the row's tap, with the finger's x in the row and the row's width.
    let tapped: (CGFloat, CGFloat) -> Void

    func makeUIGestureRecognizer(context: Context) -> Sideways {
        let pan = Sideways()
        pan.maximumNumberOfTouches = 1
        return pan
    }

    func updateUIGestureRecognizer(_ recognizer: Sideways, context: Context) {
        recognizer.allowsRight = allowsRight
        recognizer.allowsLeft = allowsLeft
        recognizer.endZone = endZone
        recognizer.isOpenRow = isOpenRow
        recognizer.pressed = pressed
        recognizer.tapped = tapped
    }

    func handleUIGestureRecognizerAction(_ recognizer: Sideways, context: Context) {
        let view = recognizer.view
        let move = recognizer.translation(in: view).x
        switch recognizer.state {
        case .began: began(); changed(move)
        case .changed: changed(move)
        case .ended: ended(move, recognizer.velocity(in: view).x)
        case .cancelled, .failed: cancelled()
        default: break
        }
    }

    /// A pan that fails by itself as soon as the first move shows it is not for the row (decided before UIKit's own slop,
    /// so the list's scroll recognizer is never held up by it).
    final class Sideways: UIPanGestureRecognizer {
        var allowsRight = true
        var allowsLeft = true
        var endZone: CGFloat = 0
        var isOpenRow = false
        var pressed: (Bool) -> Void = { _ in }
        var tapped: (CGFloat, CGFloat) -> Void = { _, _ in }
        private var start: CGPoint = .zero
        /// Where the finger went down in the row, for the tap.
        private var startX: CGFloat = 0
        /// Still a tap: the finger has not moved beyond the slop and no scroll or swipe took the touch.
        private var tapping = false
        private var washTimer: DispatchWorkItem?
        private var washShown = false
        /// A finger that has moved this far is on its way: the wash goes, long before the direction is decided.
        private static let washSlop: CGFloat = 3
        /// How long a resting finger waits for the wash. The system's lists wait as long: a scroll that starts a little slowly
        /// marks no row. A quick tap shows it on the way out instead.
        private static let washDelay = 0.15
        /// The distance at which the move's direction is decided, just under the 10 pt where UIKit's pan begins.
        private static let axisSlop: CGFloat = 9.5

        override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
            start = touches.first?.location(in: nil) ?? .zero
            startX = view.flatMap { touches.first?.location(in: $0).x } ?? 0
            // On the row's own button the touch is that button's: the swipe still works, the tap and the wash do not.
            // The tap that closes another row is not a tap either (whichever of the two recognizers sees the touch first). A touch that stops a moving list is the list's (
            // stopping a fast scroll started a song).
            let closesRow = !isOpenRow && (SwipeOpen.shared.isOpen || SwipeOpen.shared.closingTouch)
            if let view, let x = touches.first?.location(in: view).x,
               x > view.bounds.width - endZone || closesRow || SwipeTouch.listMoves(above: view) {
                #if DEBUG
                if SwipeTouch.listMoves(above: view) { SwipeLog.add("touch stops the list") }
                if closesRow { SwipeLog.add("touch closes another row") }
                #endif
                tapping = false
                super.touchesBegan(touches, with: event)
                return
            }
            tapping = true
            washTimer?.cancel()
            let work = DispatchWorkItem { [weak self] in
                guard let self, self.tapping else { return }
                self.washShown = true
                self.pressed(true)
            }
            washTimer = work
            DispatchQueue.main.asyncAfter(deadline: .now() + Self.washDelay, execute: work)
            super.touchesBegan(touches, with: event)
        }

        override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent) {
            if state == .possible, let point = touches.first?.location(in: nil) {
                let dx = point.x - start.x
                let dy = point.y - start.y
                if hypot(dx, dy) >= Self.washSlop { endWash() }
                // Before UIKit's own slop: its pan begins at a distance of exactly 10 pt, so "more than 10" let a vertical pull
                // that landed on 10.0 begin as a swipe, and the page stood still under the finger.
                if hypot(dx, dy) >= Self.axisSlop {
                    // Mostly vertical: the list scrolls. A right move from the left screen edge: the page goes back.
                    let blocked = abs(dy) * 1.7 >= abs(dx) || (dx > 0 && (!allowsRight || start.x <= 24)) || (dx < 0 && !allowsLeft)
                    endPress()
                    if blocked { state = .failed; return }
                }
            }
            super.touchesMoved(touches, with: event)
        }

        override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent) {
            let tap = tapping && state == .possible
            let rowWidth = view?.bounds.width ?? 0
            let quick = tap && washTimer != nil && !washShown
            endPress()
            if quick {
                pressed(true)
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { [pressed] in pressed(false) }
            }
            super.touchesEnded(touches, with: event)
            if tap { tapped(startX, rowWidth) }
        }


        override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent) {
            endPress()
            super.touchesCancelled(touches, with: event)
        }

        override func reset() {
            endPress()
            super.reset()
        }

        /// The list took the finger. From here on this recognizer hears no further move, so the wash would stand under the
        /// finger until it lifts.
        override func canBePrevented(by other: UIGestureRecognizer) -> Bool {
            let prevented = super.canBePrevented(by: other)
            if prevented, other is UIPanGestureRecognizer { endPress() }
            return prevented
        }

        private func endPress() {
            endWash()
            tapping = false
        }

        private func endWash() {
            washTimer?.cancel()
            washTimer = nil
            if washShown { washShown = false; pressed(false) }
        }
    }
}

/// What a row's touch must know about its surroundings (shared with the gate test `SwipeTouchGateTests`).
@MainActor
enum SwipeTouch {
    /// Whether the list around the row is scrolling or being dragged right now: a finger that lands then only stops
    /// the list (stopping a fast scroll started a song). XCUITest cannot reach a moving list (it waits
    /// for the run loop to settle before every touch), so the gate test checks this with a scroll view that says it moves.
    static func listMoves(above view: UIView) -> Bool {
        var next = view.superview
        while let v = next {
            if let scroll = v as? UIScrollView { return scroll.isDecelerating || scroll.isDragging }
            next = v.superview
        }
        return false
    }
}

#if DEBUG
/// DEBUG proof only: with `-MusicSwipeLog <path>` every swipe step is appended to that file (the UI test reads it).
enum SwipeLog {
    static func add(_ line: String) {
        print("[music-ui] swipe \(line)"); fflush(stdout)
        guard let path = UserDefaults.standard.string(forKey: "MusicSwipeLog"),
              let data = (line + "\n").data(using: .utf8) else { return }
        if let handle = FileHandle(forWritingAtPath: path) {
            handle.seekToEndOfFile(); handle.write(data); try? handle.close()
        } else {
            try? data.write(to: URL(fileURLWithPath: path))
        }
    }
}
#endif
