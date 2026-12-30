import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

private typealias Tok = SwiftlyDesignTokens.Touch

/// **"Weiterhören" at the top of Start**: up to six things the listener heard last (iPad: eight), two columns, newest
/// first (the core decides what and in which order). No items, no grid: nothing is drawn, not even the gap.
///
/// Feel (ui-gefuehl): a tile presses with the Player's `PressButton` scale from the finger-down, the cover
/// stands inside the tile, nothing animates when the list changes under a refresh.
struct StartGrid: View {
    let items: [StartGridItem]

    private static let gap = CGFloat(Tok.musicStartGridGap)
    @Environment(\.horizontalSizeClass) private var sizeClass
    @Environment(\.dynamicTypeSize) private var typeSize
    private var wide: Bool { Theme.isWide(sizeClass) }
    static let most = 6   // token-lint: allow count: three rows on the phone

    var body: some View {
        if !items.isEmpty {
          VStack(alignment: .leading, spacing: StartMetric.titleToTiles) {
            if !wide {
                MusicRailHeader(title: String(localized: "Weiterhören"))
                    .frame(minHeight: SwiftlyRailTheme.linkRowHeight)
                    .padding(.horizontal, Theme.margin(wide: wide))
            }
            // An odd count leaves the last cell empty on the right; the column widths stay equal.
            // Regular width (iPad): four columns, so the eight tiles stand in two rows.
            // Columns come from the width the grid stands in (see `WidthColumns`).
            WidthColumns(wide: wide, margin: Theme.margin(wide: wide), gap: Self.gap, minTile: SwiftlyTokens.Size.gridTileStartMin,
                         compact: typeSize.isAccessibilitySize ? 1 : 2, regular: 4) { count in
                LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: Self.gap), count: count),
                          alignment: .leading, spacing: Self.gap) {
                    ForEach(wide ? items : Array(items.prefix(Self.most)), id: \.id) { StartGridTile(item: $0) }
                }
                .padding(.horizontal, Theme.margin(wide: wide))
                .padding(.bottom, StartMetric.gapBetweenRails + Self.gap)
            }
          }
            .accessibilityElement(children: .contain)
        }
    }
}

/// One compact tile: the square cover inside its left edge, the title in up to two lines.
struct StartGridTile: View {
    let item: StartGridItem
    @Environment(\.musicPush) private var push
    @Environment(\.swiftlyZoomPick) private var pick

    static let height: CGFloat = 64          // token-lint: allow template: tile of "Weiterhören"
    private static let inset = SwiftlyTokens.Spacing.sm
    private static let side = height - 2 * inset
    static let shape = RoundedRectangle(cornerRadius: SwiftlyCorner.tileSmall, style: .continuous)
    /// The tile name at the weight of the template; it grows with the text size and the tile grows with it (min height,
    /// equal heights per row).
    private static let titleFont = Font.appScaled(size: SwiftlyTokens.TypeScale.labelTile.size, weight: .semibold, relativeTo: .caption)

    var body: some View {
        Button { pick?.note(item.target.route, row: "start-grid"); open() } label: {
            HStack(spacing: 0) {
                cover
                    .frame(width: Self.side, height: Self.side)
                    .clipShape(RoundedRectangle(cornerRadius: SwiftlyTokens.Radius.thumb, style: .continuous))
                    .padding(.leading, Self.inset)
                WordSafeTitle(text: item.title, font: Self.titleFont, lines: 2)
                    .foregroundStyle(Theme.font)
                    .padding(.horizontal, 10)   // token-lint: allow cover to title, as the compact row
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .frame(maxWidth: .infinity, minHeight: Self.height, maxHeight: .infinity, alignment: .leading)   // equal heights in a row
            .background(SwiftlyTokens.Colors.surfaceTranslucent.color)
            .clipShape(Self.shape)
            .contentShape(Rectangle())
        }
        .buttonStyle(Theme.PressButton())
        .collectionMenu(item.target.route, shape: .small, place: "start-grid")
        .accessibilityLabel(Text(verbatim: item.title))
    }

    @ViewBuilder
    private var cover: some View {
        if item.kind == .favourites {
            // The page zooms out of the heart's square as an album does out of its cover.
            HeartCover(side: Self.side, glyph: 22)   // token-lint: allow template Herzbild in the small tile
                .musicZoomSource(item.target.route, row: "start-grid", corner: SwiftlyTokens.Radius.thumb)
        } else {
            CoverImage(urls: item.image, tintKey: item.tintKey, side: Self.side, symbol: item.kind == .artist ? NoCover.person : NoCover.music)
                .musicZoomSource(item.target.route, row: "start-grid", corner: SwiftlyTokens.Radius.thumb, images: item.image, tintKey: item.tintKey)
        }
    }

    private func open() {
        if case .collection(let collection) = item.target, collection.kind == .album {
            AlbumOpen.open(id: collection.id, trackCount: item.trackCount, push: push)
        } else if let route = item.target.route {
            push(route)
        }
    }
}

/// **A title that wraps only between words.** SwiftUI breaks a word that is wider than the line in the middle of it
/// ("Deflonesoundsy / stem"). When the longest word does not fit the width, the title takes one line and ends with an
/// ellipsis, like the other tiles do; otherwise it may use `lines` lines.
struct WordSafeTitle: View {
    let text: String
    let font: Font
    let lines: Int
    @State private var width: CGFloat = 0
    @State private var longest: CGFloat = 0

    /// Words that cannot break inside themselves. CJK runs wrap between characters, so they never force one line.
    /// Only the two longest by character count are measured (the widest word is among them): not one hidden Text per word.
    private var words: [String] {
        let unbreakable = text.components(separatedBy: .whitespacesAndNewlines).filter { word in
            !word.isEmpty && !word.unicodeScalars.contains { Self.wrapsAnywhere($0) }
        }
        return Array(unbreakable.sorted { $0.count > $1.count }.prefix(2))
    }

    private static func wrapsAnywhere(_ scalar: Unicode.Scalar) -> Bool {
        switch scalar.value {
        case 0x3040...0x30FF, 0x3400...0x4DBF, 0x4E00...0x9FFF, 0xAC00...0xD7AF, 0xF900...0xFAFF, 0xFF00...0xFFEF: true
        default: false
        }
    }

    var body: some View {
        Text(verbatim: text)
            .font(font)
            .lineLimit(width > 0 && longest > width ? 1 : lines)
            .multilineTextAlignment(.leading)
            .frame(maxWidth: .infinity, alignment: .leading)
            .onGeometryChange(for: CGFloat.self, of: { $0.size.width }, action: { width = $0 })
            .background(alignment: .leading) {
                // Every word on its own line, never shown: the widest one is what the title has to fit.
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(Array(words.enumerated()), id: \.offset) { _, word in
                        Text(verbatim: word).font(font).lineLimit(1).fixedSize()
                    }
                }
                .hidden()
                .onGeometryChange(for: CGFloat.self, of: { $0.size.width }, action: { longest = $0 })
                .accessibilityHidden(true)
            }
    }
}
