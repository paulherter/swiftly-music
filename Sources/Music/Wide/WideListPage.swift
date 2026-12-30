import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

/// **The frame of a page under a title** (Bibliothek, Geladen, a genre, "Alle"): the title, how many there are, a row of chips
/// and round buttons, then tiles or songs over the whole width. The way back and the search field stand in the top row.
struct WideListPage<Tools: View, Content: View>: View {
    let title: String
    var count: String?
    /// The covers the glow over the page takes its colour from, or one fixed colour.
    var tintKeys: [String] = []
    var tone: Color?
    let bottomClearance: CGFloat
    var refresh: (@MainActor () -> Void)?
    /// What the list shows and in which order: another one starts at its top.
    var order = ""
    @ViewBuilder let tools: () -> Tools
    /// Gets the width between the margins.
    @ViewBuilder let content: (CGFloat) -> Content
    @Environment(\.tabStillTimes) private var tabAgain
    @Environment(\.sectionActive) private var sectionActive

    var body: some View {
        GeometryReader { box in
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    WidePageHeading(title: title, count: count, tools: tools)
                    content(max(box.size.width - 2 * WideMetric.pageMargin, 0))
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.top, WideMetric.titleRise)
                .padding(.bottom, bottomClearance)
            }
            .toTop(order: order, anotherTime: tabAgain, active: sectionActive)
            .pageBounce()
            .modifier(WidePull(action: refresh))
            .wideGroundScroll()
            .modifier(WideTopFade())
        }
        .ignoresSafeArea(.keyboard)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .wideGround(tone.map { .glow(CoverGlow.tone(of: $0)) } ?? .glow(of: tintKeys))
        .musicPushedChrome()
    }
}

extension WideListPage where Tools == EmptyView {
    init(title: String, count: String? = nil, tintKeys: [String] = [], tone: Color? = nil, bottomClearance: CGFloat,
         refresh: (@MainActor () -> Void)? = nil, @ViewBuilder content: @escaping (CGFloat) -> Content) {
        self.init(title: title, count: count, tintKeys: tintKeys, tone: tone, bottomClearance: bottomClearance, refresh: refresh,
                  tools: { EmptyView() }, content: content)
    }
}

/// Title, number, tools; every line keeps the height the template gives it, so the content stands still while they load.
private struct WidePageHeading<Tools: View>: View {
    let title: String
    let count: String?
    let tools: () -> Tools

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            name
            if let count {
                Text(verbatim: count)
                    .growing(Theme.captionDefaultStep)
                    .monospacedDigit()
                    .foregroundStyle(Theme.fontQuiet)
                    .lineLimit(1)
                    .frame(minHeight: WideMetric.countRow, alignment: .top)
            }
            if Tools.self == EmptyView.self {
                Color.clear.frame(height: SwiftlyTokens.Spacing.sm)
            } else {
                HStack(spacing: SwiftlyTokens.Spacing.sm) { tools() }
                    .musicParts()
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .frame(height: WideMetric.toolRow, alignment: .top)
            }
        }
        .padding(.horizontal, WideMetric.pageMargin)
    }

    private var name: some View {
        Text(verbatim: title)
            .growing(SwiftlyTokens.TypeScale.titleTab.size, .bold)
            .tracking(Theme.lockTitle)
            .foregroundStyle(Theme.font)
            .lineLimit(1)
            .accessibilityAddTraits(.isHeader)
            .accessibilityIdentifier("page-title")
            .frame(minHeight: WideMetric.titleRow, alignment: .top)
    }
}

/// Pull to refresh, where the page has something to ask again.
private struct WidePull: ViewModifier {
    let action: (@MainActor () -> Void)?

    func body(content: Content) -> some View {
        if let action { content.swiftlyRefreshable { action() } } else { content }
    }
}

/// **A chip that opens a short list at itself**: the order, the music library.
struct WideChipMenu: View {
    struct Choice {
        let label: String
        let selected: Bool
    }

    let symbol: String
    /// What is chosen now.
    let word: String
    /// What the list is about, for VoiceOver.
    let about: String
    let choices: [Choice]
    let choose: @MainActor (Int) -> Void
    @State private var place = WideMenuPlace()

    private static let glyph: CGFloat = 16   // token-lint: allow glyph of a chip, as Bibliothek's
    private static let caret: CGFloat = 12   // token-lint: allow template: chevron of a chip

    var body: some View {
        Button { WideMenus.choices(choices, at: place.frame, choose: choose) } label: {
            HStack(spacing: SwiftlyTokens.Spacing.sm) {
                Image(icon: symbol, size: Self.glyph)
                Text(verbatim: word).growing(Theme.bodyStep).lineLimit(1)
                Image(icon: "chevron.down", size: Self.caret).foregroundStyle(Theme.fontQuiet)
            }
        }
        .buttonStyle(SwiftlyChipStyle(selected: false, caret: true))
        .swiftlyFixedHeightType()
        .wideMenuPlace(place)
        #if DEBUG
        // Again when the order changes, or the picture shows the choices of before.
        .task(id: word) {
            guard UserDefaults.standard.string(forKey: "MusicProofMenu") == "sort" else { return }
            guard (try? await Task.sleep(for: .seconds(4))) != nil else { return }
            WideMenus.choices(choices, at: place.frame, choose: choose)
        }
        #endif
        .accessibilityLabel(Text(verbatim: about + ": " + word))
    }
}

// MARK: Tiles

/// **Tiles that fill the width**: as many columns as fit from `least` on. Lazy, so a library of thousands draws a screen of them.
struct WideGrid<Item, Key: Hashable, Cell: View>: View {
    let items: [Item]
    let id: KeyPath<Item, Key>
    let width: CGFloat
    var least = WideMetric.tile
    var rowGap = WideMetric.gridRow
    /// The end of the list comes near.
    var more: (() -> Void)?
    @ViewBuilder let cell: (Item, CGFloat) -> Cell

    private static var window: Int { 30 }   // token-lint: allow paging window, as Bibliothek

    var body: some View {
        let place = WideMetric.columns(width: width, least: least)
        // Only the last keys: no search through the whole list per tile.
        let last = more == nil ? [] : Set(items.suffix(Self.window).map { $0[keyPath: id] })
        LazyVGrid(columns: Array(repeating: GridItem(.fixed(place.side), spacing: WideMetric.tileGap, alignment: .top), count: place.count),
                  alignment: .leading, spacing: rowGap) {
            ForEach(items, id: id) { item in
                cell(item, place.side)
                    .frame(width: place.side, alignment: .top)
                    .onAppear { if last.contains(item[keyPath: id]) { more?() } }
            }
        }
        .frame(width: width, alignment: .leading)
        .padding(.horizontal, WideMetric.pageMargin)
    }
}

/// Loading: the grid's own shape, quiet.
struct WideGridPlaceholder: View {
    let width: CGFloat
    var round = false
    private static let rows = 3   // token-lint: allow a screen of tiles

    var body: some View {
        let place = WideMetric.columns(width: width, least: WideMetric.tile)
        VStack(alignment: .leading, spacing: WideMetric.gridRow) {
            ForEach(0 ..< Self.rows, id: \.self) { _ in
                HStack(spacing: WideMetric.tileGap) {
                    ForEach(0 ..< place.count, id: \.self) { _ in WideTileShapes(side: place.side, round: round) }
                }
            }
        }
        .padding(.horizontal, WideMetric.pageMargin)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("Lädt"))
    }
}

/// A row of the library or a hit as a tile; an artist is round.
struct WideEntityTile: View {
    let row: EntityRow
    let side: CGFloat
    var place = "list"
    /// The library also renames and deletes playlists from the menu.
    var edits = false
    @Environment(\.musicPush) private var push

    var body: some View {
        // The tile brings its own button.
        MusicTile(images: row.images, tintKey: row.tintKey, title: row.title, line: row.kind == .artist ? nil : row.line, side: side, zoom: row.route, zoomRow: place,
                  action: { row.open(push: push) }, round: row.kind == .artist, downloaded: row.downloaded)
            .collectionMenu(row.route, shape: .tile, place: place, editName: edits ? row.title : nil, download: row.downloaded ? .loaded : row.download,
                            favourite: row.favourite, artistID: row.artistId)
            .modifier(WidePlayable(route: row.route, side: side, artist: row.kind == .album ? row.artistId : nil))
            .opacity(WideReach.has(row.downloaded || row.download.isUnderway) || row.kind == .artist ? 1 : SwiftlyTokens.State.disabledOpacity)
    }
}

/// Whether something can play or open now: online always, without a network only what is on the device.
@MainActor
enum WideReach {
    static func has(_ onDevice: Bool) -> Bool { AppCore.shared.session.online || onDevice }
}
