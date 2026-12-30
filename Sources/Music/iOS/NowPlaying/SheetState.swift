import SwiftlyDesign
import SwiftUI

/// What the big player's cover stands for. Every opening is its own, so the cover never takes a new one for the last.
struct OpenPlayer: Identifiable {
    let id = UUID()
}

/// **The state of the big player: one explicit enum, every transition in `send(_:)`.**
///
/// The way up, the way down and the finger on it belong to the system: the player is the shared cover with Apple's zoom out
/// of the mini player (`swiftlyPlayerCover`), as in Swiftly. This object says that it should be open (`cover`), learns from the
/// cover where it stands, and moves what moves inside the open player: the cover between its two places (`head`) and its
/// step back while the music pauses (`lift`).
@MainActor
@Observable
final class SheetState {
    enum Phase: Equatable {
        /// Only the mini player.
        case closed
        /// The cover grows out of the mini player.
        case opening
        /// Open, at rest.
        case open
        /// The cover goes back into the mini player, under a finger or by itself.
        case closing
    }

    /// What the open player shows in its middle: the cover (Wiedergabe), the lyrics or the queue. The cover shrinks
    /// to the head row for the last two.
    enum Pane: Equatable {
        case player, lyrics, queue
    }

    enum Event {
        /// A tap on lyrics or queue: opens that pane, or goes back to the cover when it is already shown.
        case pane(Pane)
        /// A tap on the mini player or a pull up from it.
        case open
        /// The close button, the escape action, a page asked for from the player.
        case close
        /// The cover has landed (`true`; also after a pull-down that was let go upward) or starts to leave (`false`).
        case stands(Bool)
        /// The cover is gone.
        case gone
        /// The source disappeared: nothing to show.
        case sourceGone
    }

    private(set) var phase: Phase = .closed {
        // Placeholders of the covered pages ask for 30 frames a second; that must never be the only wish while the player moves.
        didSet {
            holdLoops(stage)
            // The page's content steps back under the player and returns with it; header, glow and bar stand still.
            SwiftlyPlayerPresentation.shared.setOpen(phase == .opening || phase == .open, reduceMotion: UIAccessibility.isReduceMotionEnabled)
            if stage != carriesMenus, phase == .open || phase == .closed { moveMenus() }
        }
    }
    /// The cover's own binding: set, it opens; `nil`, it closes. The system empties it when a finger has pulled the player down.
    var cover: OpenPlayer? {
        get { wanted }
        set { if newValue == nil { send(.close) } else { send(.open) } }
    }
    private var wanted: OpenPlayer?

    @ObservationIgnored private var holdsLoops = false
    private func holdLoops(_ on: Bool) {
        guard on != holdsLoops else { return }
        holdsLoops = on
        SwiftlyLoops.hold(on)
    }
    /// A window that closes with its player open must not leave the placeholders of the others standing.
    isolated deinit { if holdsLoops { SwiftlyLoops.hold(false) } }

    /// The app's menus and the hidden system view of the devices stand inside the player (else: at the root). They change
    /// places a moment after the player has come to rest: building them was the long frame at both ends of the way.
    private(set) var carriesMenus = false
    private func moveMenus() {
        Task { @MainActor [weak self] in
            try? await Task.sleep(for: .milliseconds(100))   // token-lint: allow the landing is over, not a motion
            guard let self, self.phase == .open || self.phase == .closed, self.carriesMenus != self.stage else { return }
            self.carriesMenus = self.stage
        }
    }
    /// Work that waits for the sheet to stand closed (a page pushed from the sheet, `whenClosed`).
    private var afterClose: [@MainActor () -> Void] = []

    /// Runs `run` once the player is gone (now, when it already is). A page pushed while it still went
    /// down moved under it and made the mini player and the bar jump; an opened player drops it.
    func whenClosed(_ run: @escaping @MainActor () -> Void) {
        if phase == .closed { run() } else { afterClose.append(run) }
    }

    /// The pane the buttons chose (the target; `head` follows under a spring).
    private(set) var pane: Pane = .player
    /// 0 Wiedergabe with the big cover, 1 the head with a small cover (lyrics or queue). Runs under its own spring.
    private(set) var head: CGFloat = 0
    /// 1 while music plays, 0 while it is paused: the big cover sinks and comes forward by it (can pass 1 a little).
    private(set) var lift: CGFloat = 1
    /// The player's content is built once at the root, unseen (`warmContent`).
    private(set) var ready = false
    private var warmed = false

    /// **The first build of the content happens while nothing moves**: SwiftUI prepares every type of view the first time it
    /// stands (measured: up to 158 ms inside the first open). Once, a moment after the first song showed.
    func warmContent() async {
        guard !warmed else { return }
        try? await Task.sleep(for: .milliseconds(900))   // token-lint: allow the launch is over, not a motion
        guard !Task.isCancelled, !warmed, phase == .closed else { return }
        warmed = true
        ready = true
        try? await Task.sleep(for: .milliseconds(120))   // token-lint: allow a few frames to build, not a motion
        // The two panes once as well, each in a frame of its own; the player builds them again when it has landed.
        defer { ready = false }
        for step in 0..<2 {
            guard phase == .closed else { return }
            if step == 0 { lyricsBuilt = true } else { queueBuilt = true }
            try? await Task.sleep(for: .milliseconds(120))   // token-lint: allow a few frames to build, not a motion
        }
        guard phase == .closed else { return }
        lyricsBuilt = false
        queueBuilt = false
    }

    /// Built once the player rests open (`warmPanes`) and kept until it closes: a built pane stands in the tree and only fades,
    /// it is never built mid-motion.
    private(set) var lyricsBuilt = false
    private(set) var queueBuilt = false
    /// Which of the player's own sheets stands ("…", sleep timer).
    var menu: PlayerMenu?
    /// Full-screen lyrics: the seek bar, transport and bottom row fade out and the text takes the height.
    var lyricsFull = false
    /// Whether they show now: in landscape the lyrics have their own column, and the full screen comes back in portrait.
    func showsFullLyrics(landscape: Bool) -> Bool { lyricsFull && pane == .lyrics && !landscape }
    /// The springs inside the open player. They hold place and speed, so a turn goes on from what is seen.
    @ObservationIgnored let motor = SwiftlySpringDriver(values: [0, 1], rest: [0.0005, 0.002])
    /// A finger is on the small cover: it gives way like every other button (the cover itself takes no touches).
    var coverHeld = false
    enum Value { static let head = 0, lift = 1 }

    init() { motor.onFrame = { [weak self] in self?.write() } }

    /// Counts the landings: what waited for one of them does nothing once the player has moved on.
    @ObservationIgnored private var landings = 0

    // MARK: Derived

    /// The player is on the screen, wherever it stands.
    var stage: Bool { phase != .closed }

    // MARK: The one place where states change

    func send(_ event: Event) {
        let before = phase
        switch (phase, event) {

        case (.closed, .open), (.closing, .open):
            wanted = OpenPlayer()
            phase = .opening
        case (.opening, .close), (.open, .close):
            wanted = nil
            phase = .closing
        case (.closing, .close):
            // Pulled down: the cover is leaving already, now the system says that it stays away.
            wanted = nil

        case (.opening, .stands(true)), (.closing, .stands(true)):
            // Landed; or let go upward after a pull-down.
            guard wanted != nil else { break }
            phase = .open
            landings += 1
            warmPanes()
        case (.opening, .stands(false)), (.open, .stands(false)):
            phase = .closing

        case (.opening, .pane(let target)), (.open, .pane(let target)):
            show(pane == target ? .player : target)

        case (.closed, .gone), (.closed, .sourceGone):
            break
        case (_, .gone):
            // Opened again while the last cover still went away: the new one is on its way.
            guard wanted == nil else { break }
            phase = .closed
            resetPane()
            coolPanes()
        case (_, .sourceGone):
            wanted = nil
            phase = .closing

        default:
            break
        }
        if phase == .closed, !afterClose.isEmpty {
            let pending = afterClose
            afterClose = []
            pending.forEach { $0() }
        } else if phase == .opening || phase == .open {
            afterClose = []
        }
        if phase != before {
            SheetProbe.mark("phase \(before) -> \(phase)")
            Self.hitchMark(from: before, to: phase)
            count(from: before)
        }
    }

    /// Test builds count the frames of each motion (`MotionCounter`); a store build has none of it.
    private func count(from before: Phase) {
        switch phase {
        case .opening: MotionCounter.begin("Öffnen")
        case .closing: MotionCounter.begin("Schließen")
        case .open, .closed:
            MotionCounter.end("Öffnen")
            MotionCounter.end("Schließen")
        }
    }

    /// Hitch runs (`-MusicHitchLog`): when the way up and the way down began and ended, so a test can measure how long
    /// the player stays "opening" and judge the frames of a close (`PlayerZoomCloseTests`). A pull-down that was let go upward
    /// counts as a cancelled close.
    private static func hitchMark(from before: Phase, to phase: Phase) {
        #if DEBUG
        guard UserDefaults.standard.bool(forKey: "MusicHitchLog") else { return }
        switch (before, phase) {
        case (_, .opening): MusicHitchLog.mark("player open begin")
        case (.opening, .open): MusicHitchLog.mark("player open end")
        case (.opening, _): MusicHitchLog.mark("player open cancel")
        case (_, .closing): MusicHitchLog.mark("player close begin")
        case (.closing, .closed): MusicHitchLog.mark("player close end")
        case (.closing, _): MusicHitchLog.mark("player close cancel")
        default: break
        }
        #endif
    }

    // MARK: Helpers

    private func show(_ target: Pane) {
        pane = target
        // A pane that is built for the first time (the queue's rows, the lyrics' lines) would be laid out inside the
        // first frames of the spring and stutter it. It gets one frame of its own before the motion starts; the
        // later swaps start at once. A tap in that gap turns round (`pane` moved on) and the late start is dropped.
        let firstBuild = (target == .lyrics && !lyricsBuilt) || (target == .queue && !queueBuilt)
        if target == .lyrics { lyricsBuilt = true }
        if target == .queue { queueBuilt = true }
        SheetProbe.mark("pane \(target)")
        guard firstBuild else { return swapHead(to: target == .player ? 0 : 1) }
        Task { @MainActor [weak self] in
            try? await Task.sleep(for: .milliseconds(60))   // token-lint: allow one frame to build the pane, no token yet
            guard let self, self.pane == target else { return }
            swapHead(to: 1)
        }
    }

    private func swapHead(to target: Double) {
        MotionCounter.span(pane == .lyrics ? "Songtext" : pane == .queue ? "Warteschlange" : "Zurück zum Cover", seconds: 0.5)
        guard Theme.motionReduced else { return motor.animate(Value.head, to: target, SwiftlyMotion.Stage.swap) }
        // Reduce Motion: the cover stands at its other place at once (`SheetCoverFlight`), the pane only fades.
        motor.set(Value.head, target)
        withAnimation(SwiftlyMotion.reducedFade) { head = target }
    }

    /// The music plays or rests: the big cover comes forward or sinks. Closed, told only where to stand (`moves`), or under Reduce
    /// Motion it just stands there. On the way up it moves as well: the system says "landed" only when its spring has run out, a
    /// good moment after the player looks open, and a press on play in that moment made the cover jump to its size.
    func playing(_ on: Bool, moves: Bool = true) {
        let target: Double = on || Theme.motionReduced ? 1 : 0
        guard motor.target(Value.lift) != target else { return }
        SheetProbe.mark("lift \(target) phase \(phase)")
        if stage, moves, !Theme.motionReduced {
            MotionCounter.span(on ? "Abspielen" : "Pause", seconds: 0.5)
            motor.animate(Value.lift, to: target, on ? SwiftlyMotion.Stage.play : SwiftlyMotion.Stage.pause)
        } else {
            motor.set(Value.lift, target)
            lift = target
        }
    }

    /// The sheet rests open: lyrics and queue are built once now, invisibly, so the first tap on either only fades (no
    /// build inside the spring, no gap before it).
    ///
    /// Not in the frame that lands: a finger may already pull again.
    /// One pane at a time, each with a frame of its own.
    private func warmPanes() {
        guard !lyricsBuilt || !queueBuilt else { return warmHead() }
        let landed = landings
        Task { @MainActor [weak self] in
            func build(_ pane: () -> Void) {
                var plain = Transaction(animation: nil)
                plain.disablesAnimations = true
                withTransaction(plain, pane)
            }
            for step in 0..<3 {
                try? await Task.sleep(for: .milliseconds(step == 0 ? 180 : 50))   // token-lint: allow rest between builds, not a motion
                guard let self, self.phase == .open, self.landings == landed else { return }
                switch step {
                case 0: if !self.lyricsBuilt { build { self.lyricsBuilt = true } }
                case 1: if !self.queueBuilt { build { self.queueBuilt = true } }
                default: self.warmHead()
                }
            }
        }
    }

    /// How far the warm-up moves the head: 0.03 pt of cover travel, no visible change (the fades start at 0.45).
    private static let warmHeadStep: CGFloat = 0.0001
    private var headWarmed = false
    /// True while the warm-up runs: `PaneHost` treats both panes as active once (their first value comparison).
    private(set) var warming = false

    /// The FIRST change of `head` (the first tap on lyrics or queue) made SwiftUI compare every value under the sheet's
    /// content for the first time; AttributeGraph builds a layout descriptor per type right then and asks the Swift runtime
    /// for an Equatable conformance field by field (`swift_conformsToProtocol`, a scan of all conformance records per miss).
    /// That cost 50-70 ms on the main thread inside the first frame of the pane motion (N2, measured 07.12.). An invisible
    /// head motion (0 -> 0.0001 -> 0) while the sheet rests does that work once, off the user's tap; later swaps hit the cache.
    private func warmHead() {
        guard !headWarmed, pane == .player, head == 0 else { return }
        headWarmed = true
        warming = true
        head = Self.warmHeadStep
        Task { @MainActor [weak self] in
            try? await Task.sleep(for: .milliseconds(50))   // token-lint: allow a few frames of rest, not a motion
            guard let self else { return }
            var plain = Transaction(animation: nil)
            plain.disablesAnimations = true
            withTransaction(plain) {
                self.warming = false
                if self.pane == .player, self.head == Self.warmHeadStep { self.head = 0 }
            }
        }
    }

    /// The sheet is closed: the built panes go again (the closed player stays mounted, it must not keep their rows alive).
    private func coolPanes() {
        guard lyricsBuilt || queueBuilt else { return }
        lyricsBuilt = false
        queueBuilt = false
    }

    /// A closed sheet opens on the cover again, without a motion.
    private func resetPane() {
        menu = nil
        lyricsFull = false
        guard pane != .player || head != 0 else { return }
        var plain = Transaction(animation: nil)
        plain.disablesAnimations = true
        motor.set(Value.head, 0)
        withTransaction(plain) { pane = .player; head = 0 }
    }

    /// The one place that hands the springs' values to the views: plain writes, never inside an animation of SwiftUI's.
    private func write() {
        var plain = Transaction(animation: nil)
        plain.disablesAnimations = true
        withTransaction(plain) {
            let h = CGFloat(motor.value(Value.head)), l = CGFloat(motor.value(Value.lift))
            if head != h, !warming { head = h }
            if lift != l { lift = l; SheetProbe.mark(String(format: "liftframe %.4f", l)) }
        }
    }
}
