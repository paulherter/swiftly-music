import Observation
import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **Moving through a song with the remote, by the rules of the Player's film bar** (`Sources/tvOS/PlayerScreen.swift`):
///
/// One press left or right jumps at once, fast presses collect and jump once when they rest. A finger on the surface sets a
/// marker, slowly to hit a spot and fast to get far; the middle confirms it, Menu drops it. Holding the ring runs the marker
/// and jumps on release. While a marker is moved the song waits.
@MainActor
@Observable
final class MusicTVSeek {
    /// Where the song will go on; `nil` while nobody looks for a place.
    private(set) var marker: Double?

    @ObservationIgnored private var now: NowPlayingSource?
    @ObservationIgnored private let ring = ClickRing()
    @ObservationIgnored private var lastStep = Date.distantPast
    @ObservationIgnored private var swipeEnd = Date.distantPast
    @ObservationIgnored private var swipes = false
    /// The marker was grabbed with a finger or by holding: it waits for the middle button.
    @ObservationIgnored private var grabbed = false
    /// The song ran before the search began and goes on afterwards.
    @ObservationIgnored private var ranBefore = false
    @ObservationIgnored private var runs = false
    /// The press on an edge confirms a grabbed marker instead of jumping.
    @ObservationIgnored private var edgeConfirms = false
    @ObservationIgnored private var collecting: Task<Void, Never>?
    @ObservationIgnored private var holding: Task<Void, Never>?
    @ObservationIgnored private var rolling: Task<Void, Never>?

    private var length: Double { now?.duration ?? 0 }

    /// The bar has the focus: from now on the ring is read.
    func arrive(_ now: NowPlayingSource) {
        self.now = now
        ring.observe(begins: { [weak self] in self?.holdBegins($0) }, ends: { [weak self] in self?.holdEnds($0) })
    }

    func leave() {
        discard()
        ring.resolve()
    }

    // MARK: Steps

    func step(forward: Bool, pressed: Bool = false) {
        guard length > 0, !runs, let now else { return }
        // A swipe sends step commands of its own: they are none.
        guard pressed || (!swipes && Date().timeIntervalSince(swipeEnd) > 0.35) else { return }
        let sinceLast = Date().timeIntervalSince(lastStep)
        lastStep = Date()
        let target = clamped((marker ?? now.position) + (forward ? MusicTVSpec.seekForward : -MusicTVSpec.seekBack))
        if grabbed { marker = target; return }
        collecting?.cancel()
        if marker == nil, sinceLast > 0.45 { return commit(target) }
        marker = target
        collecting = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(350))   // token-lint: allow the Player's pause between fast presses
            guard !Task.isCancelled, let self, let spot = marker else { return }
            commit(spot)
        }
    }

    /// The middle: confirms the marker, else pauses or goes on.
    func click() {
        if ring.takeTap(), !edgeConfirms || marker == nil { return }
        if let marker { commit(marker) } else { now?.togglePlay() }
    }

    /// Play/pause on the remote while a marker stands: back to where the song was.
    func playPause() {
        let goesOn = ranBefore
        discard()
        if !goesOn { now?.togglePlay() }
    }

    // MARK: Swiping

    func swipeBegins() {
        guard length > 0 else { return }
        swipes = true
    }

    func swiped(_ distance: CGFloat, _ tempo: CGFloat) {
        guard swipes, length > 0 else { return }
        collecting?.cancel()
        rolling?.cancel()
        grab()
        push(distance, tempo)
    }

    func swipeEnds(_ tempo: CGFloat) {
        let rolls = swipes && grabbed && marker != nil && abs(tempo) > 600
        swipes = false
        swipeEnd = Date()
        guard rolls else { return }
        rolling?.cancel()
        // After a fast swipe the marker runs on and slows down.
        rolling = Task { [weak self] in
            var speed = tempo
            while abs(speed) > 60 {
                try? await Task.sleep(for: .milliseconds(30))   // token-lint: allow the Player's coasting step
                guard !Task.isCancelled, let self, marker != nil else { return }
                push(speed * 0.03, speed)
                speed *= 0.78
            }
        }
    }

    /// The finger's speed decides how far a point reaches, weighted quadratically.
    private func push(_ distance: CGFloat, _ tempo: CGFloat) {
        let fine = 0.10
        let coarse = max(length / 1600, fine)
        let share = min(Double(abs(tempo)) / 3000, 1)
        move(Double(distance) * (fine + (coarse - fine) * share * share))
    }

    // MARK: Holding the ring

    private func holdBegins(_ bearing: Int) {
        edgeConfirms = grabbed
        guard length > 0 else { return }
        holding?.cancel()
        holding = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(500))   // token-lint: allow the Player's hold time
            guard !Task.isCancelled, let self else { return }
            runs = true
            collecting?.cancel()
            rolling?.cancel()
            grab()
            let beginning = Date()
            while !Task.isCancelled {
                let since = Date().timeIntervalSince(beginning)
                move(Double(bearing) * (since < 2 ? 10 : since < 4 ? 30 : 90) * 0.1)
                try? await Task.sleep(for: .milliseconds(100))   // token-lint: allow the Player's hold step
            }
        }
    }

    private func holdEnds(_ edge: Int?) {
        holding?.cancel()
        holding = nil
        guard runs else {
            // The first Siri Remote has no ring: a click on the edge of its surface is the direction.
            if let edge, !edgeConfirms { step(forward: edge > 0, pressed: true) }
            return
        }
        runs = false
        if let marker { commit(marker) }
    }

    // MARK: The marker

    private func clamped(_ place: Double) -> Double { min(max(place, 0), length) }

    private func move(_ seconds: Double) {
        guard let now, length > 0 else { return }
        marker = clamped((marker ?? now.position) + seconds)
    }

    private func grab() {
        guard let now, !grabbed else { return }
        grabbed = true
        if marker == nil { marker = clamped(now.position) }
        if now.isPlaying, !ranBefore {
            ranBefore = true
            now.togglePlay()
        }
    }

    private func commit(_ target: Double) {
        guard let now else { return }
        if grabbed || swipes { swipeEnd = Date() }
        now.position = target
        now.onSeek(target)
        let goesOn = ranBefore
        clear()
        if goesOn, !now.isPlaying { now.togglePlay() }
    }

    /// Nothing happens to the song: it goes on where it was.
    func discard() {
        let goesOn = ranBefore
        clear()
        if goesOn, let now, !now.isPlaying { now.togglePlay() }
    }

    /// The next song began: the marker belonged to the last one.
    func songChanged() { clear() }

    private func clear() {
        collecting?.cancel(); collecting = nil
        holding?.cancel(); holding = nil
        rolling?.cancel(); rolling = nil
        runs = false
        swipes = false
        grabbed = false
        ranBefore = false
        marker = nil
    }
}

/// The Player's time bar with the two times outside it. **The only view that reads the position**, so a tick redraws nothing else.
struct MusicTVTimeBar: View {
    let now: NowPlayingSource
    let seek: MusicTVSeek
    let focused: Bool

    var body: some View {
        let position = min(max(now.position, 0), max(now.duration, 0))
        // While a place is looked for the times are the place's.
        let shown = seek.marker ?? position
        let left = max(now.duration - shown, 0)
        ZStack(alignment: .topLeading) {
            SwiftlyTimeSlider(position: position, duration: now.duration, mode: .remote, height: SwiftlyTokens.TV.Size.trackTv,
                              label: Text("Position"), spokenValue: PlayerClock.text(shown),
                              mask: { shape in Capsule().frame(height: shape.thin) }, onCommit: { _ in })
                .remote(SwiftlyRemoteState(marker: seek.marker, focused: focused))
                .frame(width: MusicTVSpec.barWidth)
                .padding(.leading, MusicTVSpec.barLeading)
                .padding(.top, MusicTVSpec.barTop)
            HStack {
                Text(verbatim: PlayerClock.text(shown))
                Spacer(minLength: 0)
                Text(verbatim: "\u{2212}" + PlayerClock.text(left))
            }
            .font(MusicTVType.time)
            .monospacedDigit()
            .foregroundStyle(SwiftlyTokens.Colors.textOnGlass.color)
            .frame(width: MusicTVSpec.contentWidth, height: MusicTVSpec.timeHeight)
            .padding(.leading, Theme.edgePage)
            .padding(.top, MusicTVSpec.barTop - (MusicTVSpec.timeHeight - SwiftlyTokens.TV.Size.trackTv) / 2)
        }
        .accessibilityHidden(true)   // the field over it speaks
    }
}

/// What the focus stands on: the bar's field, as wide as the page, so left and right find nothing beside it and are always steps.
struct MusicTVTimeField: View {
    let now: NowPlayingSource
    let seek: MusicTVSeek
    let focused: Bool

    var body: some View {
        Color.clear
            .contentShape(Rectangle())
            .frame(width: MusicTVSpec.contentWidth, height: MusicTVSpec.barField)
            .background {
                if focused { SwipeField(begins: { seek.swipeBegins() }, moved: { seek.swiped($0, $1) }, ends: { seek.swipeEnds($0) }) }
            }
            .focusable()
            .onMoveCommand { direction in
                switch direction {
                case .left: seek.step(forward: false)
                case .right: seek.step(forward: true)
                default: break   // up and down are the focus engine's
                }
            }
            .onTapGesture { seek.click() }
            .onChange(of: focused, initial: true) { _, here in if here { seek.arrive(now) } else { seek.leave() } }
            .onChange(of: now.id) { _, _ in seek.songChanged() }
            .onDisappear { seek.leave() }
            .accessibilityElement()
            .accessibilityLabel(Text("Position"))
            .accessibilityValue(Text(verbatim: PlayerClock.text(seek.marker ?? now.position)))
            .accessibilityAdjustableAction { way in
                switch way {
                case .increment: seek.step(forward: true, pressed: true)
                case .decrement: seek.step(forward: false, pressed: true)
                @unknown default: break
                }
            }
    }
}
