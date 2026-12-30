import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

extension SwiftlyButtonLook {
    /// The shared buttons in Music's colours: the label on the white fill, the quiet surface on a wash (`onTint/fill`,
    /// white at 12 %).
    static var music: SwiftlyButtonLook { music(accent: Theme.accent) }

    /// The same look with another accent.
    static func music(accent: Color) -> SwiftlyButtonLook {
        SwiftlyButtonLook(labelOnFill: Theme.onAccent, accent: accent,
                          surface: Color.white.opacity(0.12),          // token-lint: allow onTint/fill #FFFFFF1F
                          pressedSurface: Color.white.opacity(0.2))   // token-lint: allow onTint/fill pressed
    }
}

/// The songs of an album, with a line "CD 2" above the first song of every disc where there are several.
/// Each row swipes right to "Als Nächstes" and left to the heart, and has the song menu behind its "…" and on a long press.
struct AlbumTrackList: View {
    let rows: [TrackRow]
    let play: (Int) -> Void
    let actions: (TrackRow) -> SongActions
    @Environment(\.wide) private var wide

    var body: some View {
        LazyVStack(alignment: .leading, spacing: 0) {
            ForEach(rows, id: \.index) { row in
                if let disc = row.discTitle { DiscHeading(title: disc, first: row.index == rows.first?.index) }
                StableRow(row: row) { row in
                    let songActions = actions(row)
                    SongSwipeRow(leading: songActions.swipeNext, trailing: songActions.swipeHeart, endZone: SongMore.zone(songActions, wide: wide), onTap: { play(Int(row.index)) }) {
                        AlbumTrackLine(number: Int(row.number), playing: row.playing, title: row.title, extraArtists: row.extraArtists,
                                       download: row.download, duration: row.duration, trailingInset: SongMore.edgeInset) {
                            SongMore(actions: songActions)
                        }
                    }
                    .songMenu(songActions)
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(Text(verbatim: [row.title, row.extraArtists, row.favourite ? String(localized: "In Lieblingssongs") : nil, row.download.rowWord, row.duration].compactMap { $0 }.joined(separator: ", ")))
                    .accessibilityAddTraits(row.playing ? [.isButton, .isSelected] : .isButton)
                    .accessibilityAction { play(Int(row.index)) }
                    .songSpokenActions(songActions)
                    .accessibilityIdentifier("song-row-\(row.index)")
                }
                .equatable()
            }
        }
    }
}

/// The line "CD 2" above a disc's first song.
struct DiscHeading: View {
    let title: String
    let first: Bool

    var body: some View {
        Text(verbatim: title)
            .growing(Theme.categoryLargeStep)
            .foregroundStyle(Theme.font)
            .padding(.top, 6)      // token-lint: allow template CD heading, 38 high
            .padding(.bottom, 10)  // token-lint: allow template CD heading, 38 high
            .padding(.top, first ? 0 : SwiftlyTokens.Spacing.page)
            .padding(.horizontal, Theme.edgeSpacing)
            .accessibilityAddTraits(.isHeader)
    }
}

/// One track line (number or the running marker, title, guests, download mark, duration, and what the page puts on the
/// right): the album, and the page of an album that is not in the library.
struct AlbumTrackLine<Trailing: View>: View {
    let number: Int
    var playing = false
    let title: String
    var extraArtists: String?
    var download: DownloadState = .notLoaded
    var duration: String?
    var trailingInset: CGFloat = Theme.edgeSpacing
    @ViewBuilder let trailing: Trailing
    @Environment(\.dynamicTypeSize) private var typeSize
    /// Accessibility sizes: title and guests may use two lines instead of being cut.
    private var textLines: Int { typeSize.isAccessibilitySize ? 2 : 1 }

    var body: some View {
        HStack(spacing: 0) {
            Group {
                if playing {
                    MusicPlayingBars(size: PageMetric.marker)
                        .foregroundStyle(Theme.accent)
                } else {
                    Text(verbatim: String(number))
                        .growing(Theme.bodyStep)
                        .monospacedDigit()
                        .lineLimit(1)
                        .minimumScaleFactor(0.7)
                        .foregroundStyle(Theme.fontVeryQuiet)
                }
            }
            .frame(width: PageMetric.numberWidth)
            VStack(alignment: .leading, spacing: 2) {   // token-lint: allow title to line, as the media row
                Text(verbatim: title)
                    .growing(Theme.listTitleStep)
                    .foregroundStyle(playing ? Theme.accent : Theme.font)
                    .lineLimit(textLines)
                if let extraArtists {
                    Text("mit \(extraArtists)")
                        .growing(Theme.captionDefaultStep)
                        .foregroundStyle(Theme.fontQuiet)
                        .lineLimit(textLines)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.leading, PageMetric.numberGap)
            SongRowEnd(download: download, duration: duration, beforeButton: Trailing.self != EmptyView.self)
            trailing
        }
        .padding(.leading, Theme.edgeSpacing)
        .padding(.trailing, trailingInset)
        .frame(minHeight: PageMetric.trackRow)
        .contentShape(Rectangle())
    }
}

/// Download mark and time at the end of a song's row, before its "…".
struct SongRowEnd: View {
    let download: DownloadState
    let duration: String?
    var beforeButton = true

    var body: some View {
        HStack(spacing: SwiftlyTokens.Spacing.sm) {
            RowDownloadMark(state: download)
            if let duration {
                Text(verbatim: duration)
                    .growing(Theme.captionDefaultStep)
                    .monospacedDigit()
                    .lineLimit(1)
                    .fixedSize(horizontal: true, vertical: false)
                    .foregroundStyle(Theme.fontVeryQuiet)
            }
        }
        .padding(.leading, SwiftlyTokens.Spacing.sm)
        .padding(.trailing, beforeButton ? 7 : 0)   // token-lint: allow template: time ends 60 pt before the edge
    }
}

extension View {
    /// Lists of a content page on the wide layout: their rows bring the phone's margin, the page's is wider.
    func contentListInset() -> some View { modifier(ContentListInset()) }
}

private struct ContentListInset: ViewModifier {
    @Environment(\.wide) private var wide
    func body(content: Content) -> some View {
        content.padding(.horizontal, Theme.margin(wide: wide) - Theme.edgeSpacing)
    }
}
