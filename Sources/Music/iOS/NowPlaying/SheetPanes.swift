import SwiftlyDesign
import SwiftUI
import SwiftlyMusicCore

// Lyrics or queue instead of the big cover, on the same page: the cover shrinks to the place beside the title
// (`SheetCoverFlight`), title, artist, heart and "…" fly with it (`HeadFlight.swift`), the pane fades in below. Everything
// is placed from the same `head` number, frame by frame, so it moves as one, and a tap in the middle of the
// motion turns it round. Seek bar, transport and bottom row never move.

/// Everything on the player's ground is pure white; quieter lines are the same white with less opacity (template).
enum PlayerInk {
    static let white = SwiftlyTokens.Colors.baseWhite.color
    /// Artist, times, "Leeren", second lines.
    static let quiet = SwiftlyTokens.Colors.baseWhite.color.opacity(0.75)   // token-lint: allow template: quiet text on the player's ground
    /// The app's icon set for the Player's buttons.
    @MainActor static let icon: SwiftlyPlayerIcon = { name, size in Image(icon: name, size: size) }
}

/// **Fades a layer in or out by `head`** (opacity and a small rise, no layout). `toward`: it belongs to the head
/// (0 = away, 1 = shown); otherwise it belongs to the cover view and leaves while the head comes in. `from`/`to`
/// is the stretch of `head` the fade runs over, so the new layer comes in only once the cover is on its way.
struct HeadFade: ViewModifier {
    let sheet: SheetState
    let toward: Bool
    let from: CGFloat
    let to: CGFloat
    var rise: CGFloat = 0

    func body(content: Content) -> some View {
        // A plain ramp over the stretch: a smoothstep was tried (08.12.) and made the middle of every fade 1.5 times
        // steeper (0.25 of the opacity in one 60 Hz frame); the straight ramp over a wide stretch keeps every frame's step
        // under 0.15 and the spring's own tail softens the end.
        let w = SheetMix.ramp(sheet.head, from: from, to: to)
        let shown = toward ? w : 1 - w
        let _ = SheetProbe.headFade(from: from, shown: shown, rise: (1 - shown) * rise)
        content
            .opacity(shown)
            .offset(y: (1 - shown) * rise)
    }
}

/// **The timing of the swap** on the one `head` number (one spring drives it, so the way back is the same backwards): the
/// cover and the head travel over the whole way, the pane fades in once they are on their way. The spring covers the first
/// half of `head` in about a third of its time and creeps over the last tenth, so a stretch near 0 is short in frames.
enum HeadChoreo {
    static let paneFrom: CGFloat = 0.4  // token-lint: allow choreography table
    static let paneTo: CGFloat = 0.95   // token-lint: allow choreography table
}

/// The small cover's touch area is empty; the cover that lies under it shows the press.
private struct CoverHold: ButtonStyle {
    let sheet: SheetState

    func makeBody(configuration: Configuration) -> some View {
        configuration.label.onChange(of: configuration.isPressed) { _, held in sheet.coverHeld = held }
    }
}

/// **The header of the player on the phone**: close and "…". It belongs to
/// what never moves; lyrics and queue come and go below it.
struct PlayerHeader: View {
    let sheet: SheetState
    let now: NowPlayingSource
    let geo: SheetGeometry
    let more: () -> Void

    static let top: CGFloat = 4                       // token-lint: allow template: header under the sheet's top edge
    static let height = SwiftlyTokens.Size.controlHeight
    private static let glyph: CGFloat = 22            // token-lint: allow template: close and "…"
    private static let fromEdge: CGFloat = 17         // token-lint: allow template: middle of the glyphs 39 from the screen's edge

    var body: some View {
        HStack(spacing: SwiftlyTokens.Spacing.sm) {
            button("chevron.down", Text("Schließen")) { sheet.send(.close) }
            Spacer(minLength: 0)
            button("ellipsis", Text("Mehr"), action: more)
        }
        .padding(.horizontal, Self.fromEdge)
        .dynamicTypeSize(...playerTextCap)
    }

    private func button(_ symbol: String, _ label: Text, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(icon: symbol, size: Self.glyph)
                .font(.app(size: Self.glyph))
                .foregroundStyle(PlayerInk.white)
                .frame(width: Self.height, height: Self.height)
                .contentShape(Rectangle())
        }
        .buttonStyle(Theme.PressButton())
        .accessibilityLabel(label)
    }
}

/// **Title, artist, plus and "…"** (on the phone "…" stands in the header): one set for the whole page. Under the big cover, or beside the small one while lyrics or
/// the queue show. The title opens the album and an artist their page (several: the sheet "Künstler"); while the lyrics
/// show, a tap on the lines gives the text the whole height. A tap on the small cover goes back to the big one.
struct PlayerHead: View {
    let sheet: SheetState
    let now: NowPlayingSource
    let geo: SheetGeometry
    let fullOn: Bool
    let toggleFull: () -> Void
    let more: () -> Void
    @Environment(\.musicPush) private var push

    private static let target = SwiftlyTokens.Size.controlHeight
    private static let glyph: CGFloat = 22              // token-lint: allow template: heart and "…"
    private var linesTrail: CGFloat { geo.header ? 56 : 96 }       // token-lint: allow template: title keeps clear of the buttons
    private static let coverGap: CGFloat = 14           // token-lint: allow template: small cover to title
    private static let inner: CGFloat = 55              // token-lint: allow template: middle of the left button to the right margin
    private static let moreFromEdge: CGFloat = 11       // token-lint: allow template: middle of "…" to the right margin
    private static let artistDrop: CGFloat = 32         // token-lint: allow template: title to artist, big
    private static let artistDropSmall: CGFloat = 23    // token-lint: allow template: title to artist, small
    private static let titleInHead: CGFloat = 8         // token-lint: allow template: small cover's top to the title
    private static let aloneInHead: CGFloat = 19        // token-lint: allow title without an artist, middle of the small cover
    private static let aloneBig: CGFloat = 14           // token-lint: allow template: title without an artist
    private static let buttonsBig: CGFloat = 29         // token-lint: allow template: middle of the buttons in the title row

    /// The head stands beside the small cover. In landscape (iPad) the cover stays, so the head does too.
    private var beside: Bool { sheet.pane != .player && !geo.landscape }
    private var left: CGFloat { geo.column.minX }
    private var headTop: CGFloat { geo.headCover.minY - geo.full.minY }
    private var small: CGFloat { left + SheetGeometry.headCoverSide + Self.coverGap }
    private var width: CGFloat { geo.column.width - linesTrail }
    private var smallWidth: CGFloat { width - (small - left) + Self.lineSlack }
    private static let lineSlack: CGFloat = 20          // token-lint: allow template: the small lines run closer to the heart

    /// The small sizes as shares of the large ones: title 24 to 17, artist 17 to 15.
    private static let titleShrink: CGFloat = 17 / 24     // token-lint: allow template: title under and beside the cover
    private static let artistShrink: CGFloat = 15 / 17    // token-lint: allow template: artist under and beside the cover
    private static let titleHeight: CGFloat = 30          // token-lint: allow template: title line
    private static let artistHeight: CGFloat = 22         // token-lint: allow template: artist line

    var body: some View {
        let _ = SheetProbe.body("PlayerHead")
        // Reduce Motion: nothing flies, the two places cross-fade, each standing where it belongs.
        let fades = Theme.motionReduced && !geo.landscape
        let head = HeadPosition(sheet: sheet, fixed: geo.landscape ? 0 : fades ? (beside ? 1 : 0) : nil)
        ZStack(alignment: .topLeading) {
            if beside {
                Button { sheet.coverHeld = false; sheet.send(.pane(.player)) } label: {
                    Color.clear
                        .frame(width: SheetGeometry.headCoverSide, height: SheetGeometry.headCoverSide)
                        .contentShape(Rectangle())
                }
                .buttonStyle(CoverHold(sheet: sheet))
                .accessibilityLabel(Text("Cover zeigen"))
                .offset(x: left, y: headTop)
            }
            parts(head)
                .id(fades && beside)
                .transition(.opacity)
        }
        .animation(fades ? SwiftlyMotion.reducedFade : nil, value: beside)
        .dynamicTypeSize(...playerTextCap)
    }

    /// Title, artist, heart and "…", each on its way between the two places.
    private func parts(_ head: HeadPosition) -> some View {
        let alone = now.artist.isEmpty
        return ZStack(alignment: .topLeading) {
            line(now.titleLine, text: now.title, id: "player-album", hint: Text("Öffnet das Album"), color: PlayerInk.white,
                 type: type(24, .bold, height: Self.titleHeight, shrink: Self.titleShrink),   // token-lint: allow template: title under the cover
                 head: head,
                 way: way(large: geo.rows.infoTop + (alone ? Self.aloneBig : 0), small: headTop + (alone ? Self.aloneInHead : Self.titleInHead),
                          height: Self.titleHeight, shrink: Self.titleShrink),
                 action: openAlbum)
                .accessibilityAddTraits(.isHeader)
            if !alone {
                line(now.artistLine, text: now.artist, id: "player-artist", hint: Text("Öffnet den Künstler"), color: PlayerInk.quiet,
                     type: type(17, .regular, height: Self.artistHeight, shrink: Self.artistShrink),   // token-lint: allow template: artist under the cover
                     head: head,
                     way: way(large: geo.rows.infoTop + Self.artistDrop, small: headTop + Self.titleInHead + Self.artistDropSmall,
                              height: Self.artistHeight, shrink: Self.artistShrink),
                     action: openArtist)
            }
            MusicPlusButton(id: now.id, on: now.isFavorite, disc: true) { now.toggleFavorite() }
                .modifier(buttonTravel(geo.header ? Self.moreFromEdge : Self.inner, head: head))
            if !geo.header {
                button(Text("Mehr"), action: more) { Self.image("ellipsis") }.modifier(buttonTravel(Self.moreFromEdge, head: head))
            }
        }
    }

    private func type(_ size: CGFloat, _ weight: Font.Weight, height: CGFloat, shrink: CGFloat) -> HeadType {
        HeadType(size: size, weight: weight, height: height, width: HeadWay.layoutWidth(large: width, small: smallWidth, shrink: shrink))
    }

    /// A line's way from its top under the big cover to its top beside the small one.
    private func way(large: CGFloat, small smallTop: CGFloat, height: CGFloat, shrink: CGFloat) -> HeadWay {
        HeadWay(large: CGPoint(x: left, y: large + height / 2), small: CGPoint(x: small, y: smallTop + height * shrink / 2), shrink: shrink)
    }

    private func buttonTravel(_ fromEdge: CGFloat, head: HeadPosition) -> HeadTravel {
        let x = geo.column.maxX - fromEdge - Self.target / 2
        return HeadTravel(head: head, way: HeadWay(large: CGPoint(x: x, y: geo.rows.infoTop + Self.buttonsBig),
                                                   small: CGPoint(x: x, y: headTop + SheetGeometry.headCoverSide / 2)), height: Self.target)
    }

    // MARK: Lines

    /// One of the two lines, fading to the next song's words at its place. Without anywhere to go it is plain text and
    /// lets a pull on the player through.
    private func line(_ value: SongLine, text: String, id: String, hint: Text, color: Color, type: HeadType,
                      head: HeadPosition, way: HeadWay, action: (() -> Void)?) -> some View {
        let tap = sheet.pane == .lyrics && !geo.landscape ? toggleFull : action
        return Button { tap?() } label: {
            SongFade(value: value, alignment: .topLeading, opaque: { _ in false }) { shown in
                HeadLine(text: shown.id == now.id ? text : shown.text, type: type, color: color, head: head, way: way)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(Theme.PressButton(.wide))
        .allowsHitTesting(tap != nil)
        .accessibilityLabel(Text(verbatim: text))
        .accessibilityRemoveTraits(tap == nil ? .isButton : [])
        .accessibilityIdentifier(id)
        .accessibilityHint(tap == nil ? Text(verbatim: "") : sheet.pane == .lyrics
            ? (fullOn ? Text("Songtext verkleinern") : Text("Songtext vergrößern")) : hint)
        .modifier(HeadTravel(head: head, way: way, height: type.height))
    }

    private var openAlbum: (() -> Void)? {
        now.albumId.map { id in { leave(.album(id: id)) } }
    }

    private var openArtist: (() -> Void)? {
        if !ArtistPick.reachable(now.artists).isEmpty {
            return { ArtistPick.open(now.artists) { leave(.artist(id: $0)) } }
        }
        return now.artistId.map { id in { leave(.artist(id: id)) } }
    }

    /// The page opens once the player is down: pushed while it still moved, the page made the mini player jump.
    private func leave(_ route: MusicRoute) {
        sheet.send(.close)
        sheet.whenClosed { push(route) }
    }

    // MARK: Buttons

    private static func image(_ name: String) -> some View {
        Image(icon: name, size: glyph).font(.app(size: glyph)).foregroundStyle(PlayerInk.white)
    }

    private func button<Glyph: View>(_ label: Text, action: @escaping () -> Void, @ViewBuilder glyph: () -> Glyph) -> some View {
        Button(action: action) {
            glyph()
                .frame(width: Self.target, height: Self.target)
                .contentShape(Rectangle())
        }
        .buttonStyle(Theme.PressButton())
        .accessibilityLabel(label)
    }
}

/// **How tall a pane is laid out and how much of it is seen.** `height` is the full-screen height and never changes
/// while the sheet is open; `visible` is the part above the seek bar, or all of it for full-screen lyrics. Only the
/// pane's mask moves with `visible` (one gradient), never the lines' layout.
struct PaneSize: Equatable {
    var height: CGFloat
    var visible: CGFloat
}

/// **What scrolls with a pane's lines over the first of them** (the Mac's column): how high it is, and over how much of the pane's
/// top the lines run out: nothing shows down to `clear`, everything from `fade` on.
struct PaneHead {
    let height: CGFloat
    let clear: CGFloat
    let fade: CGFloat
    let view: AnyView
}

/// **The pane under the head row**: lyrics and queue are built once the sheet rests open (`SheetState.warmPanes`) and only
/// fade against each other (they are never built in a swap). The bottom runs out softly; the top edge is each pane's own.
struct PaneHost: View {
    let sheet: SheetState
    let now: NowPlayingSource
    var fullLyrics = false
    /// The queue always sees the normal part; the lyrics see `size.visible`.
    var size = PaneSize(height: 600, visible: 600)   // token-lint: allow default for previews only
    var normalVisible: CGFloat = 600                  // token-lint: allow default for previews only
    /// The lower edge of the head at its two places, counted from the pane's top (`PaneMask`).
    var headBelow: (large: CGFloat, small: CGFloat)?
    /// The phone: the pane goes on behind the controls.
    var run: PaneRun?

    /// The pane that was left a moment ago: it stays seen until its fade-out is over, then it only stands built and
    /// invisible (opacity 0, not hit, not read out). Lyrics follow the song when they come back (`onAppear`), the queue
    /// starts at its running song.
    @State private var leaving: SheetState.Pane?
    /// The pane before the last change (read while the new one is drawn).
    @State private var came: SheetState.Pane = .player

    var body: some View {
        let pane = sheet.pane
        let _ = SheetProbe.body("PaneHost")
        // A built pane stands in the tree all the time; only the live one (chosen, or still fading out) is seen.
        // `sheet.warming`: during the sheet's warm-up both panes are `active` once, so their first change (and SwiftUI's
        // first comparison of their values) happens while the sheet rests, not inside the first tap's frame.
        let lyricsLive = pane == .lyrics || leaving == .lyrics
        let queueLive = pane == .queue || leaving == .queue
        ZStack(alignment: .top) {
            if sheet.lyricsBuilt {
                lyrics(active: pane == .lyrics || sheet.warming)
                    .opacity(lyricsLive && pane != .queue ? 1 : 0)
                    .allowsHitTesting(pane == .lyrics)
                    .accessibilityHidden(pane != .lyrics)
            }
            if sheet.queueBuilt {
                QueuePane(now: now, active: pane == .queue || sheet.warming, below: run.map { $0.height - $0.seek } ?? 0)
                    .frame(height: run?.height ?? normalVisible, alignment: .top)
                    .opacity(queueLive && pane != .lyrics ? 1 : 0)
                    .allowsHitTesting(pane == .queue)
                    .accessibilityHidden(pane != .queue)
            }
        }
        // Only a swap between lyrics and queue fades on its own clock; to and from the cover `head` alone fades the pane.
        .animation(pane != .player && came != .player ? SwiftlyMotion.animation(.select, reduceMotion: Theme.motionReduced) : nil, value: pane)
        .onChange(of: pane) { old, new in leaving = old; came = new }
        .task(id: pane) {
            guard leaving != nil else { return }
            try? await Task.sleep(for: .milliseconds(300))   // the swap takes 0.2 s
            if !Task.isCancelled { SheetProbe.mark("leaving cleared"); leaving = nil }
        }
        .frame(height: size.height, alignment: .top)
        // The soft bottom edge stands at the seen height: the only thing that moves when the lyrics go full screen. The top
        // follows the flying head.
        .mask {
            PaneMask(sheet: sheet, below: headBelow, visible: size.visible, bottom: pane == .lyrics && now.lyrics.credited ? 0 : PaneEdge.bottom, run: run)
        }
        // Below the seen part the seek bar and the transport take the touches, not the hidden lines.
        .contentShape(PaneHitArea(height: size.visible))
    }
}

extension PaneHost {
    fileprivate func lyrics(active: Bool) -> some View {
        LyricsPane(now: now, active: active, full: fullLyrics, size: size, runs: run != nil)
    }
}

/// The hit area of the pane host: its width, the seen height (not animatable on purpose: a hit area jumps for free).
private struct PaneHitArea: Shape {
    let height: CGFloat
    func path(in rect: CGRect) -> Path { Path(CGRect(x: rect.minX, y: rect.minY, width: rect.width, height: min(height, rect.height))) }
}

/// **The soft top and bottom edge of lyrics and queue.** A plain two-colour gradient ends with a kink in its slope,
/// and the eye reads that kink as a line where the fade stops. This one follows a
/// smoothstep curve, so the slope runs out to zero at both ends, and it is longer than before (14 and 36 pt).
struct PaneEdge: View {
    let rising: Bool
    static let top: CGFloat = 28       // token-lint: allow soft edge of the panes, no token yet
    static let bottom: CGFloat = 56    // token-lint: allow soft edge of the panes, no token yet

    /// Opacity of the mask at `t` (0 at the pane's edge, 1 inside): smoothstep.
    static func opacity(at t: Double) -> Double {
        let x = min(max(t, 0), 1)
        return x * x * (3 - 2 * x)
    }

    var body: some View {
        let steps = 8
        let stops = (0 ... steps).map { i -> Gradient.Stop in
            let t = Double(i) / Double(steps)
            return .init(color: .black.opacity(Self.opacity(at: rising ? t : 1 - t)), location: t)   // token-lint: allow soft edge mask
        }
        LinearGradient(stops: stops, startPoint: .top, endPoint: .bottom)
    }
}

/// **A pane that has nothing to list** (no lyrics, not loaded, an empty queue): glyph, title, one sentence, at most one button.
struct PaneStatus: View {
    var glyph: String?
    let title: Text
    var text: Text?
    var button: (title: Text, action: () -> Void)?
    /// From the pane's top to the first line; less on a short phone.
    var above: CGFloat = 111   // token-lint: allow template: pane's top to the glyph

    private static let glyphSize: CGFloat = 34     // token-lint: allow template: glyph of an empty pane
    private static let textWidth: CGFloat = 300    // token-lint: allow template: sentence of an empty pane
    private static let below: CGFloat = 40         // token-lint: allow the button stays clear of the pane's soft bottom edge

    var body: some View {
        VStack(spacing: 0) {
            Color.clear.frame(maxHeight: above).layoutPriority(1)
            if let glyph {
                Image(icon: glyph, size: Self.glyphSize)
                    .font(.app(size: Self.glyphSize))
                    .foregroundStyle(PlayerInk.white.opacity(0.8))   // token-lint: allow template: glyph of an empty pane
                    .frame(height: Self.glyphSize)
                    .padding(.bottom, 15)   // token-lint: allow template: glyph to title
                    .accessibilityHidden(true)
            }
            title
                .growing(20, .semibold)   // token-lint: allow template: title of an empty pane
                .foregroundStyle(PlayerInk.white)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityAddTraits(.isHeader)
            if let text {
                text
                    .growing(15)   // token-lint: allow template: sentence of an empty pane
                    .foregroundStyle(PlayerInk.quiet)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.top, 6)   // token-lint: allow template: title to sentence
            }
            if let button {
                Button(action: button.action) {
                    button.title
                        .growing(15, .semibold)   // token-lint: allow template: button of an empty pane
                        .foregroundStyle(PlayerInk.white)
                        .frame(minHeight: SwiftlyTokens.Size.controlHeight)
                        .contentShape(Rectangle())
                }
                .buttonStyle(Theme.PressButton())
                .padding(.top, 6)   // token-lint: allow template: sentence to button, inside its touch height
            }
            Spacer(minLength: Self.below)
        }
        .multilineTextAlignment(.center)
        .frame(maxWidth: Self.textWidth)
        .frame(maxWidth: .infinity)
        .dynamicTypeSize(...playerTextCap)
    }
}

/// **An empty pane in one line** (iPad and Mac): the words in the middle of the pane, at most one button under them.
struct PaneLine: View {
    let title: Text
    var button: (title: Text, action: () -> Void)?

    var body: some View {
        VStack(spacing: SwiftlyTokens.Spacing.md) {
            title
                .growing(SwiftlyTokens.TypeScale.headingCategory.size, .semibold)
                .foregroundStyle(PlayerInk.white)
                .multilineTextAlignment(.center)
                .accessibilityAddTraits(.isHeader)
            if let button {
                Button(action: button.action) { button.title }
                    .buttonStyle(.secondary(stretches: false, size: .regular))
            }
        }
        .padding(.horizontal, SwiftlyTokens.Spacing.page)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .dynamicTypeSize(...playerTextCap)
    }
}
