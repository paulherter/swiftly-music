import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **What can be done with one song, once, for every page.** Album tracks, artist top songs, search hits, library songs
/// and playlist rows build one `SongActions` from their own model (the model knows the index or the id) and hand it to
/// `SongRow`-like views: the "…" menu (`SongMore`), the long-press menu (`songMenu`), the right swipe (`swipeNext`) and
/// the left swipe (`swipeHeart`) are all drawn from it here, so no page keeps its own copy of the entries, their words or
/// their icons (the download entry included). An entry that is `nil` is not shown.
@MainActor
struct SongActions {
    /// Als Nächstes spielen: the song plays after the running one.
    var next: (() -> Void)?
    /// Zuletzt spielen: the song goes to the end of the queue.
    var queue: (() -> Void)?
    /// Mix zu diesem Song: a mix that starts with the song.
    var mix: (() -> Void)?
    /// Zu Playlist hinzufügen.
    var playlist: (() -> Void)?
    /// The song's heart: `on` is the state now.
    var heart: (on: Bool, toggle: () -> Void)?
    /// Zum Album: opens the song's album; `nil` when the server named none.
    var album: (() -> Void)?
    /// Zum Künstler: opens the song's (first) artist; `nil` when the server named none.
    var artist: (() -> Void)?
    /// Laden / Download entfernen: the song on this iPhone; `nil` where the page cannot load single songs.
    var download: DownloadAction?
    /// Every artist of the song: one entry "Zu <Name>" for each with a page, opened by `openArtist` (instead of `artist`).
    var artists: [ArtistRef] = []
    var openArtist: ((String) -> Void)?
    /// What the menu's head shows: cover, title, line.
    var song: ActionSheetRequest.Header?
    /// Takes the song out of its playlist, with the core's word for it; stands last. Only where the page has no other way.
    var remove: (label: String, run: () -> Void)?

    /// The right swipe: "Als Nächstes" (the short word: the swipe field is 96 pt wide).
    var swipeNext: SwipeAct? {
        next.map { SwipeAct(symbol: "forward.end", label: "Als Nächstes", run: $0) }
    }

    /// The left swipe: into Lieblingssongs and out again (as in Apple Music and Spotify; a playlist's own remove
    /// swipe comes first). Short words: the field is 96 pt wide, "Lieblingssongs" touched its edges.
    var swipeHeart: SwipeAct? {
        heart.map { heart in
            SwipeAct(symbol: heart.on ? "minus" : "plus", label: heart.on ? "Entfernen" : "Merken (Musik)", run: heart.toggle)   // the swipe ticks when it arms
        }
    }
}

/// **One song's download in its menu**: the core's state decides the word (Laden / Download stoppen / Download
/// entfernen) and which of the two intents a tap sends. The album and playlist pages pass the core's words where it
/// has them; the defaults are the same words.
struct DownloadAction {
    let state: DownloadState
    var loadLabel = String(localized: "Laden")
    var removeLabel = String(localized: "Download entfernen")
    let load: () -> Void
    let remove: () -> Void

    var label: String {
        switch state {
        case .loaded: removeLabel
        case .waiting, .loading: String(localized: "Download stoppen")
        case .notLoaded, .failed: loadLabel
        }
    }

    var symbol: String {
        switch state {
        case .loaded: "trash"
        case .waiting, .loading: "stop.circle"
        case .notLoaded, .failed: "tray.and.arrow.down"
        }
    }

    func run() {
        switch state {
        case .loaded, .waiting, .loading: remove()
        case .notLoaded, .failed: load()
        }
    }
}

extension SongActions {
    /// **The one list of menu entries**: Zu Playlist hinzufügen, Als Nächstes, Ans Ende der Warteschlange, Mix, Laden,
    /// then the ways to the album and the artists. The "…" sheet, the long-press menu and VoiceOver's custom actions all read
    /// it. An entry that is `nil` is left out. Lieblingssongs has none: the row's plus stands beside it (`MusicPlusButton`).
    fileprivate var menuRows: [SwiftlyMenuRowSpec] { rows(grouped: false) }

    /// `grouped`: a line between what plays the song, its marks, the ways on and what takes it away (iPad and Mac).
    func rows(grouped: Bool) -> [SwiftlyMenuRowSpec] {
        var rows: [SwiftlyMenuRowSpec] = []
        func line() { if grouped, let last = rows.last { if case .divider = last { return }; rows.append(.divider) } }
        if playlist != nil { rows.append(.action(id: "playlist", label: String(localized: "Zu Playlist hinzufügen"), symbol: "plus")) }
        if next != nil { rows.append(.action(id: "next", label: String(localized: "Als Nächstes"), symbol: "forward.end")) }
        if queue != nil { rows.append(.action(id: "queue", label: String(localized: "Ans Ende der Warteschlange"), symbol: "music.note.list")) }
        if mix != nil { rows.append(.action(id: "mix", label: String(localized: "Mix zu diesem Song"), symbol: "shuffle")) }
        if download != nil { line() }
        if let download { rows.append(.action(id: "download", label: download.label, symbol: download.symbol)) }
        if album != nil || artist != nil || (openArtist != nil && !ArtistPick.reachable(artists).isEmpty) { line() }
        if album != nil { rows.append(.action(id: "album", label: String(localized: "Zum Album"), symbol: "square.stack")) }
        if openArtist != nil {
            for artist in ArtistPick.reachable(artists) {
                rows.append(.action(id: Self.artistPrefix + (artist.id ?? ""), label: String(localized: "Zu \(artist.name)"), symbol: "person"))
            }
        } else if artist != nil {
            rows.append(.action(id: "artist", label: String(localized: "Zum Künstler"), symbol: "person"))
        }
        if let remove {
            line()
            rows.append(.action(id: "remove", label: remove.label, symbol: "minus.circle", destructive: true))
        }
        return rows
    }

    fileprivate static let artistPrefix = "artist:"

    /// Opens the entries as the sheet from below.
    func openSheet() {
        ActionSheetState.shared.open(ActionSheetRequest(header: song, title: String(localized: "Mehr"), actions: menuRows.compactMap { row in
            guard case let .action(id, label, symbol, cautionary) = row else { return nil }
            return SwiftlySheetAction(symbol: symbol ?? "", title: Text(verbatim: label), cautionary: cautionary) { run(id) }
        }))
    }

    /// The same entries as VoiceOver actions (a row that reads as one element hides its plus and its swipes).
    fileprivate var spokenActions: [(id: String, name: String)] {
        let plus = heart.map { [(id: "heart", name: $0.on ? String(localized: "Aus Lieblingssongs entfernen") : String(localized: "Zu Lieblingssongs hinzufügen"))] } ?? []
        return plus + menuRows.compactMap { row in
            if case let .action(id, label, _, _) = row { return (id, label) }
            return nil
        }
    }

    func run(_ id: String) {
        if ["heart", "next", "queue", "download"].contains(id) { SwiftlyHaptics.tap(.light) }   // done at once, without a page or a sheet
        switch id {
        case "heart": heart?.toggle()
        case "next": next?()
        case "queue": queue?()
        case "mix": mix?()
        case "playlist": playlist?()
        case "album": album?()
        case "artist": artist?()
        case "download": download?.run()
        case "remove": remove?.run()
        default:
            if id.hasPrefix(Self.artistPrefix) { openArtist?(String(id.dropFirst(Self.artistPrefix.count))) }
        }
    }
}

/// The menu entries of one song as views: the body of the long-press menu (the "…" draws the same `menuRows` in the sheet from below).
/// The system's menu keeps the tap that closes it to itself (UI test `testSongMenuAndSleepTimer`), so the rows need no guard.
struct SongMenuEntries: View {
    let actions: SongActions
    var grouped = false

    var body: some View {
        ForEach(Array(actions.rows(grouped: grouped).enumerated()), id: \.offset) { _, row in
            switch row {
            case let .action(id, label, symbol, destructive):
                SwiftlyMenuEntry(Text(verbatim: label), symbol: symbol, destructive: destructive) { actions.run(id) }
            case .divider:
                Divider()
            default:
                EmptyView()
            }
        }
    }
}

/// **The "…" at the end of a song row**: opens the song's entries as the sheet from below, on iPad and Mac as a menu at the dots. `edgeInset` is the padding that
/// puts the dots where the template has them (their centre 31 pt from the screen's edge).
struct SongMore: View {
    let actions: SongActions
    @Environment(\.wide) private var wide

    private static let glyph: CGFloat = 20   // token-lint: allow template dots
    private static let centre: CGFloat = 31   // token-lint: allow template dots from the screen's edge
    /// The row's right padding, less the empty ring of the 44 pt button around the glyph.
    static let edgeInset: CGFloat = centre - SwiftlyTokens.Size.controlHeight / 2
    /// The row's end the button takes, for `SongSwipeRow(endZone:)`.
    static func zone(_ actions: SongActions, wide: Bool) -> CGFloat {
        SwiftlyTokens.Size.controlHeight + edgeInset + (actions.heart == nil || wide ? 0 : plus)
    }
    /// The same for the iPad's rows, which keep their own margin.
    static func wideZone(_ actions: SongActions) -> CGFloat { SwiftlyTokens.Size.controlHeight + (actions.heart == nil ? 0 : plus) }
    /// The plus before the dots.
    private static let plus: CGFloat = 36   // token-lint: allow template: plus of a row, as tall as its touch field

    var body: some View {
        #if SWIFTLY_MUSIC_WIDE
        if wide {
            HStack(spacing: 0) {
                if !WideMetric.desktop { heartPlus }   // the Mac's comes under the pointer (`WideRowPlus`)
                WideMenuButton(style: Theme.PressButton(), open: { WideMenus.song(actions, at: $0) }) { Self.dots.accessibilityLabel(Text("Mehr")) }
                    .frame(width: SwiftlyTokens.Size.controlHeight, height: SwiftlyTokens.Size.controlHeight)
            }
        } else { touch }
        #else
        touch
        #endif
    }

    private var touch: some View {
        HStack(spacing: 0) {
            heartPlus
            sheet
        }
    }

    @ViewBuilder private var heartPlus: some View {
        if let heart = actions.heart {
            MusicPlusButton(id: "", on: heart.on, glyph: Self.glyph, side: SwiftlyTokens.Size.controlHeight, ink: Theme.fontQuiet,
                            add: { actions.playlist?() }) { heart.toggle() }
                .frame(width: Self.plus)
        }
    }

    private var sheet: some View {
        Button { actions.openSheet() } label: { Self.dots }
            .buttonStyle(Theme.PressButton())
            .accessibilityLabel(Text("Mehr"))
    }

    /// The dots alone: a row of the Mac no pointer has been on yet.
    static var dots: some View {
        Image(icon: "ellipsis", size: glyph)
            .font(Theme.glyphBar)
            .foregroundStyle(Theme.fontQuiet)
            .frame(width: SwiftlyTokens.Size.controlHeight, height: SwiftlyTokens.Size.controlHeight)
            .contentShape(Rectangle())
    }
}

extension View {
    /// Puts the song's "…" at the end of a row, which gives up its right padding for it. `nil` leaves the row as it is.
    @ViewBuilder
    func songMore(_ actions: SongActions?) -> some View {
        if let actions {
            HStack(spacing: 0) {
                self.padding(.trailing, -Theme.edgeSpacing)
                SongMore(actions: actions)
                    .padding(.trailing, SongMore.edgeInset)
            }
        } else {
            self
        }
    }

    /// The song's menu entries as VoiceOver actions on a row that is one element.
    func songSpokenActions(_ actions: SongActions) -> some View {
        accessibilityActions {
            ForEach(Array(actions.spokenActions.enumerated()), id: \.offset) { _, entry in
                Button(entry.name) { actions.run(entry.id) }
            }
        }
    }

    /// The long-press menu of one song (the shared package menu, `swiftlyPressMenu`), the same entries as the "…".
    func songMenu(_ actions: SongActions, grouped: Bool = false) -> some View {
        swiftlyPressMenu(shape: .small) { SongMenuEntries(actions: actions, grouped: grouped) }
    }
}
