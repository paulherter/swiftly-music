import SwiftlyDesign
import SwiftUI
import SwiftlyMusicCore

/// **The lyrics on the player's page.**
///
/// Six states from the core (plus offline and the pane's own give-up, see `LyricsShown`), one view each, nothing mixed: synced lines (the current one bright, the sung and the
/// coming ones dimmed, the current line rests in the upper third, a tap seeks to it, a scroll by the finger pauses
/// the following for a few seconds), a plain text that scrolls freely, and the calm one-liners for loading, none,
/// switched off and failed. Only opacity and the scroll position move.
struct LyricsPane: View {
    let now: NowPlayingSource
    /// The pane is the one in front (a hidden pane does not follow or animate).
    let active: Bool
    /// Full-screen mode of the same pane: roomier lines (the sheet gives it the whole height).
    var full = false
    /// The pane's fixed height and its seen part (from `SheetGeometry`, nothing measured).
    var size = PaneSize(height: 600, visible: 600)   // token-lint: allow default for previews only
    /// iPad and Mac: a text without times stands as large and bright as a timed one, a pane without lines says it in one line,
    /// and the bars of a load wait 300 ms.
    var wide = false
    /// The type size of a line; `nil`: the phone's.
    var lineSize: CGFloat?
    /// The Mac's column: the lines around the lit one stand further back.
    var quiet = false
    /// The phone: the lines run on behind the player's controls, the credit stands under the last one.
    var runs = false
    /// The Mac's column: what stands over the first line and scrolls with the lines, under the column's switch.
    var head: PaneHead?
    /// The song whose load has not answered within `LyricsMetric.patience` (see `LyricsShown`).
    @State private var gaveUp: String?
    /// Bumped by every retry, so the patience clock restarts even when the core stays in `.loading`.
    @State private var attempt = 0

    var body: some View {
        let part = now.lyrics
        let shown = LyricsShown(part.state, timedOut: part.state == .loading && gaveUp == part.trackId, online: AppCore.shared.session.online)
        Group {
            switch shown {
            case .none where wide, .off where wide:
                PaneLine(title: Text("Kein Songtext")).frame(height: size.visible)
            case .failed where wide, .offline where wide:
                PaneLine(title: Text("Text nicht geladen"), button: (Text("Erneut versuchen"), retry)).frame(height: size.visible)
            case .synced:
                SyncedLyrics(lines: part.lines, current: shownLine(part), active: active, full: full, size: size, credit: runs && part.credited ? AnyView(credit(part)) : nil, head: head) { now.onSeekToLyric($0) }
                    .modifier(LyricsTopEdge())
                    .id(part.trackId)
                    .creditBelow(credit(part), shown: part.credited && !runs, size: size)
            case .plain:
                PlainLyrics(lines: part.lines, wide: wide, credit: runs && part.credited ? AnyView(credit(part)) : nil,
                            below: runs ? size.height - size.visible : 0, head: head)
                    .modifier(LyricsTopEdge())
                    .id(part.trackId)
                    .creditBelow(credit(part), shown: part.credited && !runs, size: size)
                    .frame(height: runs ? size.height : size.visible, alignment: .top)
            case .loading:
                LyricsSkeleton(wide: wide)
                    .padding(.top, head?.height ?? 0)
                    .modifier(LyricsTopEdge())
                    .frame(height: size.visible, alignment: .top)
            case .none:
                PaneStatus(glyph: "music.mic", title: Text("Kein Songtext"), text: Text("Zu diesem Song gibt es keinen Text."))
                    .frame(height: size.visible)
            case .off:
                PaneStatus(glyph: "music.mic", title: Text("Kein Songtext"), text: Text("Songtexte sind in den Einstellungen ausgeschaltet."))
                    .frame(height: size.visible)
            case .failed:
                PaneStatus(glyph: "exclamationmark.triangle", title: Text("Text nicht geladen"),
                           text: Text("Der Songtext ließ sich gerade nicht laden."), button: (Text("Erneut versuchen"), retry))
                    .frame(height: size.visible)
            case .offline:
                PaneStatus(glyph: "exclamationmark.triangle", title: Text("Text nicht geladen"),
                           text: Text("Du bist offline."), button: (Text("Erneut versuchen"), retry))
                    .frame(height: size.visible)
            }
        }
        .overlay(alignment: .top) {
            // Nothing to scroll: the head stands by itself.
            if let head, shown != .synced, shown != .plain { head.view }
        }
        .environment(\.lyricsSize, lineSize ?? LyricsMetric.size)
        .environment(\.lyricsQuiet, quiet)
        // The big player's larger lines need a whole line to run out in.
        .environment(\.lyricsClear, head?.clear ?? 0)
        .environment(\.lyricsEdge, head?.fade ?? (lineSize == nil ? PaneEdge.top : LyricsMetric.bigEdge))
        .frame(height: size.height, alignment: .top)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("lyrics-pane")
        .accessibilityValue(Text(verbatim: shown.rawValue))
        // A load that never answers ends here: the clock runs while the pane waits and starts again with every song.
        .task(id: LyricsLoadClock(track: part.trackId, loading: part.state == .loading, attempt: attempt)) {
            guard part.state == .loading else { return }
            try? await Task.sleep(for: .seconds(LyricsMetric.patience))
            if !Task.isCancelled { gaveUp = part.trackId }
        }
        // Opened on a song without a text: the server is asked again, a text may have come since.
        .task(id: active) { if active, now.lyrics.state == .missing { now.onRetryLyrics() } }
        #if DEBUG
        .task { await LyricsBodyCount.speedUp(now) }
        #endif
    }

    private func retry() {
        gaveUp = nil
        attempt += 1
        now.onRetryLyrics()
    }
}

/// The identity of the pane's patience task: a new song, a new loading state or a new attempt restarts it.
struct LyricsLoadClock: Hashable {
    let track: String?
    let loading: Bool
    var attempt = 0
}

/// **What the pane shows**: one value per case, every one with an end (the core's `loading` plus the pane's own
/// patience: after `LyricsMetric.patience` seconds without an answer the load counts as failed, or offline).
enum LyricsShown: String, Equatable {
    case loading, synced, plain, none, off, failed, offline

    init(_ state: LyricsState, timedOut: Bool, online: Bool) {
        switch state {
        case .synced: self = .synced
        case .plain: self = .plain
        case .missing: self = .none
        case .disabled: self = .off
        case .failed: self = online ? .failed : .offline
        case .loading: self = timedOut ? (online ? .failed : .offline) : .loading
        }
    }
}

extension LyricsPane {
    /// The line to light: the core's own while the song plays; while a finger holds the seek bar, the line at the
    /// held position (`lyricsLineAt`), so the text runs along with the thumb. `now.position` is read only then,
    /// so a playing song does not redraw the pane ten times a second.
    @MainActor
    fileprivate func shownLine(_ part: LyricsPart) -> Int? {
        if now.scrubbing { return now.lyricsLineAt(UInt64(max(now.position, 0) * 1000)) }
        return part.current.map { Int($0) }
    }

    /// "Text von LrcLib" in small quiet type under the lines, only for text that came from LrcLib.
    @ViewBuilder
    fileprivate func credit(_ part: LyricsPart) -> some View {
        if part.credited {
            Text("Text von LrcLib")
                .growing(13)   // token-lint: allow template: source of the text
                .foregroundStyle(PlayerInk.white.opacity(0.6))   // token-lint: allow template: source of the text
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, LyricsMetric.side)
        }
    }
}

private extension View {
    /// The credit stands under the lines, above the pane's own soft bottom edge; the lines fade out above it
    /// (their own edge), so no line runs through the credit. The band is placed by `size.visible` (geometry, not a
    /// measurement), so a full-screen toggle moves the mask and the credit, never the lines.
    @ViewBuilder
    func creditBelow<C: View>(_ credit: C, shown: Bool, size: PaneSize) -> some View {
        if shown {
            ZStack(alignment: .top) {
                mask {
                    // The lines have run out where the credit begins, whatever its type size: the mask is laid out with it.
                    VStack(spacing: 0) {
                        Color.black   // token-lint: allow soft edge mask
                        PaneEdge(rising: false)
                            .frame(height: LyricsMetric.creditFade)
                        credit.modifier(LyricsCreditPlace()).hidden()
                    }
                    .frame(height: size.visible)
                    .frame(maxHeight: .infinity, alignment: .top)
                }
                Color.clear
                    .frame(height: size.visible)
                    .overlay(alignment: .bottom) { credit.modifier(LyricsCreditPlace()) }
                    .allowsHitTesting(false)
            }
        } else {
            self
        }
    }
}

/// The lines run out softly under the head row.
private struct LyricsTopEdge: ViewModifier {
    @Environment(\.lyricsEdge) private var edge
    @Environment(\.lyricsClear) private var clear

    func body(content: Content) -> some View {
        content.mask {
            VStack(spacing: 0) {
                Color.clear.frame(height: clear)
                PaneEdge(rising: true).frame(height: edge - clear)
                Color.black   // token-lint: allow soft edge mask
            }
        }
    }
}

/// Where the credit stands: at the very bottom of the pane, clear of the lines above and the seek bar below.
private struct LyricsCreditPlace: ViewModifier {
    func body(content: Content) -> some View {
        content.padding(.vertical, SwiftlyTokens.Spacing.sm)
    }
}

extension LyricsPart {
    /// "Text von LrcLib" stands under the lines. The pane then brings its own soft lower edge (`PaneMask`).
    var credited: Bool {
        guard state == .synced || state == .plain else { return false }
        #if DEBUG
        if UserDefaults.standard.bool(forKey: "MusicProofCredit") { return true }
        #endif
        return source == .lrcLib
    }
}

/// How the lines stand (template) and how the text follows the song.
fileprivate enum LyricsMetric {
    static let side: CGFloat = 28                          // token-lint: allow template: margin of the player's page
    static let size: CGFloat = 26                          // token-lint: allow template: synced line
    static let bigEdge: CGFloat = 48                       // token-lint: allow one line of the iPad's big player
    static let lineHeight: CGFloat = 1.28                  // token-lint: allow template: line height, as a share of the size
    static let gapShare: CGFloat = 0.86                    // token-lint: allow design 25.12.: a new line stands clearly further away than a wrapped one, as a share of the size
    static let pauseShare: CGFloat = 0.75                  // token-lint: allow template: empty line, as a share of the size
    static let sung: Double = 0.5                          // token-lint: allow template: sung lines
    static let coming: Double = 0.62                       // token-lint: allow template: coming lines
    static let quietSung: Double = 0.4                     // token-lint: allow sung lines in the Mac's column
    static let quietComing: Double = 0.5                   // token-lint: allow coming lines in the Mac's column
    static let plain: Double = 0.9                         // token-lint: allow template: text without times
    /// Where the current line rests, as a share of the pane's height (the upper third).
    static let rest: CGFloat = 0.33                        // token-lint: allow a third of the pane
    /// How long a scroll by the finger pauses the following.
    static let pause: TimeInterval = 4                     // token-lint: allow follow pause
    /// How long the skeleton waits for an answer before the pane gives up.
    static let patience: TimeInterval = 12                 // token-lint: allow lyrics load timeout
    /// Room under the last line of a text without times: the credit with its gaps and the soft edge above it.
    static let creditBand: CGFloat = 84                    // token-lint: allow credit band under the lines
    /// Over how much the lines run out above the credit.
    static let creditFade: CGFloat = 40                    // token-lint: allow soft edge above the credit

    /// Extra space between the wrapped lines of one verse (the typeface itself brings about 1.21).
    static func leading(_ size: CGFloat) -> CGFloat { size * (lineHeight - 1.21) }   // token-lint: allow own line height of the typeface
}

extension EnvironmentValues {
    /// The type size of a synced line.
    @Entry fileprivate var lyricsSize: CGFloat = 26   // token-lint: allow LyricsMetric.size
    @Entry fileprivate var lyricsQuiet = false
    /// How high the lines run out under the head row.
    @Entry fileprivate var lyricsEdge: CGFloat = 28   // token-lint: allow PaneEdge.top
    /// Above it no line shows at all.
    @Entry fileprivate var lyricsClear: CGFloat = 0
}

/// The identity of the way back to the lit line: every scroll of the finger starts its pause anew.
private struct LyricsReturn: Equatable {
    let touched: Date?
    let held: Bool
}

private struct SyncedLyrics: View {
    let lines: [LyricsLine]
    let current: Int?
    let active: Bool
    let full: Bool
    /// The pane's laid-out height and the part of it that is seen (`PaneSize`): both come from the sheet's geometry,
    /// nothing is measured, so no first guess and no relayout of the lines while the pane grows to full screen.
    let size: PaneSize
    var credit: AnyView?
    var head: PaneHead?
    let seek: (Int) -> Void
    @Environment(\.lyricsSize) private var type
    @Environment(\.lyricsEdge) private var edge
    @Environment(\.lyricsQuiet) private var quiet

    @State private var touched: Date?
    /// A finger is on the lines, or their throw still runs.
    @State private var held = false
    /// Counts the pauses that ran out: the way back then reads the line that is lit at that moment.
    @State private var returns = 0

    /// Where the lit line rests: a third of the SEEN height, as a share of the scroll view's full height.
    private var rest: UnitPoint { UnitPoint(x: 0, y: LyricsMetric.rest * size.visible / max(size.height, 1)) }

    var body: some View {
        #if DEBUG
        let _ = LyricsBodyCount.hostBody()
        #endif
        ScrollViewReader { reader in
            ScrollView {
                // Lazy: a song has 60 to 100 lines and only a screen of them is laid out; `scrollTo` still finds every id.
                LazyVStack(alignment: .leading, spacing: type * LyricsMetric.gapShare) {
                    head?.view
                    ForEach(lines.indices, id: \.self) { i in
                        line(i)
                            .padding(.horizontal, LyricsMetric.side)
                    }
                    credit
                }
                .padding(.top, head == nil ? edge : 0)
                // So the last lines can still come up to the resting place (the seen part ends at `visible`).
                .padding(.bottom, max(size.height - LyricsMetric.rest * size.visible, 0))
                // The lit line changes by opacity alone.
                .animation(active ? SwiftlyMotion.animation(.select, reduceMotion: Theme.motionReduced) : nil, value: current)
                // The padding of the full-screen toggle switches in one step: animated, every line would
                // be laid out again on every frame of the sheet's grow.
                .transaction(value: full) { $0.animation = nil }
            }
            .scrollIndicators(.hidden)
            .onScrollPhaseChange { old, new in
                // `.animating` is the pane's own following, not the finger's.
                held = new != .idle && new != .animating
                // The pause counts from the end of the scroll; a mere touch (`.tracking`) starts none.
                if new == .interacting || old == .interacting || old == .decelerating { touched = Date() }
            }
            .onChange(of: current) { _, new in
                #if DEBUG
                LyricsBodyCount.currentChanged(new)
                #endif
                guard let new else { return }
                // Hidden (the queue or the cover in front): stand on the line without a motion, so the lazy rows around it
                // are built one at a time while nobody looks, not all at once in the first frame of the swap.
                guard active else { standStill(reader); return }
                if held { return }
                if let touched, Date().timeIntervalSince(touched) < LyricsMetric.pause { return }
                if !Theme.motionReduced { SwiftlyFullRate.hold(for: 0.5) }
                withAnimation(Theme.motionReduced ? nil : SwiftlyMotion.emphasized) {
                    reader.scrollTo(new, anchor: rest)
                }
            }
            .onAppear {
                if let current { reader.scrollTo(current, anchor: rest) }
            }
            // After a scroll of the finger the text comes back by itself once the pause is over, not only with the next line
            // (after the last line there is none).
            .task(id: LyricsReturn(touched: touched, held: held)) {
                guard touched != nil, !held else { return }
                try? await Task.sleep(for: .seconds(LyricsMetric.pause))
                if !Task.isCancelled { touched = nil; returns += 1 }
            }
            .onChange(of: returns) {
                guard active, !held, let current else { return }
                if !Theme.motionReduced { SwiftlyFullRate.hold(for: 0.5) }
                withAnimation(Theme.motionReduced ? nil : SwiftlyMotion.emphasized) { reader.scrollTo(current, anchor: rest) }
            }
            // The pane was off screen while the song went on: stand on the current line before it shows, no scroll to watch.
            .onChange(of: active) { _, on in
                guard on else { return }
                standStill(reader)
            }
            // Full screen on or off: the lit line glides to its new resting place with the rest of the page.
            .onChange(of: full) { _, _ in
                guard active, let current else { return }
                guard !Theme.motionReduced else { standStill(reader); return }
                SwiftlyFullRate.hold(for: 0.5)
                withAnimation(Motion.change) { reader.scrollTo(current, anchor: rest) }
            }
        }
    }

    private func standStill(_ reader: ScrollViewProxy) {
        guard let current else { return }
        var plain = Transaction(animation: nil)
        plain.disablesAnimations = true
        withTransaction(plain) { reader.scrollTo(current, anchor: rest) }
    }

    /// How bright line `i` stands: the current one full, the sung and the coming ones dimmed.
    private func level(_ i: Int) -> Double {
        let sung = quiet ? LyricsMetric.quietSung : LyricsMetric.sung, coming = quiet ? LyricsMetric.quietComing : LyricsMetric.coming
        return current == nil ? coming : i == current ? 1 : (i < (current ?? 0) ? sung : coming)
    }

    private func line(_ i: Int) -> some View {
        LyricLine(index: i, text: lines[i].text, level: level(i), isCurrent: i == current) { index in
            touched = nil
            held = false
            SwiftlyHaptics.tap(.light)   // a jump is felt, as in the Player
            seek(index)
        }
        .equatable()
    }
}

/// **One synced line.** Its inputs are plain values and `==` ignores the tap closure, so a change of the lit line
/// re-evaluates only the two lines whose level changed, not all of them (a song has 60 to 100).
private struct LyricLine: View, Equatable {
    let index: Int
    let text: String
    let level: Double
    let isCurrent: Bool
    let tap: (Int) -> Void
    @Environment(\.lyricsSize) private var type

    nonisolated static func == (a: LyricLine, b: LyricLine) -> Bool {
        a.index == b.index && a.text == b.text && a.level == b.level && a.isCurrent == b.isCurrent
    }

    var body: some View {
        #if DEBUG
        let _ = LyricsBodyCount.lineBody(index)
        #endif
        let blank = text.allSatisfy(\.isWhitespace)
        Button {
            tap(index)
        } label: {
            Text(verbatim: blank ? " " : text)
                .growing(type, .bold)
                .lineSpacing(LyricsMetric.leading(type))
                .foregroundStyle(PlayerInk.white)
                .opacity(level)
                .multilineTextAlignment(.leading)
                .frame(maxWidth: .infinity, alignment: .leading)
                .frame(height: blank ? type * LyricsMetric.pauseShare : nil)   // a pause between verses
                .contentShape(Rectangle())
        }
        .buttonStyle(Theme.PressButton())
        .id(index)
        .accessibilityIdentifier("lyrics-line")
        .accessibilityAddTraits(isCurrent ? .isSelected : [])
        .accessibilityHidden(blank)
    }
}

private struct PlainLyrics: View {
    let lines: [LyricsLine]
    var wide = false
    var credit: AnyView?
    /// How much of the pane lies behind the controls.
    var below: CGFloat = 0
    var head: PaneHead?
    @Environment(\.lyricsSize) private var synced
    @Environment(\.lyricsEdge) private var edge
    @Environment(\.lyricsQuiet) private var quiet
    /// As large and as bold as a text with times: it only does not run along.
    private var type: CGFloat { synced }

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: type * LyricsMetric.gapShare) {
                head?.view
                ForEach(lines.indices, id: \.self) { i in
                    if lines[i].text.allSatisfy(\.isWhitespace) {
                        Color.clear.frame(height: type * LyricsMetric.pauseShare)   // a pause between verses
                    } else {
                        Text(verbatim: lines[i].text)
                            .growing(type, .bold)
                            .lineSpacing(LyricsMetric.leading(type))
                            .foregroundStyle(PlayerInk.white.opacity(quiet ? LyricsMetric.plain : 1))
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
                .padding(.horizontal, LyricsMetric.side)
                credit
            }
            .padding(.top, head == nil ? edge : 0)
            .padding(.bottom, below + LyricsMetric.creditBand)   // the last line comes up over the credit and the soft edge
        }
        .scrollIndicators(.hidden)
    }
}

/// Four quiet bars of the size of lines while the lyrics are on their way (final size, no jump when they arrive).
private struct LyricsSkeleton: View {
    /// Two lines to a verse, and nothing for the first 300 ms.
    var wide = false
    @Environment(\.lyricsSize) private var type
    @Environment(\.lyricsEdge) private var edge
    @State private var waited = false
    private static let widths: [CGFloat] = [0.7, 0.5, 0.78, 0.4]   // token-lint: allow placeholder widths
    private static let pairs: [(CGFloat, CGFloat)] = [(0.78, 0.92), (0.67, 0.97), (0.86, 0.6)]   // token-lint: allow template: placeholder widths
    private static let bar: CGFloat = 0.6   // token-lint: allow template: bar inside a line's height

    var body: some View {
        if wide { verses } else { single }
    }

    private var verses: some View {
        VStack(alignment: .leading, spacing: type * LyricsMetric.gapShare) {
            ForEach(Self.pairs.indices, id: \.self) { i in
                VStack(alignment: .leading, spacing: 0) {
                    line(Self.pairs[i].0)
                    line(Self.pairs[i].1)
                }
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, LyricsMetric.side)
        .padding(.top, edge)
        .opacity(waited ? 1 : 0)
        .animation(Theme.reveal, value: waited)
        .task {
            try? await Task.sleep(for: .milliseconds(300))
            if !Task.isCancelled { waited = true }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("Lädt"))
    }

    private func line(_ share: CGFloat) -> some View {
        GeometryReader { g in
            RoundedRectangle(cornerRadius: Theme.cornerSmall, style: .continuous)
                .fill(PlayerInk.white.opacity(0.12))   // token-lint: allow placeholder on the player's ground
                .frame(width: g.size.width * share, height: type * Self.bar)
                .frame(maxHeight: .infinity)
        }
        .frame(height: type * LyricsMetric.lineHeight)
    }

    private var single: some View {
        VStack(alignment: .leading, spacing: LyricsMetric.size * LyricsMetric.gapShare) {
            ForEach(Self.widths.indices, id: \.self) { i in
                GeometryReader { g in
                    RoundedRectangle(cornerRadius: Theme.cornerSmall, style: .continuous)
                        .fill(PlayerInk.white.opacity(0.12))   // token-lint: allow placeholder on the player's ground
                        .frame(width: g.size.width * Self.widths[i])
                }
                .frame(height: LyricsMetric.size * LyricsMetric.lineHeight)
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, LyricsMetric.side)
        .padding(.top, edge)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("Lädt"))
    }
}
