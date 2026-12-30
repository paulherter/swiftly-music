import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

/// **The column at the right edge**: the song, its lyrics or the queue, as the two glyphs in the floating player say. It stands free
/// under the top row and over the player and is always there; only a narrow window lays it over the page.
struct WideSideColumn: View {
    let now: NowPlayingSource
    @Binding var pane: WidePane
    /// It lies over the page, which must not show through the lines.
    let over: Bool

    private static let fill = 0.06   // token-lint: allow template: surface of the column
    private static let edge = 0.14   // token-lint: allow template: hairline of the column
    /// The panes keep the phone's margin of 28; in here a line begins 16 from the column's edge.
    private static let pull = QueueMetric.side - SwiftlyTokens.Spacing.lg
    /// The small song stands as far from the upper edge as from the sides; the lines run out in that strip.
    private static let top = SwiftlyTokens.Spacing.lg

    private var head: PaneHead {
        PaneHead(height: Self.top + WideColumnSong.height, clear: 0, fade: Self.top, view: AnyView(WideColumnSong(now: now).padding(.top, Self.top)))
    }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: SwiftlyCorner.area, style: .continuous)
        GeometryReader { box in
            ZStack(alignment: .top) {
                switch pane {
                case .song:
                    WideSongPane(now: now, showLyrics: { pane = .lyrics }).transition(.opacity)
                case .lyrics, .queue:
                    WidePaneStack(now: now, pane: pane, height: box.size.height, head: head)
                        .frame(width: box.size.width + 2 * Self.pull)
                        .padding(.horizontal, -Self.pull)
                        .transition(.opacity)
                }
            }
            .frame(width: box.size.width, height: box.size.height, alignment: .top)
        }
        .animation(SwiftlyMotion.animation(.select, reduceMotion: Theme.motionReduced), value: pane)
        .frame(width: WideMetric.column)
        .background(PlayerInk.white.opacity(Self.fill), in: shape)
        .background(over ? Theme.reason : .clear, in: shape)
        .clipShape(shape)
        .overlay { shape.strokeBorder(PlayerInk.white.opacity(Self.edge), lineWidth: SwiftlyTokens.Size.edgeHairline).allowsHitTesting(false) }
        .contentShape(shape)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("wide-column")
    }
}

/// The two panes over each other; the shown one fades in and the other one goes.
struct WidePaneStack: View {
    let now: NowPlayingSource
    let pane: WidePane
    let height: CGFloat
    /// The type size of the lyrics; `nil`: the column's.
    var lineSize: CGFloat?
    var head: PaneHead?

    var body: some View {
        panes(max(height, 0))
            .animation(SwiftlyMotion.animation(.select, reduceMotion: Theme.motionReduced), value: pane)
    }

    private func panes(_ height: CGFloat) -> some View {
        ZStack(alignment: .top) {
            switch pane {
            case .song:
                EmptyView()   // the column's own page
            case .lyrics:
                LyricsPane(now: now, active: true, size: PaneSize(height: height, visible: height), wide: true, lineSize: lineSize, quiet: head != nil, head: head)
                    .transition(.opacity)
            case .queue:
                queue
                    .frame(height: height, alignment: .top)
                    .transition(.opacity)
            }
        }
        .frame(maxWidth: .infinity)
        .frame(height: height, alignment: .top)
        .mask {
            // The lines run out at the lower edge; the panes bring their own upper one.
            VStack(spacing: 0) {
                Color.black   // token-lint: allow soft edge mask
                PaneEdge(rising: false).frame(height: pane == .lyrics && now.lyrics.credited ? 0 : PaneEdge.bottom)
            }
        }
    }

    private var queue: some View {
        QueuePane(now: now, active: true, form: head != nil ? .column : .big, head: head)
    }
}

/// Title and artist of the running song, each a way of its own, with the plus beside them.
private struct WideSongWords: View {
    let now: NowPlayingSource
    let title: CGFloat
    let weight: Font.Weight
    @Environment(\.musicPush) private var push

    private static let tool: CGFloat = 20   // token-lint: allow template: plus in the column

    private var artistWay: ((CGRect) -> Void)? {
        let artists = now.artists
        if !ArtistPick.reachable(artists).isEmpty { return { WideMenus.artists(artists, at: $0) { push(.artist(id: $0)) } } }
        return now.artistId.map { id in { _ in push(.artist(id: id)) } }
    }

    var body: some View {
        HStack(spacing: 0) {
            VStack(alignment: .leading, spacing: 2) {   // token-lint: allow template: title to artist, as a queue row
                WideWord(way: now.albumId.map { id in { _ in push(.album(id: id)) } }) {
                    Text(verbatim: now.title).growing(title, weight).foregroundStyle(PlayerInk.white).lineLimit(1)
                }
                .accessibilityLabel(Text(verbatim: now.title))
                if !now.artist.isEmpty {
                    WideWord(way: artistWay) {
                        Text(verbatim: now.artist).growing(Theme.captionDefaultStep).foregroundStyle(PlayerInk.quiet).lineLimit(1)
                    }
                    .accessibilityLabel(Text(verbatim: now.artist))
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            MusicPlusButton(id: now.id, on: now.isFavorite, glyph: Self.tool, side: SwiftlyTokens.Size.playerGlass, disc: true) { now.toggleFavorite() }
        }
        .dynamicTypeSize(...playerTextCap)
    }
}

/// The running song over lyrics and queue: its small cover and its words.
private struct WideColumnSong: View {
    let now: NowPlayingSource
    static let cover: CGFloat = 56    // token-lint: allow template: small cover of the column
    static let height = cover + SwiftlyTokens.Spacing.sm

    var body: some View {
        HStack(spacing: SwiftlyTokens.Spacing.md) {
            WideColumnCover(now: now, corner: SwiftlyTokens.Radius.tile).frame(width: Self.cover, height: Self.cover)
            WideSongWords(now: now, title: Theme.listTitleStep.size, weight: .semibold)
        }
        .padding(.leading, QueueMetric.side)   // on the rows' own line
        .padding(.trailing, QueueMetric.side - SwiftlyTokens.Spacing.sm)
        .frame(height: Self.height, alignment: .top)
    }
}

private struct WideColumnCover: View {
    let now: NowPlayingSource
    let corner: CGFloat

    var body: some View {
        GeometryReader { box in
            SongFade(value: now.coverValue, opaque: { $0.image != nil }) { song in
                SheetCover(image: song.image, glyph: song.pending ? nil : WideBarMetric.coverGlyph)
                    .frame(width: box.size.width, height: box.size.width)
            }
        }
        .aspectRatio(1, contentMode: .fit)
        .clipShape(RoundedRectangle(cornerRadius: corner, style: .continuous))
        .accessibilityHidden(true)
    }
}

/// **"Song"**: the cover as wide as the column, its words, a look into the lyrics, its album and who plays.
private struct WideSongPane: View {
    let now: NowPlayingSource
    let showLyrics: () -> Void
    @Environment(\.musicPush) private var push

    private static let title: CGFloat = 21      // token-lint: allow template: title under the column's cover
    private static let heading: CGFloat = 15    // token-lint: allow template: heading inside the column
    private static let row: CGFloat = 56        // token-lint: allow template: row of the column
    private static let glyph: CGFloat = 16      // token-lint: allow template: arrow of a row

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                WideColumnCover(now: now, corner: SwiftlyTokens.Radius.tile)
                WideSongWords(now: now, title: Self.title, weight: .bold)
                    .padding(.leading, SwiftlyTokens.Spacing.sm)
                    .padding(.vertical, SwiftlyTokens.Spacing.md)
                LyricsCard(now: now, open: showLyrics)
                about
            }
            .padding(.horizontal, WideMetric.columnInset)
            .padding(.top, WideMetric.columnInset)
            .padding(.bottom, SwiftlyTokens.Spacing.lg)
        }
        .scrollIndicators(.hidden)
        .modifier(WideScrollCalm())
    }

    /// The song's album and everyone on it who has a page.
    @ViewBuilder private var about: some View {
        let artists = ArtistPick.reachable(now.artists)
        if now.albumId != nil || !artists.isEmpty {
            heading(Text("Über den Song"))
            if let album = now.albumId, !now.album.isEmpty {
                WideColumnRow(title: now.album, line: String(localized: "Album"), arrow: true, open: { push(.album(id: album)) }) {
                    WideColumnCover(now: now, corner: SwiftlyTokens.Radius.thumb).frame(width: QueueMetric.cover, height: QueueMetric.cover)
                }
            }
            ForEach(artists, id: \.name) { artist in
                WideColumnRow(title: artist.name, line: String(localized: "Künstler"), arrow: true, open: { if let id = artist.id { push(.artist(id: id)) } }) {
                    CoverImage(urls: nil, tintKey: nil, side: QueueMetric.cover, symbol: NoCover.person).clipShape(Circle())
                }
            }
        }
    }

    private func heading(_ text: Text) -> some View {
        text.growing(Self.heading, .bold)
            .foregroundStyle(PlayerInk.white)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, SwiftlyTokens.Spacing.sm)
            .padding(.top, SwiftlyTokens.Spacing.xl)
            .padding(.bottom, SwiftlyTokens.Spacing.xs)
            .accessibilityAddTraits(.isHeader)
    }
}

/// A row of the column: a picture, a name, a quiet line; lit under the pointer.
private struct WideColumnRow<Art: View>: View {
    let title: String
    let line: String?
    var arrow = false
    let open: () -> Void
    @ViewBuilder let art: () -> Art
    @State private var hovers = false

    var body: some View {
        Button(action: open) {
            HStack(spacing: QueueMetric.coverGap) {
                art().accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {   // token-lint: allow template: title to artist, as a queue row
                    Text(verbatim: title).growing(Theme.listTitleStep).foregroundStyle(PlayerInk.white)
                    if let line { Text(verbatim: line).growing(Theme.captionDefaultStep).foregroundStyle(PlayerInk.quiet) }
                }
                .lineLimit(1)
                .frame(maxWidth: .infinity, alignment: .leading)
                if arrow {
                    Image(icon: "chevron.right", size: Theme.chevronSize).font(.app(size: Theme.chevronSize)).foregroundStyle(PlayerInk.quiet).accessibilityHidden(true)
                }
            }
            .padding(.horizontal, SwiftlyTokens.Spacing.sm)
            .frame(height: QueueMetric.rowHeight)
            .background(PlayerInk.white.opacity(hovers ? 0.09 : 0), in: RoundedRectangle(cornerRadius: SwiftlyTokens.Radius.tile, style: .continuous))   // token-lint: allow template: row under the pointer
            .contentShape(Rectangle())
        }
        .buttonStyle(Theme.PressButton(.wide))
        .modifier(WideHover(on: $hovers))
        .accessibilityElement(children: .combine)
        .dynamicTypeSize(...playerTextCap)
    }
}

/// The ground made from the running cover, filling its place; reads the wash in a body of its own.
struct WideCoverGround: View {
    let now: NowPlayingSource

    var body: some View {
        let _ = now.washRevision
        CoverGroundView(wash: now.wash)
            .id(now.washSong)
            .transition(.opacity)
            .animation(SwiftlyMotion.animation(.backdrop, reduceMotion: Theme.motionReduced), value: now.washSong)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }
}
