import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

// The lists of the Apple TV pages: the grid from edge to edge, the rows with a cover, a rail of tiles, and the column that
// comes to rest with a heading at its top. Every page takes them from here; the focus stays the page's (`Place`).

// MARK: - Tiles

/// A tile as a button: a press opens (or asks for what the library lacks), the remote's play button plays at once.
struct MusicTVTileButton<Place: Hashable>: View {
    let entry: MusicTVEntry
    @FocusState.Binding var focus: Place?
    let place: Place
    /// The page's own way for a press (a hit is remembered, a missing release is asked for through its page's model).
    var press: ((MusicTVEntry) -> Void)?
    var width = MusicTVSpec.tile
    @Environment(\.musicPush) private var push

    var body: some View {
        Button {
            if let press { press(entry) } else { MusicTVPlay.shared.press(entry, push: push) }
        } label: { MusicTVTile(entry: entry, width: width) }
            .buttonStyle(TileStyle())
            .focused($focus, equals: place)
            .musicTVTileMenu(entry)
            .musicTVPlayKey(!entry.isOutside && focus == place) { MusicTVPlay.shared.play(entry.target, push: push) }
    }
}

/// **Tiles from edge to edge**, six in a row, the rows at one pitch so nothing moves while more arrive.
struct MusicTVGrid<Place: Hashable>: View {
    let entries: [MusicTVEntry]
    var end = ListEnd.complete
    /// Where the first row stands on the screen.
    let top: CGFloat
    var columns = MusicTVSpec.gridColumns
    var leading = Theme.edgePage
    @FocusState.Binding var focus: Place?
    let mark: (String) -> Place
    var press: ((MusicTVEntry) -> Void)?
    var more: () -> Void = {}
    var retry: () -> Void = {}

    private var pitch: CGFloat { entries.allSatisfy(\.isArtist) ? MusicTVSpec.artistPitch : MusicTVSpec.gridPitch }

    var body: some View {
        // The core hands out a hundred at a time; the next page is asked for five rows before the end.
        let last = Set(entries.suffix(30).map(\.id))
        ScrollView(.vertical) {
            LazyVGrid(columns: Array(repeating: GridItem(.fixed(MusicTVSpec.tile), spacing: MusicTVSpec.gridGap), count: columns),
                      alignment: .leading, spacing: 0) {
                ForEach(entries) { entry in
                    MusicTVTileButton(entry: entry, focus: $focus, place: mark(entry.id), press: press)
                        .frame(height: pitch, alignment: .top)
                        .onAppear { if end.wantsMore, last.contains(entry.id) { more() } }
                }
            }
            .padding(.leading, leading)
            .padding(.trailing, Theme.edgePage)
            .padding(.top, SwiftlyTokens.TV.Spacing.tileGap)
            MusicListEnd(end: end, retry: retry, more: more, look: MusicPartsA.statusLook)
                .padding(.bottom, SwiftlyTokens.TV.Spacing.headerTop)
        }
        .scrollIndicators(.hidden)
        .mask { MusicTVTopFade(height: SwiftlyTokens.TV.Spacing.tileGap) }
        .padding(.top, top - SwiftlyTokens.TV.Spacing.tileGap)
        .focusSection()
    }
}

/// The soft upper end of everything that scrolls under a fixed head.
struct MusicTVTopFade: View {
    let height: CGFloat

    var body: some View {
        let black = SwiftlyTokens.Colors.baseBlack.color
        VStack(spacing: 0) {
            LinearGradient(colors: [black.opacity(0), black], startPoint: .top, endPoint: .bottom).frame(height: height)
            black
        }
    }
}

/// The shape of a grid while its first page loads; nothing to focus.
struct MusicTVGridPlaceholder: View {
    var round = false
    let top: CGFloat

    var body: some View {
        VStack(alignment: .leading, spacing: (round ? MusicTVSpec.artistPitch : MusicTVSpec.gridPitch) - MusicTVSpec.tile) {
            ForEach(0 ..< 2, id: \.self) { _ in
                HStack(spacing: MusicTVSpec.gridGap) {
                    ForEach(0 ..< MusicTVSpec.gridColumns, id: \.self) { _ in
                        SwiftlySkeleton(corner: round ? MusicTVSpec.tile / 2 : MusicTVSpec.tileCorner).frame(width: MusicTVSpec.tile, height: MusicTVSpec.tile)
                    }
                }
            }
        }
        .padding(.leading, Theme.edgePage)
        .padding(.top, top)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("Lädt"))
    }
}

// MARK: - A rail in a column

/// One heading with its tiles beside a sleeve or the keyboard. `growth`: the room at the left a focused tile needs.
struct MusicTVRail<Place: Hashable>: View {
    let title: String
    let entries: [MusicTVEntry]
    @FocusState.Binding var focus: Place?
    let mark: (String) -> Place
    var growth = MusicTVSpec.railGrowth
    var gap = MusicTVSpec.railTileGap
    var height = MusicTVSpec.railBlock
    var press: ((MusicTVEntry) -> Void)?
    /// Places beside the column: whoever comes from there lands where the page says.
    var beside: (Place) -> Bool = { _ in false }
    /// The tile at the front of the row.
    @State private var front: String?

    /// The scroll surface clips: its own room above the tiles, taken from the heading's distance.
    private static var air: CGFloat { SwiftlyTokens.TV.Spacing.sm }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            MusicTVBlockTitle(title: title)
                .padding(.leading, growth)
                .frame(height: MusicTVSpec.railTitle - Self.air, alignment: .top)
            ScrollView(.horizontal) {
                LazyHStack(alignment: .top, spacing: gap) {
                    ForEach(entries) { entry in
                        MusicTVTileButton(entry: entry, focus: $focus, place: mark(entry.id), press: press)
                    }
                }
                .scrollTargetLayout()
                .padding(.top, Self.air)
                .frame(maxHeight: .infinity, alignment: .top)
            }
            .scrollPosition(id: $front, anchor: .leading)
            .contentMargins(.leading, growth, for: .scrollContent)
            .contentMargins(.trailing, Theme.edgePage, for: .scrollContent)
            .scrollIndicators(.hidden)
            .focusSection()
        }
        .frame(height: height, alignment: .top)
        // From above or below the focus lands on the tile under the heading, as in the Player: tvOS takes one further right.
        .onChange(of: focus) { before, now in
            guard let before, let now, !beside(before) else { return }
            let places = entries.map { mark($0.id) }
            guard places.contains(now), !places.contains(before) else { return }
            let first = entries.first { $0.id == front } ?? entries[0]
            if mark(first.id) != now { focus = mark(first.id) }
        }
    }
}

/// The heading over rows and tiles in a column.
struct MusicTVBlockTitle: View {
    let title: String

    var body: some View {
        Text(verbatim: title)
            .font(MusicTVType.blockTitle)
            .foregroundStyle(SwiftlyTokens.Colors.textOnGlass.color)
            .lineLimit(1)
            .accessibilityAddTraits(.isHeader)
    }
}

/// **A column of blocks, each with one place of rest**: its heading at the top. The block that holds the focus decides, never the
/// focus engine: that proposed a little more or less with every sideways step, and the column jumped between two rows. The last
/// block rests as low as the content ends, so the row above it stays in sight.
struct MusicTVShelf<Content: View>: View {
    /// The height of every block, in order.
    let heights: [CGFloat]
    /// Where the first heading stands on the screen.
    let top: CGFloat
    /// The block with the focus; `nil` while it is elsewhere: the column stays where it is.
    let at: Int?
    /// Whether the column has left its beginning.
    var scrolled: (Bool) -> Void = { _ in }
    /// Counts up when the column has to go back to its beginning.
    var toTop = 0
    @ViewBuilder let content: Content

    @State private var rest = MusicTVRest()
    @State private var position = ScrollPosition(edge: .top)

    var body: some View {
        let window = Theme.screenHeight - top
        ScrollView(.vertical) {
            VStack(alignment: .leading, spacing: 0) { content }
                .frame(maxWidth: .infinity, alignment: .topLeading)
                .padding(.top, MusicTVSpec.listFadeTop)
                .padding(.bottom, MusicTVRest.air(heights, window: window))
        }
        .scrollPosition($position)
        .scrollTargetBehavior(MusicTVHeld(rest: rest))
        .scrollIndicators(.hidden)
        .onScrollGeometryChange(for: Bool.self) { $0.contentOffset.y + $0.contentInsets.top > 1 } action: { _, now in scrolled(now) }
        .onChange(of: at) { _, block in
            guard let block, heights.indices.contains(block) else { return }
            go(to: MusicTVRest.places(heights, window: window)[block])
        }
        .onChange(of: toTop) { _, _ in go(to: 0) }
        .mask { MusicTVTopFade(height: MusicTVSpec.listFadeTop) }
        .padding(.top, top - MusicTVSpec.listFadeTop)
    }

    private func go(to y: CGFloat) {
        guard rest.y != y else { return }
        rest.y = y
        withAnimation(Theme.motion(SwiftlyMotion.standard)) { position.scrollTo(y: y) }
    }
}

/// Where a shelf rests now. A class: the scroll view asks for it in the middle of a focus move, before the page is built again.
final class MusicTVRest {
    var y: CGFloat = 0

    /// The place of every block: its beginning, but never further than the last block needs to stand whole. Two blocks that fit
    /// the window but for a few points share the beginning of the first.
    static func places(_ heights: [CGFloat], window: CGFloat) -> [CGFloat] {
        var starts: [CGFloat] = [0]
        for height in heights.dropLast() { starts.append((starts.last ?? 0) + height) }
        let end = max(heights.reduce(0, +) - window, 0)
        let last = starts.first { abs($0 - end) <= near } ?? end
        return starts.map { min($0, last) }
    }

    /// What the content lacks below for the last place.
    static func air(_ heights: [CGFloat], window: CGFloat) -> CGFloat {
        max((places(heights, window: window).last ?? 0) + window - heights.reduce(0, +), 0)
    }

    private static let near = SwiftlyTokens.TV.Spacing.sm
}

/// The shelf's scroll view goes nowhere by itself.
private struct MusicTVHeld: ScrollTargetBehavior {
    let rest: MusicTVRest
    func updateTarget(_ target: inout ScrollTarget, context: TargetContext) { target.rect.origin.y = rest.y }
}

/// Start: rests on the beginning of a block, the one nearest to where the focus engine wanted to go, as in the Player.
struct MusicTVStops: ScrollTargetBehavior {
    let heights: [CGFloat]

    func updateTarget(_ target: inout ScrollTarget, context: TargetContext) {
        var stops: [CGFloat] = [0]
        for height in heights.dropLast() { stops.append((stops.last ?? 0) + height) }
        let wanted = target.rect.minY
        target.rect.origin.y = stops.min { abs($0 - wanted) < abs($1 - wanted) } ?? 0
    }
}

// MARK: - Songs with a cover

/// One song: its number (the bars while it plays), cover, title, artist, time. The white surface is the row style's.
struct MusicTVSongLine: View {
    let song: MusicTVSong
    /// `nil`: no number column (Bibliothek, Suche).
    var number: Int?
    var numberWidth = MusicTVSpec.songNumber
    /// The row is as wide as the page: the album stands in its second half.
    var wide = false
    @Environment(\.isFocused) private var focused

    var body: some View {
        HStack(spacing: 0) {
            if let number {
                Group {
                    if song.playing { bars } else {
                        Text(verbatim: "\(number)").font(MusicTVType.rowNumber).monospacedDigit().opacity(MusicTVSpec.numberQuiet)
                    }
                }
                .frame(width: numberWidth, alignment: .leading)
            }
            CoverImage(urls: song.images, tintKey: song.tintKey, side: MusicTVSpec.coverRowCover)
                .clipShape(RoundedRectangle(cornerRadius: SwiftlyTVLook.rowCover, style: .continuous))
            VStack(alignment: .leading, spacing: 0) {
                Text(verbatim: song.title).font(MusicTVType.coverRowTitle).foregroundStyle(accent)
                if let line = song.line, !line.isEmpty {
                    Text(verbatim: line).font(MusicTVType.rowSecond).opacity(MusicTVSpec.onGroundQuiet)
                }
            }
            .lineLimit(1)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.leading, SwiftlyTokens.TV.Spacing.md)
            if wide {
                Text(verbatim: song.album ?? "").font(MusicTVType.meta).opacity(MusicTVSpec.onGroundQuiet).lineLimit(1)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.leading, SwiftlyTokens.TV.Spacing.md)
            }
            if number == nil, song.playing { bars.padding(.leading, SwiftlyTokens.TV.Spacing.md) }
            if let time = song.time {
                Text(verbatim: time).font(MusicTVType.rowNumber).monospacedDigit().opacity(MusicTVSpec.numberQuiet)
                    .padding(.leading, SwiftlyTokens.TV.Spacing.md)
            }
        }
        .padding(.leading, number == nil ? MusicTVSpec.coverRowInset : MusicTVSpec.cardTrailing)
        .padding(.trailing, MusicTVSpec.cardTrailing)
        .frame(height: MusicTVSpec.coverRow)
        .contentShape(Rectangle())
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: [song.title, song.line, song.time].compactMap { $0 }.joined(separator: ", ")))
        .accessibilityValue(song.playing ? Text("Läuft gerade") : Text(verbatim: ""))
    }

    private var bars: some View {
        MusicPlayingBars(size: Theme.tabGlyph).foregroundStyle(accent)
    }

    /// The running song in the accent; on the white focus surface every row is dark.
    private var accent: Color {
        if focused { return Theme.reason }
        return song.playing ? Theme.accent : SwiftlyTokens.Colors.textOnGlass.color
    }

    /// Room for the digits of the longest number.
    static func numberWidth(_ count: Int) -> CGFloat { count > 999 ? MusicTVSpec.coverRowNumberWide : MusicTVSpec.songNumber }
}

/// **A list of songs with covers**, beside a sleeve or from edge to edge. Rows of one height in a lazy stack, so a thousand
/// songs cost what the screen shows; a list that runs on fades out over its last two rows.
struct MusicTVSongList<Place: Hashable>: View {
    let songs: [MusicTVSong]
    var numbered = true
    var end = ListEnd.complete
    let top: CGFloat
    let leading: CGFloat
    let width: CGFloat
    var pitch = MusicTVSpec.coverRowPitch
    /// Beside a sleeve the last two rows fade; a page of its own runs over the edge of the screen like its grids.
    var fades = true
    @FocusState.Binding var focus: Place?
    let mark: (String) -> Place
    let play: (MusicTVSong) -> Void
    /// What a long press offers.
    var actions: (MusicTVSong) -> MusicTVSongActions? = { _ in nil }
    var more: () -> Void = {}
    var retry: () -> Void = {}

    var body: some View {
        let fade = MusicTVListFade(top: top, row: pitch, count: fades ? songs.count : 0)
        let numberWidth = MusicTVSongLine.numberWidth(songs.count)
        let last = Set(songs.suffix(30).map(\.id))
        ScrollView(.vertical) {
            LazyVStack(alignment: .leading, spacing: 0) {
                ForEach(Array(songs.enumerated()), id: \.element.rowKey) { at, song in
                    Button { play(song) } label: { MusicTVSongLine(song: song, number: numbered ? at + 1 : nil, numberWidth: numberWidth, wide: !fades) }
                        .buttonStyle(.tvRow(tall: true))
                        .focused($focus, equals: mark(song.id))
                        .musicTVSongMenu(actions(song))
                        .frame(height: pitch, alignment: .top)
                        .onAppear { if end.wantsMore, last.contains(song.id) { more() } }
                }
                MusicListEnd(end: end, retry: retry, more: more, look: MusicPartsA.statusLook)
            }
        }
        .scrollIndicators(.hidden)
        .contentMargins(.top, MusicTVSpec.listFadeTop, for: .scrollContent)
        // A focused row comes to rest above the fade, never in it.
        .contentMargins(.bottom, fade.runsOn ? fade.bottom : SwiftlyTokens.TV.Spacing.xl, for: .scrollContent)
        .mask { fade }
        .frame(width: width)
        .padding(.top, top - MusicTVSpec.listFadeTop)
        .focusSection()   // before the padding: a section reaching under the left column would take its presses
        .padding(.leading, leading)
    }
}

/// **The ends of a list of rows**: soft at the top, and where the list runs on, its last two seen rows fade away.
struct MusicTVListFade: View {
    /// Where the first row stands on the screen.
    let top: CGFloat
    let row: CGFloat
    let count: Int
    /// What stands between the rows ("CD 2").
    var extra: CGFloat = 0

    private var room: CGFloat { Theme.screenHeight - top }
    var runsOn: Bool { CGFloat(count) * row + extra > room }
    /// The last two whole rows and what is left of the screen under them.
    var bottom: CGFloat { room - ((room / row).rounded(.down) - 2) * row }

    var body: some View {
        let black = SwiftlyTokens.Colors.baseBlack.color
        VStack(spacing: 0) {
            MusicTVTopFade(height: MusicTVSpec.listFadeTop)
            if runsOn {
                // Half and a sixth, as drawn for the middle of the last two rows; gone below them.
                LinearGradient(stops: [.init(color: black, location: 0),
                                       .init(color: black.opacity(0.5), location: 0.5 * row / bottom),
                                       .init(color: black.opacity(0.16), location: 1.5 * row / bottom),
                                       .init(color: black.opacity(0), location: 2 * row / bottom)],
                               startPoint: .top, endPoint: .bottom)
                    .frame(height: bottom)
            }
        }
    }
}

/// Rows on their way; nothing to focus.
struct MusicTVSongsPlaceholder: View {
    let top: CGFloat
    let leading: CGFloat
    let width: CGFloat
    var pitch = MusicTVSpec.coverRowPitch

    var body: some View { MusicTVLate { rows } }

    private var rows: some View {
        VStack(spacing: pitch - MusicTVSpec.coverRow) {
            ForEach(0 ..< 6, id: \.self) { _ in
                HStack(spacing: SwiftlyTokens.TV.Spacing.md) {
                    SwiftlySkeleton(corner: SwiftlyTVLook.rowCover).frame(width: MusicTVSpec.coverRowCover, height: MusicTVSpec.coverRowCover)
                    VStack(alignment: .leading, spacing: SwiftlyTokens.TV.Spacing.xs) {
                        SwiftlySkeletonBar(width: width * 0.3, height: SwiftlyTokens.TV.Spacing.md)
                        SwiftlySkeletonBar(width: width * 0.2, height: SwiftlyTokens.TV.Spacing.sm)
                    }
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, MusicTVSpec.coverRowInset)
                .frame(height: MusicTVSpec.coverRow)
            }
        }
        .frame(width: width)
        .padding(.top, top)
        .padding(.leading, leading)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("Lädt"))
    }
}

// MARK: - Genres

/// A genre: its colour, the name and a cover of it, as the iPhone's wide card; without a cover its glyph.
struct MusicTVGenreTile: View {   // lint-components: allow Music-only card, the package tile has no TV size
    let genre: MusicTVGenreItem
    let width: CGFloat
    @Environment(\.isFocused) private var focused

    var body: some View {
        HStack(spacing: SwiftlyTokens.TV.Spacing.sm) {
            Text(verbatim: genre.name)
                .font(MusicTVType.genre)
                .foregroundStyle(focused ? Theme.reason : Theme.font)
                .lineLimit(2)
                .minimumScaleFactor(0.8)   // token-lint: allow a long genre name
                .frame(maxWidth: .infinity, alignment: .leading)
            if let images = genre.images {
                CoverImage(urls: images, tintKey: genre.tintKey, side: MusicTVSpec.genreGlyph)
                    .clipShape(RoundedRectangle(cornerRadius: SwiftlyTVLook.genreCover, style: .continuous))
            } else {
                Image(icon: GenreLook.icon(for: genre.name), size: MusicTVSpec.genreSign)
                    .font(.app(size: MusicTVSpec.genreSign))
                    .foregroundStyle((focused ? Theme.reason : Theme.font).opacity(MusicTVSpec.genreSignRest))
                    .frame(width: MusicTVSpec.genreGlyph, height: MusicTVSpec.genreGlyph)
            }
        }
        .padding(.leading, MusicTVSpec.genreInset)
        .padding(.trailing, (MusicTVSpec.genreHeight - MusicTVSpec.genreGlyph) / 2)
        .frame(width: width, height: MusicTVSpec.genreHeight)
        .background {
            if focused { SwiftlyPartsTheme.tvFocusWhite } else { GenreLook.color(for: genre.name) }
        }
        .clipShape(RoundedRectangle(cornerRadius: SwiftlyTVLook.card, style: .continuous))
        .animation(Theme.focusAnimation, value: focused)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: genre.name))
    }
}

struct MusicTVGenreItem: Identifiable, Equatable {
    let name: String
    let images: ImageUrls?
    let tintKey: String?
    var id: String { name }

    init(_ genre: GenreTile) { name = genre.name; images = genre.images; tintKey = genre.tintKey }

    init(_ tile: Tile) {
        images = tile.images ?? tile.mosaic.first
        tintKey = tile.tintKey
        if case .genre(let name) = tile.target { self.name = name } else { name = tile.title }
    }
}

/// Genres, three in a row, in the width the page gives.
struct MusicTVGenres<Place: Hashable>: View {
    let genres: [MusicTVGenreItem]
    let width: CGFloat
    @FocusState.Binding var focus: Place?
    let mark: (String) -> Place
    /// A tile came into sight (paging).
    var seen: (MusicTVGenreItem) -> Void = { _ in }
    @Environment(\.musicPush) private var push

    var body: some View {
        let side = (width - CGFloat(MusicTVSpec.genreColumns - 1) * MusicTVSpec.genreGap) / CGFloat(MusicTVSpec.genreColumns)
        LazyVGrid(columns: Array(repeating: GridItem(.fixed(side), spacing: MusicTVSpec.genreGap), count: MusicTVSpec.genreColumns),
                  alignment: .leading, spacing: MusicTVSpec.genreGap) {
            ForEach(genres) { genre in
                Button { push(.genre(name: genre.name)) } label: {
                    MusicTVGenreTile(genre: genre, width: side)
                }
                .buttonStyle(TileStyle())
                .focused($focus, equals: mark(genre.id))
                .musicTVPlayKey(focus == mark(genre.id)) { MusicTVPlay.shared.play(.genre(name: genre.name), push: push) }
                .onAppear { seen(genre) }
            }
        }
        .focusSection()
    }
}
