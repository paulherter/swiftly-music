import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// The end of an album: date, "11 Songs, 43 Minuten", label; a line the server does not know is left out.
struct AlbumFooter: View {
    let date: String?
    let summary: String?
    let label: String?

    private var lines: [String] { [date, summary, label].compactMap { $0 }.filter { !$0.isEmpty } }

    var body: some View {
        if !lines.isEmpty {
            VStack(alignment: .leading, spacing: 2) {   // token-lint: allow template lines 18 apart
                ForEach(Array(lines.enumerated()), id: \.offset) { _, line in
                    Text(verbatim: line)
                        .growing(Theme.captionDefaultStep)
                        .foregroundStyle(Theme.fontVeryQuiet)
                        .lineLimit(2)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, Theme.edgeSpacing)
            .padding(.top, SwiftlyTokens.Spacing.page)
            .accessibilityElement(children: .combine)
        }
    }
}

/// "Mehr von <Künstler>": the artist's other albums and singles under an album. It stands only when the core has some.
struct MoreByArtistRail: View {
    let moreBy: MoreBy

    var body: some View {
        ContentRail(title: moreBy.title) { side in
            ForEach(moreBy.albums, id: \.id) { card in
                StableRow(row: card, extra: AnyHashable(side)) { card in AlbumCardTile(card: card, side: side) }
                    .equatable()
            }
        }
    }
}

/// A rail of a content page: the shared heading and tiles at Start's sizes and distances, 36 pt below what comes before.
struct ContentRail<Tiles: View>: View {
    let title: String
    var all: (() -> Void)?
    @ViewBuilder let tiles: (CGFloat) -> Tiles
    @Environment(\.wide) private var wide

    var body: some View {
        VStack(alignment: .leading, spacing: StartMetric.titleToTiles) {
            MusicRailHeader(title: title, all: all)
                .frame(minHeight: SwiftlyRailTheme.linkRowHeight)
                .padding(.horizontal, Theme.margin(wide: wide))
            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(alignment: .top, spacing: Theme.tileSpacing) { tiles(StartMetric.tileSide(wide: wide)) }
                    .padding(.horizontal, Theme.margin(wide: wide))
            }
        }
        .padding(.top, StartMetric.gapBetweenRails)
    }
}
