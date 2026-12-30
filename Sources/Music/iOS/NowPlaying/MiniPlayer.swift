import SwiftlyDesign
import SwiftUI

/// The numbers of the mini player's place. The look itself (glass, buttons) is
/// the shared `SwiftlyMiniPlayer`: its mini glass over the material, tinted by the cover.
enum MiniLook {
    /// `size.mini-player`.
    static let height: CGFloat = SwiftlyTokens.Size.miniPlayer
    /// The capsule's height at a system text size: it grows with its two lines, up to the app's own cap (`MusicRoot`).
    static func height(_ size: DynamicTypeSize) -> CGFloat {
        let traits = UITraitCollection(preferredContentSizeCategory: UIContentSizeCategory(min(size, .accessibility1)))
        return SwiftlyMiniTheme.height(textScale: UIFontMetrics(forTextStyle: .body).scaledValue(for: 15, compatibleWith: traits) / 15)   // token-lint: allow the reference of `PartFont`
    }
    /// Side margin of the capsule and its gap to the tab bar (`space.float-gap`).
    static let side: CGFloat = SwiftlyMiniTheme.side
    static let aboveBar: CGFloat = SwiftlyMiniTheme.aboveBar
    /// The cover (`size.mini-cover`, `radius.cover-mini`).
    static let coverSide: CGFloat = SwiftlyTokens.Size.miniCover
    static let coverCorner: CGFloat = SwiftlyTokens.Radius.small
}

/// **The mini player**: the shared floating glass, three glyphs on the right. Tap or a pull up opens the big player, which grows out
/// of it and goes back into it (`swiftlyPlayerCoverSource`, set by the root).
struct MiniPlayer: View {
    let now: NowPlayingSource
    let sheet: SheetState

    /// This drag went up and has opened the player: the rest of it moves nothing here.
    @State private var pulledUp = false
    /// Where the finger stood when the pill began to follow it down.
    @State private var downAnchor: CGFloat?
    /// The pill under the finger on its way out (down only), 1:1; `nil` while no swipe-away drag runs.
    @State private var away: CGSize?
    @State private var axis: Axis?
    /// True while a pull drag is alive; when it ends or is cancelled the pull's bookkeeping is cleared (a cancelled drag never calls `onEnded`).
    @GestureState private var pulling = false
    /// The pill is on its way out (`leave`): its own end puts `away` back.
    @State private var leaving = false
    /// Counts the ways out: the end of one that a finger stopped must not end the playback.
    @State private var exits = 0
    /// Reduce Motion: the pill fades where it stands instead of travelling.
    @State private var faded = false
    /// Where the pill is on screen, also in the middle of a spring: a new grab starts from there.
    @State private var probe = MiniProbe()
    /// `probe` when the finger took the pill over.
    @State private var grabbed: CGFloat = 0
    /// The touch became a drag: the button under the finger must not fire on release.
    @State private var dragged = false

    var body: some View {
        let _ = SheetProbe.body("MiniPlayer")
        MiniPart(now: now, open: tap { sheet.send(.open) }, toggle: tap { now.togglePlay() }, next: tap { now.next() }) {
            MiniCover(now: now)
        }
        // One open element for VoiceOver: the part's own cover+lines button ("Titel, Künstler"), first, then play/pause, then next.
        .environment(\.swiftlyMiniOpenIdentifier, "mini-player")
        .opacity(faded ? 0 : 1)
        .modifier(MiniTravel(y: away?.height ?? 0, probe: probe))
        .hoverEffect(.lift)
        .simultaneousGesture(pull)
        .onChange(of: pulling) { _, live in
            // Ended or cancelled: nothing of this drag may leak into the next one.
            guard !live else { return }
            axis = nil
            downAnchor = nil
            pulledUp = false
            if let away, !leaving { springBack(from: away.height, velocity: 0) }
            // Not at once: the button's action may still follow in this event. No new tap is this quick.
            Task {
                try? await Task.sleep(for: .milliseconds(50))   // token-lint: allow one event's grace, not a motion
                if !pulling { dragged = false }
            }
        }
        #if DEBUG
        // Proof run only (`-MusicProofMiniAway mid|done`): headless runs have no touch input; the script puts the pill
        // where a finger would hold it (`mid`: 36 pt down) or lets it go through the real exit (`done`).
        .task {
            guard let step = UserDefaults.standard.string(forKey: "MusicProofMiniAway") else { return }
            try? await Task.sleep(for: .seconds(step == "mid" ? 2 : 4))
            if step == "mid" { away = CGSize(width: 0, height: 36) } else { leave(from: CGSize(width: 0, height: 60), velocity: CGSize(width: 0, height: 900)) }
        }
        #endif
        // The swipe away has a path without a finger, too (VoiceOver, Switch Control).
        .accessibilityActions {
            if now.onDismiss != nil, now.device == nil {
                Button("Wiedergabe beenden") { leave(from: CGSize(width: 0, height: 60), velocity: CGSize(width: 0, height: 900)) }   // token-lint: allow the swipe's own exit values
            }
        }
    }

    /// A button's action, dropped when its touch was a drag.
    private func tap(_ run: @escaping () -> Void) -> () -> Void {
        { if !dragged, !leaving { run() } }
    }

    /// **One drag, two outcomes** (old `Minispieler.wischen`): up opens the player out of the pill; down carries
    /// the pill itself with the finger, and past 44 pt (or a quick flick) it leaves and playback stops; shorter, it
    /// springs back with the finger's speed. While another device plays there is nothing to end here: the pill gives way a
    /// little under a rubber band and comes back. A finger that catches the pill on its way out keeps it. A sideways drag does
    /// nothing: it neither moves the pill nor stops playback.
    private var pull: some Gesture {
        DragGesture(minimumDistance: 10, coordinateSpace: .global)
            .updating($pulling) { _, state, _ in state = true }
            .onChanged { value in
                let t = value.translation
                dragged = true
                if axis == nil { axis = abs(t.height) >= abs(t.width) ? .vertical : .horizontal }
                if pulledUp { return }
                if axis == .vertical, t.height < 0 {
                    pulledUp = true
                    leaving = false
                    faded = false
                    away = nil
                    sheet.send(.open)
                } else if axis == .vertical {
                    // Finger-follow: down only, 1:1 (never up here, never sideways).
                    // From where the gesture crossed its threshold and where the pill stands, so it does not jump.
                    if downAnchor == nil { grabbed = probe.y; leaving = false; faded = false }
                    let anchor = downAnchor ?? t.height
                    downAnchor = anchor
                    let pull = max(grabbed + t.height - anchor, 0)
                    away = CGSize(width: 0, height: mayLeave ? pull : Self.stretch * (1 - 1 / (pull / Self.stretch + 1)))
                }
            }
            .onEnded { value in
                let begun = downAnchor ?? 0
                defer { axis = nil; downAnchor = nil }
                guard let drop = away else { return }
                let v = value.velocity.height
                let d = drop.height
                if mayLeave, d + begun > Self.awayDistance || v > Self.awayFlick {
                    leave(from: drop, velocity: value.velocity)
                } else {
                    springBack(from: d, velocity: mayLeave ? v : 0)
                }
            }
    }

    /// Only this iPhone's own playback ends with the swipe.
    private var mayLeave: Bool { now.onDismiss != nil && now.device == nil }

    /// Home with the finger's speed (per unit of the way back), critically damped: no wobble, no restart from rest.
    private func springBack(from d: CGFloat, velocity: CGFloat) {
        let carry = Double(min(max(-velocity / max(d, 1), -20), 20))   // token-lint: allow cap of the carried speed, rests per second
        let back: Animation? = Theme.motionReduced ? nil : .interpolatingSpring(duration: SwiftlyMotion.token(for: .standard).response, bounce: 0, initialVelocity: carry)   // lint-motion: allow the release keeps the finger's speed
        withAnimation(back) { away = nil }
    }

    private static let awayDistance: CGFloat = 44    // token-lint: allow old Minispieler threshold
    private static let stretch: CGFloat = 36         // token-lint: allow rubber band, as a swipe row's side without an action
    private static let awayFlick: CGFloat = 500      // token-lint: allow old Minispieler flick speed, pt/s

    /// Out downwards, carrying the finger's speed, then stop playback and hide the pill.
    private func leave(from: CGSize, velocity: CGSize) {
        Theme.jerk(.medium)
        leaving = true
        exits += 1
        let exit = exits
        func end() {
            guard leaving, exit == exits else { return }   // a finger caught the pill
            now.onDismiss?()
            away = nil
            faded = false
            leaving = false
        }
        if Theme.motionReduced {
            withAnimation(SwiftlyMotion.reducedFade) { faded = true } completion: { end() }
            return
        }
        SwiftlyFullRate.hold(for: 0.5)
        MotionCounter.span("Wegwischen", seconds: 0.4)
        let target = CGSize(width: 0, height: 140)   // token-lint: allow off-screen travel
        let speed = max(velocity.height, 1)
        let travel = 140 - from.height
        // The finger's speed carries on: a spring that starts at the release velocity (per unit of the way left), no ease-in from rest.
        let carry = Double(min(max(speed, 0) / max(travel, 1), 20))   // token-lint: allow cap of the carried speed, rests per second
        let way: Animation = .interpolatingSpring(duration: SwiftlyMotion.token(for: .emphasizedLand).response, bounce: 0, initialVelocity: carry)   // lint-motion: allow the release keeps the finger's speed
        withAnimation(way) { away = target } completion: { end() }
    }
}

/// Where the pill stands right now; written each frame by `MiniTravel`, read by a new grab.
private final class MiniProbe {
    var y: CGFloat = 0
}

/// The pill's way down and its fade by the distance: the content layers fade one by one and the blur goes only in the last
/// stretch (a `UIVisualEffectView` under a group opacity has no background left to blur).
private struct MiniTravel: ViewModifier, Animatable {
    var y: CGFloat
    let probe: MiniProbe
    @Environment(\.dynamicTypeSize) private var typeSize

    /// SwiftUI reads this on its render thread, so it must not be main-actor bound.
    nonisolated var animatableData: CGFloat {
        get { y }
        set { y = newValue }
    }

    func body(content: Content) -> some View {
        let _ = { probe.y = y }()
        content
            .opacity(1 - min(Double(y) / 260, 0.7))   // token-lint: allow the pill fades while it leaves
            .frame(height: MiniLook.height(typeSize))
            .offset(y: y)
    }
}

/// **The mini player's cover**: a new song's picture fades over the old one at its place.
struct MiniCover: View {
    let now: NowPlayingSource

    var body: some View {
        SongFade(value: now.coverValue, opaque: { $0.image != nil }) { song in
            SheetCover(image: song.image, glyph: song.pending ? nil : 16)   // token-lint: allow glyph of a missing cover in the mini size
                .frame(width: SheetGeometry.miniCoverSide, height: SheetGeometry.miniCoverSide)
        }
        .frame(width: SheetGeometry.miniCoverSide, height: SheetGeometry.miniCoverSide)
        .clipShape(RoundedRectangle(cornerRadius: SheetGeometry.miniCoverCorner, style: .continuous))
    }
}

/// **The one call of the shared part**: its arguments and its environment for Music.
struct MiniPart<Cover: View>: View {
    let now: NowPlayingSource
    var open: () -> Void = {}
    var toggle: () -> Void = {}
    var next: () -> Void = {}
    @ViewBuilder let cover: () -> Cover

    var body: some View {
        SwiftlyMiniPlayer(
            app: .music, device: .phone, state: now.phase == .loading ? .loading : (now.isPlaying ? .playing : .paused),
            title: now.title, subtitle: now.device?.label ?? now.artist,
            deviceGlyph: now.device.map { Image(icon: $0.icon, size: 13) },
            open: open, toggle: toggle, next: next,
            cover: cover
        )
        .environment(\.swiftlyMiniLook, .music)
        .environment(\.swiftlyMiniVeil, SwiftlyMiniLook.musicVeil)
        .environment(\.swiftlyMiniTextGrows, true)   // the lines follow Dynamic Type and the capsule grows with them
    }
}
