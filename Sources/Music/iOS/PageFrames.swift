import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

// Music's page frame for the tab roots (Start, Bibliothek, Suche): the pinned header and the top glow. The frame owns
// this chrome (Werkzeuge/lint-frame.py); a page only says its title, what hangs under the title line and which picture
// colours the glow.

/// What every root page shares about its pinned header.
enum PageHeader {
    /// Space under the header before the first content (tiles, chips): template 126 = status bar 62, row 44, 12, 8.
    static let contentGap: CGFloat = SwiftlyTokens.Spacing.sm
    /// Room between the title row and what hangs under it (chips); a header without `below` has only its own 12 pt.
    static let rowBottom: CGFloat = SwiftlyTokens.Spacing.sm
    /// Further room above the chips themselves (template 126 for the first chip's top edge).
    static let chipsTop: CGFloat = SwiftlyTokens.Spacing.md
}

/// **The tab roots' frame, built like the Player's `TabPage` from the same shared parts**: the header is a safe-area inset
/// (`SwiftlyPageHeader`, big title left, profile circle right), it draws no glass of its own; behind it hangs the app's one
/// top veil (`PageTopVeil`), which comes up with the finger's first points.
private struct PinnedHeader<Below: View>: ViewModifier {
    let title: LocalizedStringKey
    /// The small picture the top glow takes its colour from (`lookGlow`: the supporter's look, or a weaker glow in the
    /// content's colour); nil draws none.
    let glow: URL?
    /// Tint keys of the covers the top glow takes its colour from instead (`CoverGlow`); empty: `glow` decides.
    var glowTints: [String] = []
    /// A fixed colour for the top glow instead (Search: the first genre tile's colour); nil: the tints or `glow` decide.
    var glowTone: Color? = nil
    /// A failed page: the look's faint red glow instead.
    var glowError = false
    let showsRow: Bool
    let below: Below
    /// Read only by the veil, so a scroll step never rebuilds the page.
    @State private var distance = ScrollDistance()
    /// How far the blur runs past the shade, in heights of the row under the title: soft down to the capsules' foot.
    private static var blurShare: CGFloat { 1.7 }
    /// The height of the row under the title (the capsules), nothing without one.
    @State private var belowHeight: CGFloat = 0
    @Environment(\.sectionActive) private var sectionActive
    @Environment(\.horizontalSizeClass) private var sizeClass
    private var side: CGFloat { Theme.margin(wide: Theme.isWide(sizeClass)) }

    /// The page gives its top glow a colour source.
    private var hasGlow: Bool { glow != nil || !glowTints.isEmpty || glowTone != nil }

    func body(content: Content) -> some View {
        content
            // Only the content steps back under the opening player; header, glow and bar stay still.
            .swiftlyRecedesForPlayer()
            // Winter's snow belongs to the page, as in the Player's `TabPage`: a page opened over it covers it, the way back
            // uncovers it, and it falls on under both and under the opening player.
            .snowFall(active: sectionActive)
            .pageBounce()
            .onScrollGeometryChange(for: CGFloat.self) {
                $0.contentOffset.y + $0.contentInsets.top
            } action: { _, new in
                distance.setDown(new, until: SwiftlyTokens.Backdrop.headerFullScroll)
            }
            .lookGlow(image: glowTints.isEmpty && glowTone == nil ? glow : nil, error: glowError)
            .environment(\.swiftlyPageOwnsErrorGlow, glowError)
            .modifier(CoverGlow(tintKeys: glowTints, tone: glowTone))
            .swiftlyTopEdgeIsOurs()
            // The veil hangs down over the capsules by their height, as over the chips of the Player's Live TV: without it the
            // rows of the list read through between them.
            .overlay(alignment: .top) {
                PageTopVeil(distance: distance)
                    .transformEnvironment(\.swiftlyTopVeilReach) { $0 += belowHeight }
                    .environment(\.swiftlyTopVeilBlurReach, belowHeight * Self.blurShare)
            }
            .safeAreaInset(edge: .top, spacing: 0) {
                SwiftlyPageHeader(.tab, scrolled: 0, away: false, glass: false, showsRow: showsRow,
                                  compact: SwiftlyHeaderCompact(Text(title)),
                                  leadingInset: side, trailingInset: side,
                                  rowBottom: showsRow && Below.self != EmptyView.self ? PageHeader.rowBottom : 0) {
                    SwiftlyHeaderTitle(Text(title))
                        .foregroundStyle(Theme.font)
                        .accessibilityAddTraits(.isHeader)
                } lead: {
                    EmptyView()
                } trail: {
                    AccountCircle()
                } below: {
                    // In a stack, so a row that goes away is measured too.
                    VStack(spacing: 0) { below }
                        .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { belowHeight = $0 }
                }
                // One surface: a tap beside the title never reaches the tile scrolled under it.
                .contentShape(Rectangle())
                // A check can see that the tab root asks for its top glow (Start and Bibliothek lost it once, unnoticed).
                .accessibilityElement(children: .contain)
                .accessibilityIdentifier(hasGlow ? "page-glow" : "page-plain")
            }
            .environment(\.swiftlyPageInFront, sectionActive)
            // Outside the header's inset: the bar the veil is measured against is the status bar alone.
            .swiftlyTopVeilMeasured()
    }
}

extension View {
    /// **A pushed page with a plain title** ("Alle", a genre, Geladene Musik …): the Player's subpage frame. The way back
    /// stands on its own row, the title under it travels with the finger and comes back small and centred. Put it on the
    /// scroll view.
    func musicSubpage(_ title: String, back: @escaping () -> Void) -> some View {
        swiftlyRecedesForPlayer()
            .pageBounce()
            .fadingUnderSubpageHeader(title: title, back: back)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
            .musicPushedChrome()
    }

    /// What every pushed page shares: no system bar, the swipe from the edge goes back.
    func musicPushedChrome() -> some View {
        toolbar(.hidden, for: .navigationBar)
            .background(MusicSwipeBack())
    }
}

/// The scroll distance of a pushed page. It lives in an observable box, not in the screen's `@State`: the screen's body
/// never reads it, so a scroll writes 120 times a second only into the small `DeepScrolled` views (header, wash) and not
/// into the whole page with all its rows (hitch measurement 2026-12-05).
@MainActor @Observable final class DeepScroll {
    /// The scroll distance, clamped to the range the header uses (see `trackDeepScroll`), so it stops changing after it.
    var y: CGFloat = 0
    /// The top inset of the scroll view (the pinned header), measured once: the page's wash sits in the scroll content and
    /// is lifted by it to the top of the screen.
    var inset: CGFloat = 0

    /// Past this the small title and the glass are full (title fade to its end, plus the title row's height).
    static var headerReach: CGFloat {
        SwiftlyTokens.Backdrop.headerCompactFrom + SwiftlyTokens.Backdrop.headerCompactSpan + 44   // token-lint: allow the title row's height on top of the compact fade
    }
}

/// What the deep page reads from its scroll view: the distance clamped to `0...reach` and the top inset.
private struct DeepScrollSample: Equatable {
    var y: CGFloat
    var inset: CGFloat
}

/// Reads a `DeepScroll` for its content only, clamped at the top (no negative values while the page bounces).
struct DeepScrolled<Content: View>: View {
    let scroll: DeepScroll
    @ViewBuilder let content: (CGFloat) -> Content
    var body: some View { content(max(scroll.y, 0)) }
}

extension View {
    /// Every page scrolls vertically with a bounce, even with three rows.
    /// The default only bounces when the content is taller than the screen; the page frames set this once for all pages.
    func pageBounce() -> some View { scrollBounceBehavior(.always, axes: .vertical) }

    /// Writes the page's scroll distance into `scroll` (see `DeepScroll`), clamped to `0...reach` (the range the header
    /// still changes in) and only when it changed, so a long scroll past it writes nothing. The default `reach` is the plain
    /// deep header's; the artist page passes the photo's height on top.
    func trackDeepScroll(_ scroll: DeepScroll, reach: CGFloat = DeepScroll.headerReach) -> some View {
        onScrollGeometryChange(for: DeepScrollSample.self) {
            DeepScrollSample(y: min(max($0.contentOffset.y + $0.contentInsets.top, 0), reach), inset: $0.contentInsets.top)
        } action: { _, new in
            if scroll.y != new.y { scroll.y = new.y }
            if scroll.inset != new.inset { scroll.inset = new.inset }
        }
        // Deep pages draw their own header blur; the system's top scroll edge effect would add a dark strip the zoom
        // portal never renders, so the page would jump darker when the zoom hands over.
        .heroEdgeFree()
    }

    /// The page's wash as the background of the scroll content, so it scrolls with the compositor and no main-thread write
    /// per frame moves it. Lifted by the scroll view's top inset to sit at the top of the screen as before; the colour
    /// `fill` continues above it so a pull-down bounce never shows the page ground.
    func deepWash<W: View>(_ scroll: DeepScroll, fill: Color, deep: Color, @ViewBuilder wash: () -> W) -> some View {
        modifier(DeepWashBackground(scroll: scroll, fill: fill, deep: deep, wash: wash()))
    }

    /// `deepPageHeader` that follows a `DeepScroll` without the screen reading it.
    func deepPageHeader<Trail: View>(title: String?, scroll: DeepScroll, back: @escaping () -> Void,
                                     @ViewBuilder trail: @escaping () -> Trail) -> some View {
        pageBounce().safeAreaInset(edge: .top, spacing: 0) {
            DeepScrolled(scroll: scroll) { DeepPageHeader(title: title, scrolled: $0, back: back, trail: trail) }
        }
    }

    /// Pins the tab root's header (title, account circle, `below`) to the top of a scroll view; the content scrolls under
    /// it. `glow` is the picture the page's top glow takes its colour from.
    func pinnedHeader<Below: View>(_ title: LocalizedStringKey, glow: URL? = nil, showsRow: Bool = true,
                                   @ViewBuilder below: () -> Below) -> some View {
        modifier(PinnedHeader(title: title, glow: glow, showsRow: showsRow, below: below()))
    }

    func pinnedHeader(_ title: LocalizedStringKey, glow: URL? = nil) -> some View {
        pinnedHeader(title, glow: glow) { EmptyView() }
    }

    /// The tab root's header over a state page; `error` gives the failed page's glow.
    func pinnedHeader(_ title: LocalizedStringKey, error: Bool) -> some View {
        modifier(PinnedHeader(title: title, glow: nil, glowError: error, showsRow: true, below: EmptyView()))
    }

    /// The tab root's header with the top glow in the colour of the covers under `glowTints` (see `CoverGlow`).
    func pinnedHeader(_ title: LocalizedStringKey, glowTints: [String]) -> some View {
        modifier(PinnedHeader(title: title, glow: nil, glowTints: glowTints, showsRow: true, below: EmptyView()))
    }

    /// The tab root's header with the top glow in one fixed colour (Search: the first genre tile's); nil draws none.
    func pinnedHeader<Below: View>(_ title: LocalizedStringKey, glowTone: Color?, @ViewBuilder below: () -> Below) -> some View {
        modifier(PinnedHeader(title: title, glow: nil, glowTone: glowTone, showsRow: true, below: below()))
    }
}

// MARK: - Deep pages (Album, Künstler, Playlist, Lieblingssongs)

/// **The header of a deep page is the Player's pushed `SwiftlyPageHeader`**: the way back and the page's own buttons stay pinned, the glass comes up with the scroll and
/// the page's name fades in as the small centred title. The big name stands in the page's head, so the header shows no
/// title row of its own (`showsRow: false`).
struct DeepPageHeader<Trail: View>: View {
    /// The page's name for the small title; `nil` while the page is not loaded.
    let title: String?
    /// How far the page has scrolled (the finger's path).
    let scrolled: CGFloat
    let back: () -> Void
    @ViewBuilder let trail: Trail

    var body: some View {
        SwiftlyPageHeader(.pushed, scrolled: scrolled, showsRow: false, stacked: true,
                          compact: title.map { SwiftlyHeaderCompact(Text(verbatim: $0)) },
                          leadingInset: Theme.edgeSpacing - PageGlassDisc.reach, trailingInset: Theme.edgeSpacing - PageGlassDisc.reach, bottom: 0) {
            EmptyView()
        } lead: {
            SwiftlyBackButton(surface: .glass, perform: back)
                .accessibilityIdentifier("page-back")
        } trail: {
            trail
        } below: {
            EmptyView()
        }
    }
}

extension View {
    /// Pins the deep page's header to the top of a scroll view; the content scrolls under its glass.
    func deepPageHeader<Trail: View>(title: String?, scrolled: CGFloat, back: @escaping () -> Void,
                                     @ViewBuilder trail: () -> Trail) -> some View {
        pageBounce().safeAreaInset(edge: .top, spacing: 0) {
            DeepPageHeader(title: title, scrolled: scrolled, back: back, trail: trail)
        }
    }
}

// MARK: - Top glow from the covers

/// **The top glow of a tab root in the colour of the covers it shows**. The colour is the core's tint of the cover (`CoverTintFeeder`), the same one the
/// cover's page, the mini player and the player take, so the glow matches the covers; the picture's hue histogram
/// (`lookGlow(image:)`, `ImageTone`) painted any small coloured patch at a fixed saturation. A look with a glow of its own
/// wins, as with `lookGlow`. Only this modifier reads the tints: a tint arriving re-runs it, not the page. A tint the core
/// knows is there on the first frame; one that arrives later fades in with the glow's own reveal.
struct CoverGlow: ViewModifier {
    let tintKeys: [String]
    /// A fixed colour instead of the covers' tints (the genre tiles' palette); it wins over `tintKeys`.
    var tone: Color? = nil
    private var draws: Bool { !tintKeys.isEmpty || tone != nil }
    /// Only the first 300 pt count, as `lookGlow`: by then the glow is gone.
    @State private var scrolled: CGFloat = 0

    /// No branch around `content`: the grid fills after the page appeared, and a branch would rebuild the scroll view.
    func body(content: Content) -> some View {
        content
            .onScrollGeometryChange(for: CGFloat.self) { geometry in
                !draws ? 0 : ((min(max(geometry.contentOffset.y + geometry.contentInsets.top, 0), 300) / 12).rounded() * 12)   // token-lint: allow as lookGlow, in 12 pt steps
            } action: { _, new in
                if new != scrolled { scrolled = new }
            }
            .background(alignment: .top) { layer }
    }

    @ViewBuilder private var layer: some View {
        if draws, LookStore.shared.palette.glow.opacity <= 0 {
            let tone = self.tone.map(Self.tone(of:)) ?? Self.tone(of: Self.strongest(tintKeys.map { CoverTintFeeder.shared.tint(for: $0) }))
            SwiftlyPageBackdrop(.home, scrolled: scrolled,
                                glow: SwiftlyBackdropGlow(tone: tone ?? Theme.reason,
                                                          strength: tone == nil ? 0 : SwiftlyTokens.Glow.content))
                .animation(Theme.motionReduced ? Theme.fadeReduced : Theme.toneCrossfade,
                           value: tone)
        }
    }

    /// The most colourful of the tints (the core's dominant chroma, already scaled down for grey covers); the first one wins
    /// a tie. `nil` while none is known.
    static func strongest(_ tints: [CoverTint?]) -> CoverTint? {
        tints.compactMap { $0 }.enumerated().max { ($0.element.chroma, -$0.offset) < ($1.element.chroma, -$1.offset) }?.element
    }

    /// The glow's colour: the cover's hue and saturation (from the album head's `headerTop`), at a glow's brightness, the
    /// saturation capped like the content glow's. A grey cover gives a near-white, quiet glow, not a loud hue.
    static func tone(of tint: CoverTint?) -> Color? {
        guard let tint else { return nil }
        let rgb = tint.headerTop
        return tone(of: Color(red: Double(rgb.r) / 255, green: Double(rgb.g) / 255, blue: Double(rgb.b) / 255))   // lint-components: allow data colour: the core's tint
    }

    /// The same for a fixed colour (a genre tile's): its hue and saturation at a glow's brightness.
    static func tone(of color: Color) -> Color {
        var hue: CGFloat = 0, saturation: CGFloat = 0, brightness: CGFloat = 0, alpha: CGFloat = 0
        UIColor(color).getHue(&hue, saturation: &saturation, brightness: &brightness, alpha: &alpha)
        // lint-components: allow data colour: the hue of the cover's tint, not a UI colour
        return Color(hue: Double(hue), saturation: Double(min(saturation, CoverTint.toneSaturationCap)), brightness: 1)
    }
}


extension View {
    /// A pull-down past the top shows a cheap strip above the view: the wash's own two tones, reversed so the colour at the
    /// seam is the wash's top colour and runs out upward (Apple Music's feel: the wash stays glued to the screen top, no
    /// seam). It is a plain gradient, never a second copy of the header (no mood loader, mesh, grain or photo).
    /// Beyond the strip lies the strip's last colour. Nothing is measured per frame.
    func mirroredAbove(top: Color, deep: Color) -> some View {
        background(alignment: .top) {
            let far = top.mix(with: deep, by: 0.43)   // token-lint: allow where the wash stands 200 pt down
            ZStack(alignment: .top) {
                far.frame(height: 800).offset(y: -1000)   // token-lint: allow bounce cover above the strip
                LinearGradient(colors: [far, top], startPoint: .top, endPoint: .bottom)
                    .frame(height: 200)   // token-lint: allow bounce strip height
                    .offset(y: -200)
            }
            .allowsHitTesting(false)
            .accessibilityHidden(true)
        }
    }
}

/// See `View.deepWash`. Reads only `scroll.inset`, which changes once, so the scroll itself re-runs nothing here.
struct DeepWashBackground<W: View>: ViewModifier {
    let scroll: DeepScroll
    let fill: Color
    let deep: Color
    let wash: W

    func body(content: Content) -> some View {
        content
            // The rows step back under the opening player, the wash behind them stands.
            .swiftlyRecedesForPlayer()
            .frame(maxWidth: .infinity)
            #if DEBUG
            .background { ProofOverscroll() }
            #endif
            .background(alignment: .top) {
                wash
                    .mirroredAbove(top: fill, deep: deep)
                    .offset(y: -scroll.inset)
            }
    }
}
