import SwiftlyDesign
import SwiftUI
import SwiftlyMusicCore

/// The 44 pt target of a deep page's trailing header button with the shared 40 pt glass disc inside it (the Player's
/// detail header: back and share on the same disc).
extension View {
    func pageGlassDisc() -> some View {
        frame(width: SwiftlyTokens.Size.controlHeight, height: SwiftlyTokens.Size.controlHeight)
            .background {
                Color.clear
                    .frame(width: SwiftlyTokens.Size.playerGlass, height: SwiftlyTokens.Size.playerGlass)
                    .swiftlyGlass(.knopf, in: Circle())
            }
            .contentShape(Rectangle())
    }
}

enum PageGlassDisc {
    /// How far the 44 pt target reaches past the 40 pt disc on each side.
    static let reach = (SwiftlyTokens.Size.controlHeight - SwiftlyTokens.Size.playerGlass) / 2
}

/// One list row that is only rebuilt when what it shows changes: `Equatable` on the row record (id, playing, favourite,
/// title, ... all live in it) and on `extra` (what the page adds outside the record). The page's closures are NOT compared,
/// so a parent update that changes nothing visible costs one `==` per row instead of a new `SongActions` and a rebuilt
/// swipe row. Album tracks and song rows of every list page use this one host.
@MainActor
struct StableRow<Row: Equatable, Content: View>: View, @MainActor Equatable {
    let row: Row
    var extra: AnyHashable?
    @ViewBuilder let content: (Row) -> Content

    static func == (a: Self, b: Self) -> Bool { a.row == b.row && a.extra == b.extra }

    var body: some View { content(row) }
}

/// A song as a row (48 pt cover, title, quiet line, time, "…"; 64 pt high). The running song's title is in the accent.
/// The "…" and a long press open the song's menu, the row swipes right to "Als Nächstes" and left to the heart (all from
/// `SongActions`, built once for every page); with `remove` the left swipe takes the song out of its playlist instead.
struct SongRowView: View {
    let row: SongRow
    let play: () -> Void
    let actions: SongActions
    var remove: SwipeAct?
    var proofOpen: SwipeSide?
    @Environment(\.wide) private var wide

    var body: some View {
        SongSwipeRow(
            leading: actions.swipeNext,
            trailing: remove ?? actions.swipeHeart,
            proofOpen: proofOpen,
            endZone: SongMore.zone(actions, wide: wide),
            onTap: play
        ) {
            SongRowContent(row: row) {
                SongRowEnd(download: row.download, duration: row.duration)
                SongMore(actions: actions).padding(.trailing, SongMore.edgeInset)
            }
        }
        .songMenu(actions)
        .musicPointer()
        .accessibilityElement(children: .ignore)
        .accessibilityIdentifier("song-row-\(row.index)")
        .accessibilityLabel(Text(verbatim: [row.title, row.line, row.favourite ? String(localized: "In Lieblingssongs") : nil, row.download.rowWord, row.duration].compactMap { $0 }.joined(separator: ", ")))
        .accessibilityAddTraits(row.playing ? [.isButton, .isSelected] : .isButton)
        .songSpokenActions(actions)
        .accessibilityActions { if let remove { Button("Aus Playlist entfernen", action: remove.run) } }
        .accessibilityAction { play() }
    }
}

/// What a song row shows: cover, title, line, and what the page puts at its end.
struct SongRowContent<End: View>: View {
    let row: SongRow
    var leading: CGFloat = Theme.edgeSpacing
    @ViewBuilder let end: End
    @Environment(\.dynamicTypeSize) private var typeSize
    private var textLines: Int { typeSize.isAccessibilitySize ? 2 : 1 }

    var body: some View {
        HStack(spacing: 0) {
            CoverImage(urls: row.images, tintKey: row.tintKey, side: LibraryMetric.songCover)
                .clipShape(RoundedRectangle(cornerRadius: SwiftlyTokens.Radius.thumb, style: .continuous))
            VStack(alignment: .leading, spacing: 2) {   // token-lint: allow title to line, as the media row
                Text(verbatim: row.title).growing(Theme.listTitleStep).foregroundStyle(row.playing ? Theme.accent : Theme.font)
                if let line = row.line { Text(verbatim: line).growing(Theme.captionDefaultStep).foregroundStyle(Theme.fontQuiet) }
            }
            .lineLimit(textLines)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.leading, SwiftlyTokens.Spacing.md)
            end
        }
        .padding(.leading, leading)
        .frame(minHeight: LibraryMetric.songHeight)
        .contentShape(Rectangle())
    }
}

/// An album (or single) of an artist or a genre as a tile: cover, title, quiet line.
struct AlbumCardTile: View {
    let card: AlbumCard
    let side: CGFloat
    /// Which place of the page the tile stands in, for the zoom: an album can stand in two rails.
    var place = "tile"
    @Environment(\.musicPush) private var push

    var body: some View {
        MusicTile(images: card.images, tintKey: card.tintKey, title: card.title, line: card.line, side: side, zoom: .album(id: card.id), zoomRow: place) {
            AlbumOpen.open(id: card.id, trackCount: card.trackCount, push: push)
        }
        .collectionMenu(.album(id: card.id), shape: .tile, place: place, favourite: card.favourite, artistID: card.artistId)
    }
}

extension View {
    /// iPad pointer: the system highlight on a tile or row. Touch never hovers, so the iPhone is untouched.
    func musicPointer() -> some View { hoverEffect(.highlight) }

    /// Regular width, grid pages: the whole column (header rows and grid) stops at `gridMaxWidth` and stands centred, so
    /// the edges agree with the capped grid in windows wider than that.
    func musicGridColumn(wide: Bool) -> some View {
        frame(maxWidth: wide ? SwiftlyTokens.Size.gridMax : .infinity)
            .frame(maxWidth: .infinity)
    }

    /// Regular width (iPad): the content stands centred at `Theme.readWidth`; compact width is untouched.
    func musicReadColumn(wide: Bool) -> some View {
        frame(maxWidth: wide ? Theme.readWidth : .infinity)
            .frame(maxWidth: .infinity)
    }
}
