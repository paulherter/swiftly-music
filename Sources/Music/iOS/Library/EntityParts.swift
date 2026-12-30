import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// Measures of draft 8 (`entwurf-8/gen_neu.py`, 393 pt wide).
enum LibraryMetric {
    static var rowCover: CGFloat { SwiftlyTokens.Size.rowCover }   // the shared media row: one height everywhere
    static var rowHeight: CGFloat { SwiftlyTokens.Size.rowHeight }
    static let entityCover: CGFloat = 56     // token-lint: allow template Eintrag/cover
    static let entityHeight: CGFloat = 72    // token-lint: allow template Eintrag
    static let songCover: CGFloat = 48       // token-lint: allow template SongRow/cover
    static let songHeight: CGFloat = 64      // token-lint: allow template SongRow
    /// The ground of Lieblingssongs (template „Herzbild“).
    static let heartColors = [Color(red: 0x2B / 255, green: 0x8E / 255, blue: 0x93 / 255), Color(red: 0x12 / 255, green: 0x3B / 255, blue: 0x40 / 255)]   // token-lint: allow template gradient
    static let gridGap: CGFloat = 13         // token-lint: allow draft 8 grid gap
    static let genreHeight: CGFloat = 96     // token-lint: allow draft 8 GenreTile_Grid
}

extension EntityRow {
    /// The page a tap opens.
    var route: MusicRoute? {
        switch kind {
        case .album: .album(id: id)
        case .playlist: .playlist(id: id)
        case .artist: .artist(id: id)
        case .song: nil
        }
    }
}

extension EntityRow {
    /// What a cover shows where the row has no picture: a person for an artist, the bars for the rest.
    var fallbackSymbol: String { kind == .artist ? NoCover.person : NoCover.music }

    /// The row in one breath for VoiceOver.
    var spoken: String {
        [title, line, favourite ? (kind == .song ? String(localized: "In Lieblingssongs") : String(localized: "Gemerkt (Musik)")) : nil, downloaded ? String(localized: "Geladen") : nil].compactMap { $0 }.joined(separator: ", ")
    }
}

#if !os(tvOS)
/// The art of a row: a square cover, or a round photo for an artist.
struct EntityArt: View {
    let row: EntityRow
    let side: CGFloat

    var body: some View {
        let shape = row.kind == .artist ? AnyShape(Circle()) : AnyShape(RoundedRectangle(cornerRadius: Theme.cornerSmall, style: .continuous))
        CoverImage(urls: row.images, tintKey: row.tintKey, side: side, symbol: row.fallbackSymbol)
            .clipShape(shape)
    }
}

/// The face of a list row (template „Bibliothek“): a 56 pt cover in a 72 pt row for what opens, a 48 pt cover in a 64 pt
/// row for a song; title, quiet line, and before the line the accent mark of what lies on the device.
struct EntityLine<Cover: View>: View {
    var song = false
    let title: String
    let line: String?
    var downloaded = false
    @ViewBuilder let cover: Cover
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        let side = song ? LibraryMetric.songCover : LibraryMetric.entityCover
        HStack(spacing: SwiftlyTokens.Spacing.md) {
            cover.frame(width: side, height: side)
            VStack(alignment: .leading, spacing: 2) {   // token-lint: allow title to line, as the package row
                Text(verbatim: title).growing(15, .semibold).foregroundStyle(Theme.font)   // token-lint: allow label.rowTitle
                if line != nil || downloaded {
                    HStack(spacing: SwiftlyTokens.Spacing.xs) {
                        if downloaded {
                            DownloadedMark()
                        }
                        if let line { Text(verbatim: line).growing(13).foregroundStyle(Theme.fontQuiet) }   // token-lint: allow caption.default
                    }
                }
            }
            .lineLimit(typeSize.isAccessibilitySize ? 2 : 1)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, Theme.edgeSpacing)
        .frame(minHeight: song ? LibraryMetric.songHeight : LibraryMetric.entityHeight)
        .contentShape(Rectangle())
    }
}

/// A list row: cover (an artist's photo is round), title, quiet line; a song carries its "…" at the end.
struct EntityListRow: View {
    let row: EntityRow
    /// A song's actions behind the "…" at the end of the row; albums, playlists and artists have none.
    var more: SongActions?
    /// Which place of the page the row stands in, for the zoom.
    var place = "list"

    var body: some View {
        let song = row.kind == .song
        let side = song ? LibraryMetric.songCover : LibraryMetric.entityCover
        EntityLine(song: song, title: row.title, line: row.line, downloaded: row.downloaded) {
            EntityArt(row: row, side: side)
                .musicZoomSource(row.route, row: place, corner: row.kind == .artist ? side / 2 : Theme.cornerSmall, images: row.images, tintKey: row.tintKey)
        }
        .songMore(more)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: row.spoken))
    }
}

/// A song as a row of a result or a list (Suche, Bibliothek > Songs): a tap plays it, the row swipes right to "Als Nächstes"
/// and left to the heart, the "…" and a long press open the song menu, all from `actions`.
struct EntitySongRow: View {
    let row: EntityRow
    let play: () -> Void
    let actions: SongActions
    @Environment(\.wide) private var wide

    var body: some View {
        SongSwipeRow(leading: actions.swipeNext, trailing: actions.swipeHeart, endZone: SongMore.zone(actions, wide: wide), onTap: play) {
            EntityListRow(row: row, more: actions)
        }
        .songMenu(actions)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: row.spoken))
        .accessibilityAddTraits(.isButton)
        .songSpokenActions(actions)
        .accessibilityAction { play() }
    }
}

/// An album / playlist as a tile (the grid and the search rail): cover, title, quiet line.
struct EntityTile: View {
    let row: EntityRow
    let side: CGFloat

    var body: some View {
        MusicTile(images: row.images, tintKey: row.tintKey, title: row.title, line: row.line, side: side, zoom: row.route, downloaded: row.downloaded)
    }
}

/// A row that opens something or plays a song; the page sends what the tap means.
struct EntityButton<Content: View>: View {
    let row: EntityRow
    let open: (EntityRow) -> Void
    /// A square cover tile (the shared menu) rather than a list row (Music's own menu).
    var tile = false
    /// Which place of the page it stands in, for the zoom; the row inside carries the same one.
    var place = "list"
    /// The library also renames and deletes playlists from the menu.
    var edits = false
    @ViewBuilder let content: Content
    @Environment(\.swiftlyZoomPick) private var pick

    var body: some View {
        // A row's surface under the finger is 8 wider than what it holds.
        let inset = tile ? 0 : Theme.edgeSpacing - SwiftlyTokens.Spacing.sm
        Button {
            #if DEBUG
            SwipeLog.add("entity tap \(row.kind)")
            #endif
            if !tile { pick?.note(row.route, row: place) }
            open(row)
        } label: { content.padding(.horizontal, -inset) }
            .buttonStyle(Theme.PressRow())
            .padding(.horizontal, inset)
            .collectionMenu(row.route, shape: tile ? .tile : .small, place: tile ? "tile" : place, editName: edits ? row.title : nil,
                            download: row.download)
    }
}

/// The empty, offline and failed pictures: the package's status page, a title, an optional line and an optional button.
struct PageMessage: View {
    let title: String
    var line: String?
    /// The glyph in the disc above the title.
    var symbol: String?
    var button: String?
    /// Nothing is wrong, the page is just empty: the button is the quiet one, as on Start.
    var calm = false
    var action: () -> Void = {}

    var body: some View {
        SwiftlyStatusPage(button == nil || calm ? .empty : .error, placement: symbol == nil ? .inline : .page,
                          symbol: symbol.map { Image(icon: $0, size: 28) }, title: Text(verbatim: title),
                          text: line.map { Text(verbatim: $0) },
                          primary: calm ? nil : button.map { SwiftlyStatusAction(Text(verbatim: $0), perform: action) },
                          quiet: calm ? button.map { SwiftlyStatusAction(Text(verbatim: $0), perform: action) } : nil,
                          look: MusicPartsA.statusLook)
            .modifier(StatusPlace(on: symbol != nil))
    }
}

/// A list that did not load. An expired sign-in says so and leads to it: trying again cannot help there.
struct LoadFailed: View {
    let title: String
    var line: String?
    var symbol = "wifi.exclamationmark"
    let retry: String
    let action: () -> Void
    private let session = AppCore.shared.session
    @Environment(\.musicSignInAgain) private var signInAgain

    var body: some View {
        if session.signInExpired {
            PageMessage(title: String(localized: "Die Anmeldung ist abgelaufen"), line: String(localized: "Melde dich neu an."), symbol: "person",
                        button: String(localized: "Neu anmelden"), action: { signInAgain() })
        } else {
            PageMessage(title: title, line: line, symbol: symbol, button: retry, action: action)
        }
    }
}

/// **Nothing stored and nothing to be fetched.** The core calls that "Kein Netz" also when only the server is away; the device knows
/// better, as in Einstellungen.
struct OfflineMessage: View {
    let title: String
    let retry: String
    let action: () -> Void
    private let session = AppCore.shared.session

    var body: some View {
        if session.online {
            LoadFailed(title: String(localized: "Server ist abgetaucht"), retry: retry, action: action)
        } else {
            PageMessage(title: title, symbol: "wifi.slash", button: retry, action: action)
        }
    }
}

extension View {
    /// A notice that appears by itself: VoiceOver is told (as the package's toast does).
    func spokenNotice(_ text: String?) -> some View {
        onChange(of: text, initial: true) { _, now in
            if let now, !now.isEmpty { AccessibilityNotification.Announcement(now).post() }
        }
    }
}

/// **Where a page's status stands**: the disc's top edge at the same height on every page, whatever header hangs above it
/// (template 320 of 874), so the empty pages do not jump against each other. Measured while the page arrives (its header takes its
/// room a frame later), then kept, so nothing moves while scrolling.
struct StatusPlace: ViewModifier {
    var on = true
    /// Another height than the phone's, as a share of the window (iPad and Mac).
    var share = Self.share
    @Environment(\.swiftlyGlobalScale) private var scale
    @State private var drop: CGFloat?
    @State private var settled = false
    /// 21 pt of it are the status part's own room above its disc.
    private static let share: CGFloat = (320 - 21) / 874   // token-lint: allow template: the disc's top edge

    func body(content: Content) -> some View {
        content
            // Outside a scroll view the status part would centre itself in the height that is left.
            .fixedSize(horizontal: false, vertical: on)
            .frame(maxWidth: .infinity)
            .padding(.top, on ? drop ?? 0 : 0)
            .opacity(on && drop == nil ? 0 : 1)
            .onGeometryChange(for: CGRect.self) { CGRect(origin: $0.frame(in: .global).origin, size: CGSize(width: $0.frame(in: .global).width, height: $0.size.width)) } action: { place in
                // While the page still zooms in, the place on screen is not the final one.
                guard on, drop == nil || !settled, abs(place.width - place.height * scale) < 1 else { return }
                let top = place.minY
                let window = UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow }.first
                drop = max(((window?.bounds.height ?? 0) * share - top) / scale, SwiftlyTokens.Spacing.xl)
            }
            .task {
                try? await Task.sleep(for: .milliseconds(700))   // token-lint: allow the page has arrived
                settled = true
            }
    }
}

/// Loading: rows in the shape of the list, quiet (the package's skeleton).
struct RowsPlaceholder: View {
    var count = 7
    var round = false
    var song = false

    var body: some View {
        let side = song ? LibraryMetric.songCover : LibraryMetric.entityCover
        VStack(spacing: 0) {
            ForEach(0 ..< count, id: \.self) { _ in
                HStack(spacing: 12) {   // token-lint: allow draft 8 row gap
                    SwiftlySkeleton(corner: round ? side / 2 : Theme.cornerSmall, fill: Theme.area)
                        .frame(width: side, height: side)
                    VStack(alignment: .leading, spacing: 8) {   // token-lint: allow placeholder lines
                        SwiftlySkeletonBar(width: 160, height: 14, fill: Theme.area)   // token-lint: allow placeholder title
                        SwiftlySkeletonBar(width: 100, height: 11, fill: Theme.area)   // token-lint: allow placeholder line
                    }
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, Theme.edgeSpacing)
                .frame(height: song ? LibraryMetric.songHeight : LibraryMetric.entityHeight)
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("Lädt"))
    }
}

/// A horizontal row of selection chips (the package's `SwiftlyChip`).
struct ChipRow<Item: Hashable>: View {
    let items: [(item: Item, label: String, selected: Bool)]
    let tap: (Item) -> Void
    /// Side margin of the row; the wide margin when the page below runs full width.
    var margin = Theme.edgeSpacing

    var body: some View {
        ScrollViewReader { proxy in
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {   // token-lint: allow draft 8 chip gap
                ForEach(items, id: \.item) { entry in
                    SwiftlyChip(entry.label, selected: entry.selected) { SwiftlyHaptics.select(); tap(entry.item) }
                        .musicParts()
                        .id(entry.item)
                        // The look stays 32 pt; the hit area grows to the 44 pt minimum (the row's negative padding keeps the layout).
                        .padding(.vertical, Self.hitGrow)
                        .contentShape(Rectangle())
                        // SwiftlyChip already is one button with its label and the selected trait; a wrapping element
                        // here made a second "Alle" button around it (two matches in the UI tests, two stops in VoiceOver).
                        .accessibilityIdentifier(entry.label)
                }
            }
            .padding(.horizontal, margin)
        }
        .onAppear {
            if let selected = items.first(where: \.selected)?.item { proxy.scrollTo(selected, anchor: .center) }
        }
        }
        .padding(.vertical, -Self.hitGrow)
    }

    private static var hitGrow: CGFloat { (SwiftlyTokens.Size.controlHeight - SwiftlyTokens.Size.chipHeight) / 2 }
}
#endif
