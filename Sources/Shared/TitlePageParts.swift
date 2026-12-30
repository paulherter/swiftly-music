import SwiftlyDesign
import SwiftUI

// The visible parts of a title page's head (header bar, header picture, its run-out), in a file of their own because
// Swiftly Music's content pages are the same page (`SeriesPageFrame`) without films.

/// What a title page's head may change. The defaults are the Player's film and series pages; Swiftly Music's square covers
/// set the rest.
struct TitleHeroLook {
    /// Height of the head picture on the phone.
    var height: CGFloat = Theme.heroHeightValue
    /// How far the title and everything below it reach up into the picture.
    var overlap: CGFloat = 0
    /// The picture the page's colour is read from; `nil`: the head picture itself. A tile's smaller size of the same
    /// cover is already loaded, so the colour stands sooner.
    var mood: URL? = nil
    /// A dark shade at the picture's top, so a white cover does not swallow the clock.
    var shade = false
    /// Drawn in the picture's place (four covers, a placeholder); it stretches and lags like the picture.
    var art: AnyView? = nil
    /// The page's colour where it does not come from the picture; the picture then needs no run-out.
    var ground: AnyView? = nil
    /// Name and lines in place of the title mark and the one line of facts.
    var headline: AnyView? = nil
    /// The whole head in the page's flow (a framed cover with its lines) in place of the picture across the width and the
    /// title over its foot. `height` then only says how far the page's colour is full.
    var framed: AnyView? = nil
    /// The scroll distance at which the big title has left; `nil`: from the picture's height.
    var titleGone: CGFloat? = nil
}

/// Header of a detail page: back arrow that becomes a blurred bar with title when
/// scrolling.
///
/// Before, content ran unchecked under time and battery while scrolling, and the
/// arrow floated over the text for no reason.
// no-navbar-ok: only the part is declared here; every page that draws it hides Apple's bar itself.
struct DetailHeader: View {
    @Environment(\.wide) private var wide
    @Environment(\.windowButtons) private var windowButtons
    @Environment(\.screenTopGap) private var screenTopGap
    let title: String
    /// How far it has scrolled. From `since` the bar is at full strength.
    let offset: CGFloat
    var since: CGFloat = Theme.heroHeightValue - SwiftlyPending.detailTitleHandover
    let back: () -> Void
    /// A button on the right, such as Edit. Without it, an empty field of 44 keeps the
    /// title centered between the edges.
    var right: AnyView? = nil
    private var strength: Double {
        guard since > 0 else { return 1 }
        // **Ramp of 40, not 70.** `ScrollDistance` stops at 240 and `since` is 200: over 70 the
        // strength topped out at 0.57, so the title stayed half transparent and read grey.
        return Double(min(max((offset - since) / SwiftlyPending.detailTitleRamp, 0), 1))
    }

    var body: some View {
        HStack(spacing: 0) {
            // **44, not 40.** The same arrow existed with two hit areas: `SubpageHeader`
            // with 44, here and in `PagesArrow` with 40. You don't see the difference, you
            // hit it: 40 is below Apple's minimum. The icon stays at 20.
            //
            // **On glass, like the player's X.** The arrow stands on the hero picture and was lost on bright
            // frames; it now sits in the same glass circle as the big player's buttons top right (one part).
            SwiftlyBackButton(surface: .glass, perform: back)
                #if SWIFTLY_MUSIC
                .accessibilityIdentifier("page-back")
                #endif

            // **The title comes when the hero image goes.**
            //
            // It was gone altogether for a while, with the reasoning "the same statement
            // twice, and one of them in motion". That holds for the page header, where the
            // large title **stays**; on a detail page it scrolls away, though, and then you
            // are in an episode list without knowing which series it belongs to. Feedback:
            // "the name of the series should be at the top, it's gone now, that's a
            // regression."
            //
            // Nor is it a double statement: it fades in only once the large title has left
            // the top of the screen, so the two are never visible together. The same strength
            // as the bar behind it, so carrier and content arrive together.
            Spacer(minLength: 0)

            // So the title is centered to the arrow and doesn't stick to its left: the same
            // space on the right that the arrow takes on the left.
            if let right { right } else { Color.clear.frame(width: SwiftlyTokens.Size.controlHeight, height: SwiftlyPending.hairline) }
        }
        // Both glass discs (back left, share right) stand on the content's margin: the 44 pt targets reach 2 pt past it.
        // The disc's edge on the page margin, the iPad's too: there it lines up with the search field's left edge on the
        // root pages.
        .padding(.horizontal, Theme.margin(wide: wide) - (SwiftlyTokens.Size.controlHeight - SwiftlyTokens.Size.playerGlass) / 2)
        // **Centred in the bar, the same small title as Start and every tab page** (`SwiftlyHeaderCompactLabel`): it sat
        // left next to the arrow, the one header whose title was not in the middle. Both sides keep the arrow's width free.
        .overlay {
            SwiftlyHeaderCompactLabel(compact: SwiftlyHeaderCompact(Text(verbatim: title)))
                .opacity(strength)
                // The overlay spans the bar's margin too, so the free width is margin + disc + a gap: with the disc alone a long
                // title ran into the back and share buttons on scroll.
                .padding(.horizontal, Theme.margin(wide: wide) - (SwiftlyTokens.Size.controlHeight - SwiftlyTokens.Size.playerGlass) / 2
                         + SwiftlyTokens.Size.controlHeight + SwiftlyTokens.Spacing.sm)
                .accessibilityHidden(true)
                .allowsHitTesting(false)
        }
        .padding(.top, screenTopGap + (windowButtons ? WindowButtons.height : 0))
        .padding(.bottom, SwiftlyTokens.Spacing.xs)
        // **The page's one top veil** (`SwiftlyTopVeil`), the same as on every other page: this header is the frame of
        // the title pages. Strength follows the title, which comes when the hero picture has gone.
        .background { SwiftlyTopVeil(strength: strength) }
        // The header stands directly under the system's bar, so its own inset is the bar.
        .swiftlyTopVeilMeasured()
    }
}

/// The detail header, which reads the scroll distance itself so the whole movie
/// or series page does not.
struct DetailHeaderReader<Right: View>: View {
    let title: String
    let distance: ScrollDistance
    var since: CGFloat = Theme.heroHeightValue - SwiftlyPending.detailTitleHandover
    let back: () -> Void
    /// What sits on the right in the bar; on most pages nothing.
    @ViewBuilder var right: () -> Right

    var body: some View {
        DetailHeader(title: title, offset: distance.value, since: since, back: back,
                   right: AnyView(right()))
    }
}

extension DetailHeaderReader where Right == EmptyView {
    init(title: String, distance: ScrollDistance, back: @escaping () -> Void) {
        self.init(title: title, distance: distance, back: back) { EmptyView() }
    }
}

/// Soft fade-out at the bottom edge of the hero image.
///
/// Before, the image met the dark surface below hard.
///
/// **From 130 to 190 points.** Title and subline sit about 70 points above the
/// bottom edge; at 130 only a good half of the coverage was there, and on light
/// posters the title stood almost bare on the image.
///
/// Higher **and** flatter: the start stays far below the old value so the gradient
/// doesn't eat half the image; it only begins earlier and reaches the text line
/// with more coverage.
struct HeroRunOut: View {
    /// **The header image whose color the fade-out takes on** (experiment
    /// `experiment-glas`). When set, it ends not in `reason` but in the mesh of the
    /// ``Stimmungsgrund``, exactly the crop that lies beneath at that spot. `nil`: as
    /// before.
    var image: URL? = nil
    /// The header image's BlurHash, the same one the page's ground gets: both show the colour from the same frame on.
    /// Without it the ground had its colour at once and the run-out none until the picture's own tones arrived, and the
    /// picture's lower edge stood as a line across the page for that time.
    var blur: String? = nil
    /// Height of the header image, so the crop is right.
    var since: CGFloat = Theme.heroHeightValue

    private static let height: CGFloat = 240
    private static let coverage: [(Double, Double)] = [
        (0, 0), (0.28, 0.32), (0.58, 0.56), (0.85, 0.78), (1, 1),
    ]

    var body: some View {
        LinearGradient(stops: Self.coverage.map {
            .init(color: Theme.reason.opacity($0.0), location: $0.1)
        }, startPoint: .top, endPoint: .bottom)
        .overlay(alignment: .top) {
            if let image {
                // The same steps, only in the image's mesh: opaque at the bottom and thus exactly
                // the background below.
                MoodLoader(url: image, blurHash: blur) { tones in
                    MoodReason.network(tones, since: since)
                        .offset(y: -(since - Self.height))
                        .frame(height: Self.height, alignment: .top)
                        .clipped()
                        .mask {
                            LinearGradient(stops: Self.coverage.map {
                                .init(color: .black.opacity($0.0), location: $0.1)
                            }, startPoint: .top, endPoint: .bottom)
                        }
                }
            }
        }
        .frame(height: Self.height)
        .allowsHitTesting(false)
    }
}

/// The top of a film's or series' page. On the phone: the header picture across the width with its run-out, the title
/// at its foot. On the iPad (design "Titel", iPad column): the picture only at the top right, 62 % of the width in
/// landscape and 80 % in portrait, 16:9, running out softly to the left and downward; the title and the text column
/// start at the picture's middle. Both use the same `HeroImage` (picture, memory, pull-down parallax); the page's colour
/// behind it is `SwiftlyPageBackdrop`, not drawn here.
struct TitleHeroTop<Title: View>: View {
    /// What of the head is drawn. A title page draws the picture behind its content and the title inside it, each in the
    /// other's place, so the content can step back under the player while the picture stays edge to edge.
    enum Part { case whole, picture, title }

    let url: URL?
    var blur: String? = nil
    var stand: [URL] = []
    var part: Part = .whole
    var look = TitleHeroLook()
    /// The title block (name and secondary line), with its own margins.
    @ViewBuilder var title: () -> Title
    /// Asked of the window (`\.wide`), not the device: in iPad Split View 1/3 the page is compact and gets the phone layout.
    @Environment(\.wide) private var wide
    @Environment(\.windowPortrait) private var windowPortrait

    var body: some View {
        if wide && SwiftlyDevice.current == .pad {
            VStack(alignment: .leading, spacing: 0) {
                // The text starts at the picture's middle: half of the picture's height, from the width alone.
                Color.clear
                    .frame(maxWidth: .infinity)
                    .aspectRatio(Self.padRatio * 2 / padShare, contentMode: .fit)
                if part != .picture { title() }
            }
            .background(alignment: .topLeading) {
                if part != .title {
                    GeometryReader { box in
                        let width = box.size.width * padShare
                        Group {
                            if let art = look.art {
                                art.frame(width: width, height: width / Self.padRatio, alignment: .top).clipped()
                                    .swiftlyHeroParallax(height: width / Self.padRatio, in: "blatt", parallax: false)
                            } else {
                                HeroImage(url: url, width: width, height: width / Self.padRatio, blur: blur, stand: stand, soft: true)
                            }
                        }
                            .frame(width: width, height: width / Self.padRatio)
                            .position(x: box.size.width - width / 2, y: width / Self.padRatio / 2)
                    }
                }
            }
        } else if part == .title {
            // The picture's place, empty: the picture itself lies behind the page's content.
            Color.clear
                .frame(maxWidth: .infinity)
                .frame(height: look.height - look.overlap)
                .overlay(alignment: .bottomLeading) { title() }
        } else {
            picture
                .overlay(alignment: .bottom) { if look.ground == nil { HeroRunOut(image: look.mood ?? url, blur: blur, since: look.height) } }
                .overlay(alignment: .bottomLeading) { if part == .whole { title() } }
        }
    }

    @ViewBuilder private var picture: some View {
        if let art = look.art {
            art.frame(maxWidth: .infinity).frame(height: look.height).clipped()
                .modifier(HeroTopShade(on: look.shade))
                .swiftlyHeroParallax(height: look.height, in: "blatt")
        } else {
            HeroImage(url: url, height: look.height, blur: blur, stand: stand, shade: look.shade)
        }
    }

    private static var padRatio: CGFloat { 16.0 / 9.0 }
    /// Share of the page's width the picture takes: landscape or portrait (the window's shape).
    private var padShare: CGFloat {
        windowPortrait ? SwiftlyTokens.Backdrop.titleImageSharePortrait : SwiftlyTokens.Backdrop.titleImageShare
    }
}

/// The dark shade at the top of a head picture, inside its stretch, so the clock and the back button stay readable on a
/// white cover.
struct HeroTopShade: ViewModifier {
    let on: Bool

    func body(content: Content) -> some View {
        if on {
            content.overlay(alignment: .top) {
                LinearGradient(colors: [.black.opacity(0.42), .black.opacity(0)], startPoint: .top, endPoint: .bottom)   // token-lint: allow template Kopfschatten
                    .frame(height: 130)   // token-lint: allow template Kopfschatten
                    .allowsHitTesting(false)
            }
        } else { content }
    }
}
