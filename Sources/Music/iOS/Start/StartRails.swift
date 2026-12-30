import SwiftlyDesign
import SwiftUI
import SwiftlyMusicCore

#if !os(tvOS)
/// Measures of the Start page and of the tile grids (template „Music-iPhone-2026-12“, 402 pt wide).
enum StartMetric {
    /// The big tile (an artist's albums); the rails of Start carry the small one.
    static let large: CGFloat = 158          // token-lint: allow draft 7 big tile, no token yet
    static let small: CGFloat = 104          // token-lint: allow draft 7 small tile, no token yet
    static let genreHeight: CGFloat = 88     // token-lint: allow draft 7 genre tile, no token yet
    static let genreWidth: CGFloat = 160     // token-lint: allow draft 7 genre tile, no token yet
    /// A rail tile (the Player's square rail tile) and the gap between two rails.
    static let railTile: CGFloat = 148       // token-lint: allow template rail tile, no token yet
    static let railGapNew: CGFloat = SwiftlyTokens.Spacing.railGap
    /// From a rail's title row to its tiles.
    static let titleToTiles: CGFloat = 10    // token-lint: allow template 28 + 10 = 38
    /// Grids of tiles („Alle“, a genre): between two tiles, and between two rows.
    static let gridGap: CGFloat = SwiftlyTokens.Spacing.md
    static let gridRowGap: CGFloat = 15      // token-lint: allow template Kachelraster row pitch 232

    /// Side of a rail tile and the gap under a rail.
    static let tileSide: CGFloat = railTile
    static let gapBetweenRails: CGFloat = railGapNew

    /// Regular width (iPad): larger rail tiles and genre cards; compact width keeps today's sizes.
    static let wideRailScale: CGFloat = 1.3    // token-lint: allow iPad rail tile scale, no token yet
    static let wideGenreScale: CGFloat = 1.3   // token-lint: allow iPad genre card scale, no token yet
    static func tileSide(wide: Bool) -> CGFloat { wide ? railTile * wideRailScale : railTile }
    /// Album tiles of Suche: the small tile, scaled like the Start rails on iPad.
    static func smallSide(wide: Bool) -> CGFloat { wide ? small * wideRailScale : small }
    static func genreWidth(wide: Bool) -> CGFloat { wide ? genreWidth * wideGenreScale : genreWidth }
    /// The big album tile of the artist rails (158 on iPhone), scaled like the Start rails on iPad.
    static func largeSide(wide: Bool) -> CGFloat { wide ? large * wideRailScale : large }
    /// Album grid columns of Bibliothek and genre tile columns of Suche at most: iPhone / iPad.
    static func libraryColumns(wide: Bool) -> Int { wide ? 5 : 4 }
    static func searchGenreColumns(wide: Bool) -> Int { wide ? 4 : 2 }
    /// Tile columns of the "Alle" grids (rails, genre, Hörbücher) at most: two on iPhone, the library's five on iPad.
    static func allColumns(wide: Bool) -> Int { wide ? libraryColumns(wide: true) : 2 }

    /// **Columns from the width a grid stands in**: as many as fit with tiles of at least `minTile`, never fewer than
    /// `compact`, never more than `regular` (today's count at full-screen iPad widths). Compact width keeps `compact`.
    /// A width of 0 (not measured yet) gives `regular`, so the first frame is today's layout.
    static func columns(width: CGFloat, wide: Bool, margin: CGFloat, gap: CGFloat, minTile: CGFloat,
                        compact: Int, regular: Int, capped: Bool = false) -> Int {
        guard wide else { return compact }
        guard width > 0 else { return regular }
        let usable = (capped ? min(width, SwiftlyTokens.Size.gridMax) : width) - 2 * margin
        return min(regular, max(compact, Int(((usable + gap) / (minTile + gap)).rounded(.down))))
    }
    /// Columns of an "Alle" grid for the width it stands in.
    static func allColumns(width: CGFloat, wide: Bool) -> Int {
        columns(width: width, wide: wide, margin: Theme.margin(wide: wide), gap: gridGap,
                minTile: SwiftlyTokens.Size.gridTileAlbumMin, compact: 2, regular: allColumns(wide: wide))
    }
    static func allItems(width: CGFloat, wide: Bool) -> [GridItem] {
        Array(repeating: GridItem(.flexible(), spacing: gridGap, alignment: .top), count: allColumns(width: width, wide: wide))
    }
    static func allSide(width: CGFloat, wide: Bool) -> CGFloat {
        let count = CGFloat(allColumns(width: width, wide: wide))
        return max((width - 2 * Theme.margin(wide: wide) - gridGap * (count - 1)) / count, 0)
    }
}

/// Measures the width it stands in and hands the content the column count for it (see `StartMetric.columns`).
/// With `capped` a regular-width grid stops growing at `SwiftlyTokens.Size.gridMax` and stands centred.
struct WidthColumns<Content: View>: View {
    let wide: Bool
    let margin: CGFloat
    let gap: CGFloat
    let minTile: CGFloat
    let compact: Int
    let regular: Int
    var capped = false
    @ViewBuilder let content: (Int) -> Content
    @State private var width: CGFloat = 0

    var body: some View {
        content(StartMetric.columns(width: width, wide: wide, margin: margin, gap: gap, minTile: minTile,
                                    compact: compact, regular: regular, capped: capped))
            .frame(maxWidth: capped && wide ? SwiftlyTokens.Size.gridMax : .infinity)
            .frame(maxWidth: .infinity)
            .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
    }
}

/// Like `WidthColumns`, and also hands the content the tile side for those columns, computed once from the measured width.
struct WidthGrid<Content: View>: View {
    let wide: Bool
    let margin: CGFloat
    let gap: CGFloat
    let minTile: CGFloat
    let compact: Int
    let regular: Int
    var capped = false
    @ViewBuilder let content: (_ columns: Int, _ side: CGFloat) -> Content
    @State private var width: CGFloat = 0

    var body: some View {
        let count = StartMetric.columns(width: width, wide: wide, margin: margin, gap: gap, minTile: minTile,
                                        compact: compact, regular: regular, capped: capped)
        // The tiles share the capped width, not the screen's: otherwise they outgrow their columns on a wide screen.
        let usable = capped && wide ? min(width, SwiftlyTokens.Size.gridMax) : width
        let side = usable > 0 ? max((usable - 2 * margin - gap * CGFloat(count - 1)) / CGFloat(count), 0) : minTile
        content(count, side)
            .frame(maxWidth: capped && wide ? SwiftlyTokens.Size.gridMax : .infinity)
            .frame(maxWidth: .infinity)
            .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
    }
}

/// One rail: its title and a horizontal row of tiles of its kind.
struct StartRail: View {
    let rail: Rail
    @Environment(\.musicPush) private var push
    @Environment(\.horizontalSizeClass) private var sizeClass
    private var wide: Bool { Theme.isWide(sizeClass) }

    /// The rails that have a longer list behind them, once there are more tiles than the row shows. "Für Fans von …",
    /// the random albums and the rails derived from the loaded albums (Wiederentdecken, a decade) have none; a genre's
    /// rail opens the genre page.
    private var hasMore: Bool {
        switch rail.kind {
        case .newReleases, .added, .frequent, .playlists, .genres, .mixes, .favouriteAlbums, .unheard, .genreAlbums:
            rail.tiles.count > 3
        default: false
        }
    }

    /// Where "Alle" goes.
    private var all: MusicRoute {
        switch rail.kind {
        case .genreAlbums(let name): .genre(name: name)
        default: .rail(rail.kind)
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: StartMetric.titleToTiles) {
            MusicRailHeader(title: rail.title, all: hasMore ? { push(all) } : nil)
                // The same row with and without "Alle", so the tiles of every rail start at one height.
                .frame(minHeight: SwiftlyRailTheme.linkRowHeight)
                .padding(.horizontal, Theme.margin(wide: wide))
            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(alignment: .top, spacing: Theme.tileSpacing) {
                    ForEach(rail.tiles, id: \.rowKey) { tile in
                        switch rail.kind {
                        case .genres: GenreCard(tile: tile)
                        default: CoverTile(tile: tile, side: StartMetric.tileSide(wide: wide), place: "rail-\(rail.kind)")
                        }
                    }
                }
                .padding(.horizontal, Theme.margin(wide: wide))
            }
        }
        .padding(.bottom, StartMetric.gapBetweenRails)
    }
}
#endif

/// The picture of one cover at the tier that fits its size; announces the address to the tint feeder.
struct CoverImage: View {
    let urls: ImageUrls?
    let tintKey: String?
    let side: CGFloat
    /// What stands where there is no picture: a person for an artist, the bars for everything else.
    var symbol = NoCover.music
    @Environment(\.displayScale) private var displayScale
    /// The tier by pixels, not points: a 148 pt tile at 3x needs 444 px, so it takes the 600 px one, not the soft 300 px one.
    private var pixels: CGFloat { side * displayScale }

    var body: some View {
        let address = urls?.tier(pixels: pixels)
        let _ = CoverTintFeeder.shared.expect(address, key: tintKey)
        Picture(url: address, width: side, height: side, corner: 0, stand: urls?.standIns ?? [],
                symbolText: symbol, characterSize: min(28, (side * 0.4).rounded()))   // token-lint: allow glyph in proportion to the cover
            .background(Theme.area)
            // The cover's inner edge: dark covers must not melt into the page (draft 7, NOTES 7).
            .overlay { Rectangle().strokeBorder(Color(token: SwiftlyDesignTokens.Palette.musicCoverEdge), lineWidth: CGFloat(SwiftlyDesignTokens.Touch.musicCoverEdgeWidth)) }
    }
}

/// **The picture of Lieblingssongs**: the white heart on the fixed teal ground. It has no cover of its own; one part, so
/// the tile at the top, the rail tile and every list show the same picture.
struct HeartCover: View {
    let side: CGFloat
    var glyph: CGFloat?

    var body: some View {
        LinearGradient(colors: LibraryMetric.heartColors, startPoint: UnitPoint(x: 0.1, y: 0), endPoint: UnitPoint(x: 0.9, y: 1))
            .overlay {
                let size = glyph ?? (side * 0.35).rounded()   // token-lint: allow template 52 in 148
                Image(icon: "heart.fill", size: size)
                    .font(.system(size: size))
                    .foregroundStyle(.white)
            }
            .frame(width: side, height: side)
    }
}

/// The 2 x 2 mosaic of covers (the core's order, row by row): a mix card's picture, and the cover of a list page without
/// one of its own. One shared part for both (never a copy); the top left cell feeds the tint.
struct MusicMosaic: View {
    /// At least four; the core repeats covers so a mosaic always has four.
    let images: [ImageUrls]
    let tintKey: String?
    let side: CGFloat

    var body: some View {
        let cell = side / 2
        VStack(spacing: 0) {
            ForEach(0 ..< 2, id: \.self) { row in
                HStack(spacing: 0) {
                    ForEach(0 ..< 2, id: \.self) { column in
                        CoverImage(urls: images[row * 2 + column], tintKey: row + column == 0 ? tintKey : nil, side: cell)
                            .frame(width: cell, height: cell)
                    }
                }
            }
        }
        .frame(width: side, height: side)
    }
}

extension [ImageUrls] {
    /// Four covers only where four are different: the core repeats covers to fill the square, and the same picture four
    /// times says less than one large one.
    var showsFour: Bool { count >= 4 && Set(prefix(4)).count == 4 }
}

extension AlbumCard {
    /// Hands the picture cache the header this card's cover wants (a cover lent by the Engine); call before it is drawn.
    @MainActor func lendImageAuth() {
        guard let imageAuth, let images else { return }
        for tier in [images.px120, images.px300, images.px600, images.px1000, images.px1200] {
            if let url = tier.flatMap(URL.init(string:)) { ImageCache.shared.lend(imageAuth, to: url) }
        }
    }
}

extension ImageUrls {
    /// The address `CoverImage` loads for a cover of this many pixels (shared with what loads covers ahead).
    func tier(pixels: CGFloat) -> URL? {
        let tier = pixels > 300 ? px600 ?? px300 : pixels > 120 ? px300 ?? px120 : px120 ?? px300
        return tier.flatMap(URL.init(string:))
    }

    /// The cover's tiers the tiles load, larger first: a page head opens with the one the picture memory still holds
    /// while its own size loads, so the cover is there while the page zooms out of the tile, not an empty square.
    var standIns: [URL] { [px600, px300, px120].compactMap { $0.flatMap(URL.init(string:)) } }
}

#if !os(tvOS)
/// The shared tile in Music's colours: the square cover (with its inner edge), title, quiet line, an optional badge text.
struct MusicTile: View {
    let images: ImageUrls?
    let tintKey: String?
    /// Four covers instead of one picture: a mix card.
    var mosaic: [ImageUrls] = []
    let title: String
    var line: String?
    var badge: String?
    let side: CGFloat
    /// The page this tile opens, which zooms out of its cover.
    var zoom: MusicRoute?
    /// Which place of the page the tile stands in, for the zoom (`musicZoomSource(_:row:)`).
    var zoomRow = "tile"
    var action: (() -> Void)?
    /// An artist: the picture is round.
    var round = false
    /// Lieblingssongs: the heart instead of a cover.
    var heart = false
    /// A list of the app's own: this glyph on the quiet surface.
    var glyph: String?
    /// It lies on the device: the mark stands in front of the quiet line, the word in the label.
    var downloaded = false
    @Environment(\.swiftlyZoomPick) private var pick
    private var mode: SwiftlyTileMode { round ? .person : .square }
    private var corner: CGFloat { round ? side / 2 : SwiftlyTileMetrics.radius(.square, .phone, width: side) }

    var body: some View {
        SwiftlyTile(mode: mode, size: .phone, title: title, subtitle: line, badge: badge.map { .text($0) }, width: side,
                    look: .musicTile,
                    accessibilityLabel: [title, line, badge, downloaded ? String(localized: "Geladen") : nil].compactMap { $0 }.joined(separator: ", "),
                    action: action.map { tap in { pick?.note(zoom, row: zoomRow); tap() } }) {
            if heart {
                HeartCover(side: side)
                    .musicZoomSource(zoom, row: zoomRow, corner: corner)
            } else if let glyph {
                let size = (side * 0.3).rounded()   // token-lint: allow glyph of a tile without a cover
                Theme.area.overlay { Image(icon: glyph, size: size).font(.app(size: size)).foregroundStyle(Theme.font) }
                    .frame(width: side, height: side)
            } else if mosaic.showsFour {
                MusicMosaic(images: mosaic, tintKey: tintKey, side: side)
                    .musicZoomSource(zoom, row: zoomRow, corner: corner, images: nil, mosaic: mosaic, tintKey: tintKey)
            } else {
                CoverImage(urls: images ?? mosaic.first, tintKey: tintKey, side: side, symbol: round ? NoCover.person : NoCover.music)
                    .musicZoomSource(zoom, row: zoomRow, corner: corner, images: images, mosaic: mosaic, tintKey: tintKey)
            }
        }
        .environment(\.swiftlyTileLineMark, downloaded ? AnyView(DownloadedMark()) : nil)
        // The names grow with the system text size, up to the cap of a part with a fixed picture.
        .environment(\.swiftlyTileCaptionScales, true)
        .swiftlyFixedHeightType()
        .musicPointer()
    }
}
#endif

extension SwiftlyTileLook {
    /// The tile's colours in Music: title `text.primary`, second line `text.secondary` (template).
    @MainActor static var musicTile: SwiftlyTileLook {
        #if os(tvOS)
        // Without the focus the name still stands before its second line.
        SwiftlyTileLook(title: Theme.font, titleQuiet: Theme.font.opacity(MusicTVSpec.tileTitleRest),
                        subtitle: Theme.font.opacity(MusicTVSpec.tileLineRest), accent: Theme.accent, surface: Theme.area)
        #else
        SwiftlyTileLook(title: Theme.font, titleQuiet: Theme.fontQuiet, subtitle: Theme.fontQuiet,
                        accent: Theme.accent, surface: Theme.area)
        #endif
    }
}

#if !os(tvOS)
/// The heading above a rail with the quiet "Alle ›" at its right edge: the shared rail header with the Player's link
/// (`RailTitle`: "Alle" plus the chevron, `fontVeryQuiet`, as in Swiftly Player: an arrow to the
/// right); the whole row is the tap.
struct MusicRailHeader: View {
    let title: String
    var all: (() -> Void)?

    var body: some View {
        let header = SwiftlyRailHeader(title: Text(verbatim: title), link: all == nil ? nil : Text("Alle \u{203A}"),
                                       linkLabel: Text(verbatim: "Alle \(title)"), titleColor: Theme.font,
                                       linkColor: Theme.fontVeryQuiet)
        if let all {
            Button(action: all) { header }.buttonStyle(SwiftlyWashPressStyle(.dim))
        } else {
            header.accessibilityAddTraits(.isHeader)
        }
    }
}

/// An album, playlist, artist or favourites tile: cover, title, quiet line; a "Neu" badge where the core says so.
struct CoverTile: View {
    let tile: Tile
    let side: CGFloat
    /// Which place of the page it stands in, for the zoom: an album can stand in two rails.
    var place = "tile"
    @Environment(\.musicPush) private var push
    private var isArtist: Bool { if case .collection(let collection) = tile.target { collection.kind == .artist } else { false } }
    private var isFavourites: Bool { if case .favourites = tile.target { true } else { false } }

    var body: some View {
        if case .outside(let key) = tile.target {
            // A new release the library lacks: its cover is lent by the Engine and wants the header (`OutsideCover`).
            OutsideTile(key: key, kind: .album, title: tile.title, line: tile.line, imageUrl: tile.images?.px600,
                        side: side, zoomRow: place, open: { tile.open(push: push) })
        } else {
            MusicTile(images: tile.images, tintKey: tile.tintKey, mosaic: tile.mosaic, title: tile.title, line: tile.line,
                      badge: tile.badge?.text, side: side, zoom: tile.route, zoomRow: place, action: { tile.open(push: push) },
                      round: isArtist, heart: isFavourites, downloaded: tile.downloaded)
                .collectionMenu(tile.route, shape: .tile, place: place, download: tile.downloaded ? .loaded : .notLoaded,
                                favourite: tile.favourite, artistID: isArtist ? nil : tile.artistId)
        }
    }
}

/// A genre on Start and on its "Alle" page: the card of the Search genre grid (`GenreGridTile`: the genre's cover on
/// its colour). The page zooms out of it like out of an album tile.
struct GenreCard: View {
    let tile: Tile
    /// Which place of the page the card stands in, for the zoom: the rail on Start and the "Alle" page are two places.
    var zoomRow = "rail"
    /// The card takes its column's width (a grid) instead of the rail's own.
    var fills = false
    @Environment(\.musicPush) private var push
    @Environment(\.swiftlyZoomPick) private var pick
    @Environment(\.horizontalSizeClass) private var sizeClass
    private var name: String { if case .genre(let name) = tile.target { name } else { tile.title } }

    var body: some View {
        Button {
            let route = MusicRoute.genre(name: name)
            pick?.note(route, row: zoomRow)
            push(route)
        } label: {
            GenreGridTile(name: name, images: tile.images, tintKey: tile.tintKey, zoomRow: zoomRow)
                .frame(width: fills ? nil : StartMetric.genreWidth(wide: Theme.isWide(sizeClass)))
        }
        .buttonStyle(Theme.PressButton())
    }
}
#endif

extension TileTarget {
    /// The page a tap opens: an album, playlist, artist, Lieblingssongs, a genre or an instant mix. An audiobook opens its Hörbuch page.
    var route: MusicRoute? {
        switch self {
        case .collection(let collection):
            switch collection.kind {
            case .album: .album(id: collection.id)
            case .playlist: .playlist(id: collection.id)
            case .artist: .artist(id: collection.id)
            case .audiobook: .audiobook(node: AudiobooksModel.bookNode(collection.id))
            }
        case .favourites: .favourites
        case .genre(let name): .genre(name: name)
        case .mix(let target): .mix(target)
        case .outside(let key): key.hasPrefix("album:") ? .outsideAlbum(key: key) : nil   // a new release outside the library
        }
    }
}

extension Tile {
    /// The genre a genre tile stands for: its page goes by the server's name, not by the shown one.
    var genreName: String { if case .genre(let name) = target { name } else { title } }
    /// The page a tap opens (see `TileTarget.route`).
    var route: MusicRoute? { target.route }
}
