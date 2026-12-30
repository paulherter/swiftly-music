import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

/// What stands at the head of a detail page.
struct WideDetailHead {
    var text = SleeveText()
    var hero = PageHero(kind: .loading)
    /// An artist's picture is round.
    var round = false
    /// Learns where the line under the name stands.
    var line: SleeveLinePlace?
}

/// **The one frame of every page with a head** (album, playlist, Lieblingssongs, mix, artist). A page wider than high has
/// picture, name and buttons in a column on the left, 30 % of it, and the list beside them; else the head stands on top, picture
/// left and words right, and the list runs under it over the whole width. When the iPad turns, both forms fade over each other
/// and the list stays at the same song.
struct WideDetailPage<Buttons: View, Content: View>: View {
    let head: WideDetailHead
    let bottomClearance: CGFloat
    /// The list's rows in their order, by the ids they have inside a `scrollTargetLayout()`.
    let rows: [String]
    /// A finger moves a row: the page itself stands still.
    var holds = false
    /// The white button and the actions under it.
    @ViewBuilder let buttons: () -> Buttons
    /// Gets the list's width.
    @ViewBuilder let content: (CGFloat) -> Content
    /// Which row stands on top, kept over the change of form.
    @State private var place = WideDetailPlace()

    var body: some View {
        GeometryReader { box in
            let insets = box.safeAreaInsets
            let beside = box.size.width + insets.leading + insets.trailing > box.size.height + insets.top + insets.bottom
            ZStack(alignment: .top) {
                if beside { form(box.size, beside: true).transition(.opacity) } else { form(box.size, beside: false).transition(.opacity) }
            }
            .animation(Theme.reveal, value: beside)
        }
        .ignoresSafeArea(.keyboard)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .environment(\.sleeveLinePlace, head.line)
        .transformEnvironment(\.sleeveShapes) { $0.picture = head.hero.kind != .loading }
        .wideGround(ground)
        .musicPushedChrome()
    }

    /// The page's ground out of the very pictures the head shows; the heart's own green for Lieblingssongs, dark without a picture.
    private var ground: WideGroundLook? {
        let hero = head.hero
        switch hero.kind {
        case .loading: return nil
        case .heart: return .heart
        case .cover:
            let shown = hero.images.map { [$0] } ?? (hero.mosaic.showsFour ? Array(hero.mosaic.prefix(4)) : Array(hero.mosaic.prefix(1)))
            let sizes = shown.map { [$0.px600, $0.px300, $0.px1000, $0.px1200].compactMap { $0.flatMap(URL.init(string:)) } }.filter { !$0.isEmpty }
            return sizes.isEmpty ? .plain : .covers(sizes.map { $0[0] }, near: sizes.map { Array($0.dropFirst()) })
        }
    }

    private func form(_ box: CGSize, beside: Bool) -> some View {
        WideDetailForm(head: head, box: box, beside: beside, bottomClearance: bottomClearance, rows: rows, holds: holds, place: place,
                       buttons: buttons, content: content)
    }
}

/// Outside the generic views: the sticky column reads it off the main actor.
private nonisolated let wideDetailSpace = "wide-detail"

/// Not observed: a scroll writes here for every row that passes, and nothing may redraw for it.
@MainActor
private final class WideDetailPlace {
    var top: String?
}

private struct WideDetailForm<Buttons: View, Content: View>: View {
    let head: WideDetailHead
    let box: CGSize
    let beside: Bool
    let bottomClearance: CGFloat
    let rows: [String]
    let holds: Bool
    let place: WideDetailPlace
    let buttons: () -> Buttons
    let content: (CGFloat) -> Content

    @State private var position = ScrollPosition(idType: String.self)
    /// The column's height, so it only stays put where the window shows all of it.
    @State private var columnHeight: CGFloat = 0

    private var width: CGFloat { max(box.width - 2 * WideMetric.pageMargin, 0) }

    var body: some View {
        ScrollView {
            Group { if beside { column } else { stacked } }
                .padding(.horizontal, WideMetric.pageMargin)
                .padding(.top, WideMetric.headTop)
                .padding(.bottom, bottomClearance)
        }
        .scrollPosition($position)
        .scrollDisabled(holds)
        .coordinateSpace(.named(wideDetailSpace))
        .onScrollTargetVisibilityChange(idType: String.self) { shown in
            guard !shown.isEmpty else { return }
            let shown = Set(shown)
            place.top = rows.first { shown.contains($0) }
        }
        .onAppear {
            // The other form was scrolled: this one starts at the same row. At the first row the head shows as well.
            if let top = place.top, top != rows.first, rows.contains(top) { position.scrollTo(id: top, anchor: .top) }
        }
        .pageBounce()
        .modifier(WideTopFade())
    }

    private var column: some View {
        let side = WideMetric.coverSide(page: width)
        // The column stands still while the list scrolls; in a window too low for it, it scrolls along.
        let still = columnHeight > 0 && columnHeight + WideMetric.headTop + bottomClearance <= box.height
        let top = WideMetric.headTop
        return HStack(alignment: .top, spacing: WideMetric.columnGap) {
            WideDetailColumn(head: head, side: side, buttons: buttons)
                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { columnHeight = $0 }
                .visualEffect { content, place in
                    content.offset(y: still ? max(top - place.frame(in: .named(wideDetailSpace)).minY, 0) : 0)
                }
            // One column whatever the page puts into it: loose in the row, a second view would take half the width.
            VStack(spacing: 0) { content(max(width - side - WideMetric.columnGap, 0)) }
                .frame(maxWidth: .infinity, alignment: .top)
        }
    }

    private var stacked: some View {
        let side = WideMetric.headSide(page: width)
        return VStack(alignment: .leading, spacing: WideMetric.headGap) {
            // Name and buttons end where the picture ends; what needs more height grows below it, the picture stays at the top.
            HStack(alignment: .top, spacing: WideMetric.headGap) {
                WideDetailPicture(hero: head.hero, side: side, round: head.round)
                VStack(alignment: .leading, spacing: SleeveMetric.buttonGap) {
                    WideDetailWords(head: head, size: WideMetric.headTitle)
                    VStack(spacing: WideMetric.buttonToRow) { buttons() }
                }
                .frame(maxWidth: .infinity, minHeight: side, alignment: .bottomLeading)
            }
            content(width)
                .frame(maxWidth: .infinity, alignment: .top)
        }
    }
}

// MARK: The head

/// Picture, words and buttons under each other: the shared sleeve.
private struct WideDetailColumn<Buttons: View>: View {
    let head: WideDetailHead
    let side: CGFloat
    let buttons: () -> Buttons

    var body: some View {
        AlbumSleeve(text: head.text, measure: SleeveMeasure(cover: side, round: head.round, collapses: false, lifted: false)) { side in
            WideDetailImage(hero: head.hero, side: side)
        } below: {
            VStack(spacing: WideMetric.buttonToRow) { buttons() }
        }
    }
}

/// The name (two lines at most), who made it, the facts; quiet bars while it loads.
private struct WideDetailWords: View {
    let head: WideDetailHead
    let size: CGFloat
    @State private var width: CGFloat = 0

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let title = head.text.title {
                if let over = head.text.over, !over.isEmpty {
                    Text(verbatim: over)
                        .growing(Theme.captionDefaultStep)
                        .foregroundStyle(Theme.fontQuiet)
                        .lineLimit(1)
                        .padding(.bottom, SleeveMetric.factGap)
                }
                Text(verbatim: title)
                    .growing(size, .bold)
                    .tracking(Theme.lockTitle)
                    .foregroundStyle(Theme.font)
                    .lineLimit(2)
                    .truncationMode(.tail)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityAddTraits(.isHeader)
                    .accessibilityIdentifier(head.text.titleID)
                if let line = head.text.line, !line.isEmpty {
                    SleeveNames(line: line, names: head.text.names, openLine: head.text.openLine, lines: 1)
                        .padding(.top, SleeveMetric.lineGap)
                }
                if !head.text.facts.isEmpty {
                    Text(verbatim: head.text.facts)
                        .growing(Theme.captionDefaultStep)
                        .foregroundStyle(Theme.fontQuiet)
                        .lineLimit(2)
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(.top, SleeveMetric.factGap)
                }
            } else { SleeveBars(alignment: .leading, whole: width, line: head.text.bars == .line, over: head.text.bars == .over) }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
    }
}

/// The picture with its corner and its fine edge. No shadow: it lies in the page, nothing here floats.
private struct WideDetailPicture: View {
    let hero: PageHero
    let side: CGFloat
    let round: Bool

    var body: some View {
        let corner = round ? side / 2 : SleeveMetric.corner
        let shape = RoundedRectangle(cornerRadius: corner, style: round ? .circular : .continuous)
        let picture = WideDetailImage(hero: hero, side: side)
            .frame(width: side, height: side)
            .clipShape(shape)
            .overlay { shape.strokeBorder(Color(token: SwiftlyDesignTokens.Palette.musicCoverEdge), lineWidth: CGFloat(SwiftlyDesignTokens.Touch.musicCoverEdgeWidth)) }
        return picture
            .modifier(WideCoverAppears(hero: hero))
            .accessibilityHidden(true)
    }
}

/// A picture nobody knows yet is one of the page's quiet shapes.
private struct WideCoverAppears: ViewModifier {
    let hero: PageHero

    func body(content: Content) -> some View {
        if hero.kind == .loading { content.wideShapes() } else { content }
    }
}

/// The cover, up to four covers, the heart, or the quiet field.
private struct WideDetailImage: View {
    let hero: PageHero
    let side: CGFloat

    var body: some View {
        switch hero.kind {
        case .loading: Theme.area.wideShapes()
        case .heart: HeartCover(side: side)
        case .cover:
            if let images = hero.images {
                let _ = CoverTintFeeder.shared.expect(hero.url, key: hero.tintKey)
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
}

// MARK: The buttons

/// **The white button and the actions of a detail page, "Mehr" as a menu at its own place.** The shared `PageActions` opens a
/// sheet from below for "Mehr"; a wide page has room for the menu itself, so its button lies unseen over that field. VoiceOver
/// keeps the field and its sheet.
struct WideDetailActions: View {
    let actions: PageActions
    /// How many actions stand in the row, "Mehr" being the last one.
    let fields: Int
    let menu: [WideAction]
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        VStack(spacing: WideMetric.buttonToRow) { actions }
            .overlay(alignment: .bottomTrailing) {
                // From the accessibility sizes on the row breaks into two: there the sheet stays.
                if !menu.isEmpty, fields > 0, !typeSize.isAccessibilitySize {
                    GeometryReader { box in
                        WideMenuButton(style: SwiftlyWashPressStyle(.dim), proof: "page", open: { WideMenus.page(menu, at: $0, edge: .leading) }) {
                            Color.clear.contentShape(Rectangle())
                        }
                        .frame(width: box.size.width / CGFloat(fields), height: SwiftlyPartsTheme.columnHeight)
                        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomTrailing)
                        .accessibilityHidden(true)
                    }
                }
            }
    }
}
