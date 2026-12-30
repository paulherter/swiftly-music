import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

/// What a song with its own cover shows, from whichever record the page has.
struct WideSong: Equatable {
    let title: String
    let line: String?
    let images: ImageUrls?
    let tintKey: String?
    let playing: Bool
    let favourite: Bool
    let download: DownloadState
    let time: String?
    /// Stands in the middle of a row with room for it.
    let album: String?
    /// The place in the list; `nil`: the cover stands first.
    var number: Int?

    init(_ row: SongRow, number: Int? = nil) {
        title = row.title; line = row.line; images = row.images; tintKey = row.tintKey
        playing = row.playing; favourite = row.favourite; download = row.download; time = row.duration; album = row.album
        self.number = number
    }

    init(_ row: EntityRow) {
        title = row.title; line = row.line; images = row.images; tintKey = row.tintKey
        playing = row.playing; favourite = row.favourite; download = row.downloaded ? .loaded : row.download; time = row.duration; album = row.album
    }

    var spoken: String {
        [title, line, favourite ? String(localized: "In Lieblingssongs") : nil, download.rowWord, time].compactMap { $0 }.joined(separator: ", ")
    }
}

/// **A song with its cover** in a playlist, a mix, an artist's page, the library and the hits. On the Mac the row under the
/// pointer gets a surface and a play glyph, a click plays and the right click opens the menu of "…"; on the iPad the row swipes
/// as on the phone. In a playlist one may change, the song also leaves it from here.
struct WideSongRow: View {
    let song: WideSong
    /// Width of the number in front of the cover.
    var numberWidth: CGFloat = 0
    let actions: SongActions
    /// Takes the song out of its playlist, with the core's word for it.
    var remove: (label: String, run: () -> Void)?
    var identifier: String?
    let play: () -> Void
    @State private var hovers = false
    /// The Mac: the pointer has been here (`pointerRow`).
    @State private var warm = false
    @State private var pressed = false

    private var menu: SongActions {
        var menu = actions
        menu.remove = remove
        return menu
    }

    var body: some View {
        let reachable = WideReach.has(song.download == .loaded)
        Group {
            if WideMetric.desktop {
                pointerRow
            } else {
                SongSwipeRow(leading: actions.swipeNext, trailing: swipeRemove ?? actions.swipeHeart, endZone: SongMore.wideZone(actions), onTap: play) {
                    WideSongLine(song: song, numberWidth: numberWidth, hovers: false) { SongMore(actions: menu) }
                }
            }
        }
        .opacity(reachable ? 1 : SwiftlyTokens.State.disabledOpacity)
        .songMenu(menu, grouped: true)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: song.spoken))
        .accessibilityAddTraits(song.playing ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction { play() }
        .songSpokenActions(actions)
        .accessibilityActions { if let remove { Button { remove.run() } label: { Text(verbatim: remove.label) } } }
        .accessibilityIdentifier(identifier ?? "song-row")
    }

    /// **The Mac's row draws first and answers in full once the pointer comes.** Its button, the ways of its names, the plus and the
    /// button of "…" stay from then on. With all of them in every row a scroll through songs ran under 90 frames a second (29.12.).
    /// A page can come to rest under a pointer that never moves, so a row without them still plays, opens "…" and answers its tick and
    /// the right click. Whoever goes by keyboard or VoiceOver has the full row from the start (`WideRowReach`).
    private var pointerRow: some View {
        let full = warm || WideRowReach.withoutPointer
        return WideSongLine(song: song, numberWidth: numberWidth, hovers: hovers) {
            WideRowDots(menu: menu, on: !full)
        }
        .overlay(alignment: .trailing) {
            if song.favourite, !full, let heart = actions.heart {
                WideRowPlus.tick(time: song.time) { MusicPlusPick.tap(on: true, toggle: { heart.toggle() }) { actions.playlist?() } }
            }
        }
        .background { WideRowWash(on: hovers) }
        .brightness(pressed ? SwiftlyPending.macPressed : 0)
        .animation(pressed ? SwiftlyMotion.instant : SwiftlyMotion.press, value: pressed)
        .gesture(TapGesture().onEnded { play() }, isEnabled: !full)
        .overlayPreferenceValue(SwiftlyWordKey.self) { places in
            if full {
                Button(action: play) { Color.clear.contentShape(Rectangle()) }
                    .buttonStyle(WideRowPress(pressed: $pressed))
                    .overlay { if hovers { WideLinkFields(ways: actions.wordWays(line: song.line, album: song.album), places: places) } }
                    .overlay(alignment: .trailing) { SongMore(actions: menu) }
                    .overlay(alignment: .trailing) { WideRowPlus(on: song.favourite, shown: hovers, time: song.time, actions: actions) }
            }
        }
        .modifier(WideHover(on: Binding { hovers } set: { hovers = $0; if $0, !warm { warm = true } }))
    }

    private var swipeRemove: SwipeAct? {
        remove.map { SwipeAct(symbol: "minus.circle", label: LocalizedStringKey($0.label), color: Theme.error, destructive: true, leaves: true, run: $0.run) }
    }
}

/// The "…" of a row without its button. Where it stands is only asked when it is clicked: the same point in the window and in the dots.
private struct WideRowDots: View {
    let menu: SongActions
    let on: Bool
    @Environment(\.swiftlyGlobalScale) private var scale

    var body: some View {
        SongMore.dots.opacity(on ? 1 : 0).gesture(tap, isEnabled: on)
    }

    private var tap: some Gesture {
        SpatialTapGesture(coordinateSpace: .global).simultaneously(with: SpatialTapGesture(coordinateSpace: .local)).onEnded { tap in
            guard let there = tap.first?.location, let here = tap.second?.location else { return }
            let side = SwiftlyTokens.Size.controlHeight * scale
            WideMenus.song(menu, at: CGRect(x: there.x - here.x * scale, y: there.y - here.y * scale, width: side, height: side))
        }
    }
}

/// Someone goes through the Mac's rows without a pointer: VoiceOver, or "Keyboard navigation" of the system's settings.
@MainActor private enum WideRowReach {
    static var withoutPointer: Bool {
        UIAccessibility.isVoiceOverRunning || UserDefaults.standard.integer(forKey: "AppleKeyboardUIMode") & 2 != 0
    }
}

/// Tells the row that its button is held; the row itself shows it.
private struct WideRowPress: ButtonStyle {
    @Binding var pressed: Bool
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.onChange(of: configuration.isPressed) { _, down in pressed = down }
    }
}

/// The light under the pointer, as every press surface of the Mac has it.
private struct WideRowWash: View {
    let on: Bool
    var body: some View {
        ZStack {
            if on {
                RoundedRectangle(cornerRadius: SwiftlyTokens.Radius.small, style: .continuous)
                    .fill(Color.white.opacity(0.07))   // token-lint: allow as MacHoverWash
            }
        }
        .animation(SwiftlyMotion.hover, value: on)
    }
}

/// What the row shows, without its touch.
struct WideSongLine<Trailing: View>: View {
    let song: WideSong
    var numberWidth: CGFloat = 0
    let hovers: Bool
    @ViewBuilder let trailing: () -> Trailing
    /// The row has room for a column of its own for the album.
    @State private var roomy = WideRoomy.last

    private static var play: CGFloat { 16 }    // token-lint: allow template: play under the pointer

    var body: some View {
        HStack(spacing: 0) {
            if song.number != nil { mark.frame(width: numberWidth) } else { Color.clear.frame(width: SwiftlyTokens.Spacing.sm, height: 1) }
            WideSongFace(song: song, plays: hovers && song.number == nil)
            HStack(spacing: SwiftlyTokens.Spacing.md) {
                if roomy, let album = song.album {
                    Text(verbatim: album)
                        .growing(Theme.captionDefaultStep)
                        .lineLimit(1)
                        .foregroundStyle(Theme.fontQuiet)
                        .swiftlyWord(.album)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                if song.playing, song.number == nil { running }
                RowDownloadMark(state: song.download)
                if WideMetric.desktop { Color.clear.frame(width: WideRowPlus.slot, height: 1) }
                if let time = song.time {
                    Text(verbatim: time)
                        .growing(Theme.captionDefaultStep)
                        .monospacedDigit()
                        .lineLimit(1)
                        .fixedSize()
                        .foregroundStyle(Theme.fontQuiet)
                        .frame(width: WideMetric.desktop ? WideRowPlus.width(time) : nil, alignment: .trailing)
                }
            }
            .padding(.leading, SwiftlyTokens.Spacing.md)
            .padding(.trailing, SwiftlyTokens.Spacing.sm)
            // Two halves: the album begins at the same place in every row.
            .frame(maxWidth: roomy && song.album != nil ? .infinity : nil, alignment: .trailing)
            trailing()
        }
        .frame(minHeight: WideMetric.songRow)
        .onGeometryChange(for: Bool.self) { $0.size.width > WideMetric.albumColumnFrom } action: { roomy = $0; WideRoomy.last = $0 }
        .modifier(WideRowSurface(on: hovers))
        .contentShape(Rectangle())
    }

    private var running: some View {
        MusicPlayingBars(size: PageMetric.marker).foregroundStyle(Theme.accent)
    }

    @ViewBuilder private var mark: some View {
        if song.playing {
            running
        } else if hovers {
            Image(icon: "play.fill", size: Self.play).font(.app(size: Self.play)).foregroundStyle(Theme.font)
        } else if let number = song.number {
            Text(verbatim: String(number))
                .growing(Theme.bodyStep)
                .monospacedDigit()
                .lineLimit(1)
                .minimumScaleFactor(0.7)   // token-lint: allow as AlbumTrackLine
                .foregroundStyle(Theme.fontVeryQuiet)
        }
    }
}

/// What the last row found: a new one starts with it, so it is laid out once instead of twice.
@MainActor private enum WideRoomy { static var last = false }

/// Cover, title and artist: the row, the page being edited and the card under the finger show the same.
struct WideSongFace: View {
    let song: WideSong
    /// The play mark over the cover, where no number gives way to it.
    var plays = false

    private static let play: CGFloat = 16   // token-lint: allow template: play under the pointer
    private static let shade = 0.45         // token-lint: allow cover under the play mark

    var body: some View {
        HStack(spacing: SwiftlyTokens.Spacing.md) {
            CoverImage(urls: song.images, tintKey: song.tintKey, side: WideMetric.songCover)
                .overlay {
                    if plays {
                        SwiftlyTokens.Colors.surfaceBase.color.opacity(Self.shade)
                            .overlay { Image(icon: "play.fill", size: Self.play).font(.app(size: Self.play)).foregroundStyle(Theme.font) }
                    }
                }
                .clipShape(RoundedRectangle(cornerRadius: SwiftlyTokens.Radius.thumb, style: .continuous))
            VStack(alignment: .leading, spacing: 2) {   // token-lint: allow title to line, as the media row
                Text(verbatim: song.title)
                    .growing(Theme.listTitleStep)
                    .foregroundStyle(song.playing ? Theme.accent : Theme.font)
                if let line = song.line {
                    Text(verbatim: line).growing(Theme.captionDefaultStep).foregroundStyle(Theme.fontQuiet).swiftlyWord(.line)
                }
            }
            .lineLimit(1)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

/// **The plus of a row on the Mac**: under the pointer, and as a tick for as long as the song is in Lieblingssongs. It lies over the
/// row, which is a button itself, at the place the row keeps free before its time.
struct WideRowPlus: View {
    let on: Bool
    let shown: Bool
    let time: String?
    let actions: SongActions

    static let slot: CGFloat = 28      // token-lint: allow template: plus of a row
    private static let glyph: CGFloat = 18   // token-lint: allow template: plus of a row

    /// The times of a list end in one line and every plus stands above the next.
    static func width(_ time: String) -> CGFloat { time.count > 5 ? 58 : 40 }   // token-lint: allow template: "1:02:14", "12:34"

    var body: some View {
        if let heart = actions.heart, on || shown {
            MusicPlusButton(id: "", on: on, glyph: Self.glyph, side: Self.slot, ink: Theme.font, add: { actions.playlist?() }) { heart.toggle() }
                .padding(.trailing, Self.end(time))
        }
    }

    private static func end(_ time: String?) -> CGFloat {
        SwiftlyTokens.Size.controlHeight + SwiftlyTokens.Spacing.sm + (time.map { width($0) + SwiftlyTokens.Spacing.md } ?? 0)
    }

    /// The tick alone, where no pointer has been yet.
    static func tick(time: String?, tap: @escaping () -> Void) -> some View {
        Image(icon: "checkmark", size: glyph).font(.app(size: glyph)).foregroundStyle(Theme.accent)
            .frame(width: slot, height: slot)
            .contentShape(Rectangle())
            .onTapGesture(perform: tap)
            .padding(.trailing, end(time))
    }
}

/// The surface of the row under the pointer.
struct WideRowSurface: ViewModifier {
    let on: Bool

    func body(content: Content) -> some View {
        content.background {
            if on {
                Theme.font.opacity(0.1)   // token-lint: allow template: row under the pointer
                    .clipShape(RoundedRectangle(cornerRadius: SwiftlyCorner.menuRow, style: .continuous))
                    .padding(.vertical, 1)   // token-lint: allow template: a hair between two rows
            }
        }
    }
}

/// Loading: the rows' own shape, quiet.
struct WideSongsPlaceholder: View {
    var count = 14   // token-lint: allow a screen of songs
    var numberWidth: CGFloat = SwiftlyTokens.Spacing.sm

    var body: some View {
        VStack(spacing: 0) {
            ForEach(0 ..< count, id: \.self) { _ in
                HStack(spacing: SwiftlyTokens.Spacing.md) {
                    SwiftlySkeleton(corner: SwiftlyTokens.Radius.thumb, fill: Theme.area)
                        .frame(width: WideMetric.songCover, height: WideMetric.songCover)
                    VStack(alignment: .leading, spacing: SwiftlyTokens.Spacing.sm) {
                        SwiftlySkeletonBar(width: 160, height: 14, fill: Theme.area)   // token-lint: allow placeholder title
                        SwiftlySkeletonBar(width: 100, height: 11, fill: Theme.area)   // token-lint: allow placeholder line
                    }
                    Spacer(minLength: 0)
                    WideTimeShape()
                }
                .padding(.leading, numberWidth)
                .frame(height: WideMetric.songRow)
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("Lädt"))
    }
}
