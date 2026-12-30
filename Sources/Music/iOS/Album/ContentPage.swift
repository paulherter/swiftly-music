import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

// **The one frame of Music's content pages** (album, playlist, Lieblingssongs, mix, artist, an album or artist the library
// lacks): the Player's title page (`SeriesPageFrame`) with a framed cover in the head (`AlbumSleeve`) and songs where the
// episodes stand. A page hands over its words, buttons and lists; header and scroll are the Player's.

/// The picture at the top of a content page and where the page's colour comes from.
struct PageHero {
    enum Kind {
        /// The cover, or up to four covers, or the quiet glyph where there is neither.
        case cover
        /// The heart of Lieblingssongs on its own ground.
        case heart
        /// Nothing is known yet: a quiet field.
        case loading
    }

    var kind: Kind = .cover
    var images: ImageUrls?
    var tintKey: String?
    var mosaic: [ImageUrls] = []
    var symbol = NoCover.music

    var url: URL? {
        guard let images else { return nil }
        return (images.px1200 ?? images.px1000 ?? images.px600 ?? images.px300).flatMap(URL.init(string:))
    }

    /// The very pictures the framed cover shows, in the size a tile already loaded: the page's ground is made from them.
    private var ground: (covers: [URL], near: [[URL]]) {
        guard kind == .cover else { return ([], []) }
        let shown = images.map { [$0] } ?? (mosaic.showsFour ? Array(mosaic.prefix(4)) : Array(mosaic.prefix(1)))
        let found = shown.compactMap { one in (one.px600 ?? one.px300 ?? one.px1000 ?? one.px1200).flatMap(URL.init(string:)).map { (url: $0, near: one.standIns) } }
        return (found.map(\.url), found.map(\.near))
    }

    /// The head: the cover framed with its lines under it (`AlbumSleeve`).
    @MainActor
    fileprivate func look(_ text: SleeveText, round: Bool, page: CGSize, safeTop: CGFloat, titleFoot: Binding<CGFloat>) -> TitleHeroLook {
        let bar = safeTop + SwiftlyTokens.Size.controlHeight + SwiftlyTokens.Spacing.xs
        // On the narrowest phones the cover leaves the back button its place.
        let side = min(PageMetric.cover, page.width - PageMetric.besideBack * 2)
        let measure = SleeveMeasure(cover: side, text: page.width - Theme.edgeSpacing * 2, alignment: .center, round: round)
        var look = TitleHeroLook(height: page.width)
        look.framed = AnyView(AlbumSleeve(text: text, measure: measure) { SleeveCover(hero: self, side: $0) }
            .padding(.top, safeTop + PageMetric.sleeveTop)
            // The frame adds its own 4 points above the button.
            .padding(.bottom, SleeveMetric.buttonGap - SwiftlyTokens.Spacing.xs)
            .frame(maxWidth: .infinity)
            .coordinateSpace(.named(SleeveTitleFoot.space))
            .onPreferenceChange(SleeveTitleFoot.self) { titleFoot.wrappedValue = $0 })
        look.titleGone = titleFoot.wrappedValue > bar ? titleFoot.wrappedValue - bar : nil
        look.ground = kind == .heart ? heartGround
            : AnyView(CoverPageGround(covers: ground.covers, near: ground.near, height: CoverPageGround.albumHeight, spread: max(page.height, CoverPageGround.albumHeight)))
        return look
    }

    @MainActor
    private var heartGround: AnyView {
        AnyView(LinearGradient(stops: PageMetric.heartStops, startPoint: .top, endPoint: .bottom)
            .frame(height: CoverPageGround.albumHeight)
            .accessibilityHidden(true))
    }
}

/// The picture of a sleeve: the cover, up to four covers, the heart, or the quiet field.
private struct SleeveCover: View {
    let hero: PageHero
    let side: CGFloat

    var body: some View {
        if hero.kind == .loading {
            Theme.area
        } else if hero.kind == .heart {
            HeartCover(side: side, glyph: (side * SleeveMetric.heart / SleeveMetric.cover).rounded())
        } else if let images = hero.images {
            // Filled and cut at its middle: a picture of the user's own that is not square is never squeezed.
            Picture(url: hero.url, width: side, height: side, corner: 0, stand: images.standIns) { SleeveNoCover(side: side, symbol: hero.symbol) }
                .urgent()
                .background(Theme.area)
        } else if hero.mosaic.showsFour {
            MusicMosaic(images: hero.mosaic, tintKey: hero.tintKey, side: side)
        } else if let one = hero.mosaic.first {
            CoverImage(urls: one, tintKey: hero.tintKey, side: side, symbol: hero.symbol)
        } else {
            SleeveNoCover(side: side, symbol: hero.symbol)
        }
    }
}

enum PageMetric {
    /// The cover's top edge under the status bar (template iPhone Album neu: 68 on a screen whose bar is 62).
    static let sleeveTop: CGFloat = 6          // token-lint: allow template iPhone Album neu
    /// The back button with its margin and a gap, kept free on both sides of the cover.
    static let besideBack: CGFloat = 69        // token-lint: allow back button 18 + 44 and a gap of 7
    static let cover: CGFloat = 264            // token-lint: allow template: cover of an album on the phone
    /// One action under the white button; fewer than four stand in the middle in this width.
    static let action: CGFloat = 91.5          // token-lint: allow template iPhone Album neu
    static let glyph: CGFloat = 96             // token-lint: allow glyph of a page without a picture
    static let trackRow: CGFloat = 52          // token-lint: allow template TrackRow
    static let numberWidth: CGFloat = 20       // token-lint: allow template TrackRow, number centred at 30
    static let numberGap: CGFloat = 14         // token-lint: allow template TrackRow, title at 54
    static let marker: CGFloat = 18            // token-lint: allow template TrackRow, running glyph
    static let loadedMark: CGFloat = 14        // token-lint: allow template TrackRow, loaded mark
    static let loadingRing: CGFloat = 12       // token-lint: allow template TrackRow, loading ring
    @MainActor static var heartStops: [Gradient.Stop] {
        [.init(color: Color(red: 0x2B / 255, green: 0x8E / 255, blue: 0x93 / 255), location: 0),      // token-lint: allow template Lieblingssongs
         .init(color: Color(red: 0x17 / 255, green: 0x4B / 255, blue: 0x50 / 255), location: 0.35),   // token-lint: allow template Lieblingssongs
         .init(color: Theme.reason, location: 1)]
    }
}

struct MusicContentPage<Action: View, Content: View>: View {
    /// The small title that comes into the bar once the big one has left.
    let title: String
    let hero: PageHero
    let bottomClearance: CGFloat
    /// The lines under the framed cover.
    let sleeve: SleeveText
    /// An artist's picture is round.
    var round = false
    let back: () -> Void
    /// The white button and the row of actions.
    @ViewBuilder let action: () -> Action
    @ViewBuilder let content: () -> Content

    @State private var titleFoot: CGFloat = 0
    @State private var distance = ScrollDistance()
    @Environment(\.horizontalSizeClass) private var sizeClass

    var body: some View {
        let url = hero.url
        let _ = CoverTintFeeder.shared.expect(url, key: hero.tintKey)
        GeometryReader { box in
            let wide = Theme.isWide(sizeClass)
            SeriesPageFrame(mode: .library, title: title, logo: nil, secondaryLine: nil, headerImage: url,
                            stand: hero.images?.standIns ?? [], distance: distance, back: back, share: EmptyView(),
                            look: hero.look(sleeve, round: round, page: box.size, safeTop: box.safeAreaInsets.top, titleFoot: $titleFoot),
                            proof: { EmptyView() },
                            action: action,
                            description: { EmptyView() },
                            tabs: { EmptyView() },
                            content: content,
                            foot: {
                                Color.clear.frame(height: bottomClearance)
                                    #if DEBUG
                                    .background { ProofOverscroll() }
                                    #endif
                            },
                            over: { EmptyView() })
                .environment(\.wide, wide)
                .environment(\.pageActionWidth, PageMetric.action)
                .environment(\.windowPortrait, box.size.width < box.size.height)
        }
        .pageBounce()
        .musicPushedChrome()
    }
}

extension View {
    /// The core's short sentence on a content page, as the app's short note: over the page, so it is seen however far the
    /// page is scrolled and moves nothing. On the whole page, its empty and edit states included.
    func pageNotice(_ text: String?, dismiss: @escaping () -> Void) -> some View { modifier(PageNotice(text: text, dismiss: dismiss)) }
}

private struct PageNotice: ViewModifier {
    let text: String?
    let dismiss: () -> Void
    @Environment(\.wide) private var wide

    func body(content: Content) -> some View {
        #if SWIFTLY_MUSIC_WIDE
        if wide { content.modifier(WidePageNotice(text: text, dismiss: dismiss)) } else { toast(content) }
        #else
        toast(content)
        #endif
    }

    private func toast(_ content: Content) -> some View {
        content
            .overlay(alignment: .top) {
                if let text {
                    SwiftlyToast(text: text, placement: .top, close: dismiss)
                        .environment(\.swiftlyToastLook, MusicPartsA.toastLook)
                        .id(text)
                }
            }
            .animation(Motion.noticeEase, value: text)
    }
}

/// The white button and the Player's action row under it: Zufall, Favorit, Laden, Mehr; a field without a function is left
/// out and the others stand in the middle.
struct PageActions: View {
    struct Download {
        let state: DownloadState
        /// How many songs of the page lie on the device, for "3 von 11".
        let loaded: Int
        let total: Int
        /// The ring carries a cross: a tap stops the download without asking (iPad and Mac).
        var stops = false
        let tap: () -> Void
    }

    let playLabel: String
    let play: () -> Void
    var shuffle: (() -> Void)?
    var favourite: (on: Bool, toggle: () -> Void)?
    var download: Download?
    var more: (() -> Void)?

    var body: some View {
        Button(action: play) { Text(verbatim: playLabel) }
            .buttonStyle(.play())
            // The package button draws its own label: the word stays its accessibility handle (UI tests find "Abspielen" by it).
            .accessibilityIdentifier(playLabel)
        let fields = self.fields
        if !fields.isEmpty {
            // Three stay in one row at every size: the third would stand alone at the left edge.
            SwiftlyTitleActionRow(fields, across: fields.count == 3 ? 3 : 2) { on, open in .iconColumn(on: on, open: open) }
                .swiftlyFixedHeightType()
                .modifier(ActionsInTheMiddle(count: fields.count))
        }
    }

    private var fields: [SwiftlyTitleActionRow.Field] {
        var out: [SwiftlyTitleActionRow.Field] = []
        if let shuffle {
            out.append(.init(glyph: Self.glyph("shuffle"), title: "Zufall", caption: "Zufall", action: shuffle))
        }
        if let favourite {
            out.append(.init(glyph: Self.glyph(favourite.on ? "checkmark" : "plus"), title: "Merken (Musik)", caption: "Merken (Musik)",
                             selected: favourite.on, action: Self.start(favourite.toggle)))
        }
        if let download { out.append(Self.field(download)) }
        if let more {
            out.append(.init(glyph: Self.glyph("ellipsis"), title: "Mehr", caption: "Mehr", action: more))
        }
        return out
    }

    private static func field(_ download: Download) -> SwiftlyTitleActionRow.Field {
        switch download.state {
        case .notLoaded:
            return .init(glyph: glyph("tray.and.arrow.down"), title: "Laden", caption: "Laden", action: start(download.tap))
        case .failed:
            return .init(glyph: glyph("tray.and.arrow.down"), title: "Laden", caption: "Laden",
                         value: String(localized: "Laden fehlgeschlagen, erneut versuchen"), action: start(download.tap))
        case .waiting, .loading:
            return .init(glyph: ring(download), title: "Laden",
                         caption: "\(download.loaded) von \(download.total)", value: DownloadRingMark.spoken(download.state), action: download.tap)
        case .loaded:
            return .init(glyph: glyph("arrow.down.circle.fill"), title: "Geladen", caption: "Geladen", selected: true, action: download.tap)
        }
    }

    private static func ring(_ download: Download) -> AnyView {
        guard download.stops else { return AnyView(DownloadRingMark(state: download.state, size: SwiftlyPartsTheme.iconGlyph)) }
        return AnyView(
            DownloadRingMark(state: download.state, size: 32)   // token-lint: allow template: ring with a cross
                .overlay { Image(icon: "xmark", size: 12).font(.app(size: 12)) }   // token-lint: allow template: ring with a cross
                .frame(width: SwiftlyPartsTheme.iconGlyph, height: SwiftlyPartsTheme.iconGlyph))
    }

    private static func glyph(_ name: String) -> AnyView { AnyView(Image(icon: name, size: SwiftlyPartsTheme.iconGlyph)) }

    /// The tap of a field that does something at once (heart, start a download). Zufall is felt no more than Abspielen beside
    /// it, and a field that only opens a sheet stays silent like every other way to one.
    private static func start(_ action: @escaping () -> Void) -> () -> Void {
        { SwiftlyHaptics.tap(.light); action() }
    }
}

extension EnvironmentValues {
    /// The width of one action where fewer than four stand in the middle (the phone); `nil`: they share the whole width.
    @Entry var pageActionWidth: CGFloat?
}

private struct ActionsInTheMiddle: ViewModifier {
    let count: Int
    @Environment(\.pageActionWidth) private var width
    @Environment(\.dynamicTypeSize) private var typeSize

    func body(content: Content) -> some View {
        // The largest sizes stand two by two and need the room.
        let most = typeSize.isAccessibilitySize || count > 3 ? nil : width.map { $0 * CGFloat(count) }
        content.frame(maxWidth: most ?? .infinity).frame(maxWidth: .infinity)
    }
}

// MARK: - Loading, failed

/// The button and the action row while the page loads, in their final size.
struct PageActionsPlaceholder: View {
    var fields = 4

    var body: some View {
        SwiftlySkeleton(corner: SwiftlyTokens.Radius.button, fill: Theme.area)
            .frame(height: SwiftlyTokens.Size.primaryHeight)
            .accessibilityHidden(true)
        HStack(spacing: 0) {
            ForEach(0 ..< fields, id: \.self) { _ in
                VStack(spacing: SwiftlyTokens.Spacing.sm) {
                    SwiftlySkeleton(corner: SwiftlyPartsTheme.iconGlyph / 2, fill: Theme.area)
                        .frame(width: SwiftlyPartsTheme.iconGlyph, height: SwiftlyPartsTheme.iconGlyph)
                    SwiftlySkeletonBar(width: 46, height: 10, fill: Theme.area)   // token-lint: allow template Album lädt
                }
                .frame(maxWidth: .infinity)
            }
        }
        .frame(height: SwiftlyPartsTheme.columnHeight)
        .modifier(ActionsInTheMiddle(count: fields))
        .accessibilityHidden(true)
    }
}

/// Track rows while the album loads.
struct TrackRowsPlaceholder: View {
    private static let widths: [CGFloat] = [150, 180, 210, 150]   // token-lint: allow template Album lädt

    var body: some View {
        VStack(spacing: 0) {
            ForEach(Array(Self.widths.enumerated()), id: \.offset) { _, width in
                HStack(spacing: 0) {
                    SwiftlySkeletonBar(width: width, height: 18, fill: Theme.area)   // token-lint: allow template Album lädt
                    Spacer(minLength: 0)
                    SwiftlySkeletonBar(width: 28, height: 14, fill: Theme.area)   // token-lint: allow template Album lädt
                }
                .padding(.leading, Theme.edgeSpacing + PageMetric.numberWidth + PageMetric.numberGap)
                .padding(.trailing, SwiftlyTokens.Size.controlHeight + SwiftlyTokens.Spacing.md)
                .frame(height: PageMetric.trackRow)
            }
        }
        .accessibilityHidden(true)
    }
}

/// A content page that could not be read: the Player's status page under the bare back button.
struct PageFailed: View {
    let title: String
    let message: String
    let retry: String
    let action: () -> Void
    let back: () -> Void

    var body: some View {
        ZStack(alignment: .top) {
            Theme.reason.ignoresSafeArea()
            LoadFailed(title: title, line: message, symbol: "wifi.slash", retry: retry, action: action)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                .ignoresSafeArea()
            DetailHeader(title: "", offset: 0, back: back)
        }
        .musicPushedChrome()
    }
}

/// A content page without songs: the Player's subpage head and the status page.
struct PageEmpty<Trail: View>: View {
    let title: String
    let message: String
    var line: String?
    let symbol: String
    let bottomClearance: CGFloat
    let back: () -> Void
    @ViewBuilder let trail: () -> Trail

    var body: some View {
        ScrollView {
            PageMessage(title: message, line: line, symbol: symbol)
                .frame(maxWidth: .infinity)
                .padding(.bottom, bottomClearance)
        }
        .pageBounce()
        .fadingUnderSubpageHeader(title: title, back: back, right: trail)
        .background { Theme.reason.ignoresSafeArea() }
        .musicPushedChrome()
    }
}
