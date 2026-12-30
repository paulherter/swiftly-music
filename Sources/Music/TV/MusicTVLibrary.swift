import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **Bibliothek on Apple TV**: the four places as the Player's capsules, the order beside them, and one list from edge to edge.
/// The focus moves over the capsules, only the press changes the list; it stands still under it. The capsules are filters, as on
/// the iPhone: none is on at first and the list is everything mixed; the same capsule again takes its filter away.
struct MusicTVLibrary: View {
    let model: LibraryModel
    let session: MusicSession

    enum Place: Hashable {
        case capsule(LibraryCapsule), sort, source, requests
        case item(String)
    }

    @FocusState private var focus: Place?
    @State private var last: Place?
    /// The panels of the order and of the server's music libraries.
    @State private var sorts = false
    @State private var picks = false
    @Environment(\.musicPush) private var push

    var body: some View {
        let view = WorstCase.library(model.view)
        ZStack(alignment: .topLeading) {
            MusicTVBackdropTeller(look: .glow(MusicTVTone.glow(Self.tint(view.screen))))
            content(view)
            head(view)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .ignoresSafeArea()
        .animation(Theme.motion(SwiftlyMotion.standard), value: Self.loads(view.screen))
        .defaultFocus($focus, last ?? Self.first(view), priority: .userInitiated)
        .onChange(of: focus) { _, now in if let now { last = now } }
        .musicTVReturn(free: { focus == nil && last != nil }) { focus = last }
        .tvFocusGuard("library", key: Self.loads(view.screen))
        .musicTVNotice(view.notice) { model.dismissNotice() }
        .musicTVRefocus(place: Self.failed(view.screen), free: { focus == nil }) { focus = Self.first(view) }
        .followsServerReturn(outage: view.outage, loaded: Self.stands(view.screen), failed: Self.failed(view.screen)) {
            if Self.failed(view.screen) { model.retry() } else { model.refresh() }
        }
        .background { Color.clear.swiftlySheet(opened: $sorts) { sorting(view) } }
        .background { Color.clear.swiftlySheet(opened: $picks) { sources(view) } }
        .task { await model.observe() }
        .task {
            // Once per account: coming back neither loads again nor resets filter and order.
            guard case .loading = model.view.screen else { return }
            await model.start()
        }
    }

    // MARK: The row of capsules

    private func head(_ view: LibraryView) -> some View {
        HStack(spacing: SwiftlyTokens.TV.Spacing.sm) {
            ForEach(view.capsules, id: \.capsule) { chip in
                Button { model.toggle(chip.capsule) } label: { Text(verbatim: chip.label) }
                    .buttonStyle(.tvChip(selected: chip.selected))
                    .accessibilityAddTraits(chip.selected ? .isSelected : [])
                    .focused($focus, equals: .capsule(chip.capsule))
            }
            if !view.sortChoices.isEmpty {
                SwiftlyChipDividerTV()
                Button { sorts = true } label: {
                    // The capsule style draws a sign on one side only: the arrow belongs to the word.
                    HStack(spacing: SwiftlyTokens.TV.Spacing.xs) {
                        Text(verbatim: view.sortLabel)
                        Image(icon: "chevron.down", size: MusicTVSpec.capsuleArrow)
                            .font(.app(size: MusicTVSpec.capsuleArrow, weight: .semibold))
                            .accessibilityHidden(true)
                    }
                }
                    .buttonStyle(.tvCapsule(leading: Image(icon: "arrow.up.arrow.down"), active: sorts))
                    .accessibilityLabel(Text(verbatim: String(localized: "Sortieren") + ": " + view.sortLabel))
                    .focused($focus, equals: .sort)
            }
            if view.libraries.count > 1 {
                if view.sortChoices.isEmpty { SwiftlyChipDividerTV() }
                Button { picks = true } label: { Text(verbatim: view.libraries.first(where: \.selected).map(Self.name) ?? String(localized: "Alle Musik")) }
                    .buttonStyle(.tvCapsule(leading: Image(icon: "line.3.horizontal.decrease"), active: picks))
                    .focused($focus, equals: .source)
            }
            if session.requests.isOn {
                if view.sortChoices.isEmpty, view.libraries.count <= 1 { SwiftlyChipDividerTV() }
                Button { push(.fetching) } label: { Text("Anfragen (Bereich)") }
                    .buttonStyle(.tvCapsule(leading: Image(icon: "arrow.down.circle"), active: false))
                    .focused($focus, equals: .requests)
            }
            Spacer(minLength: SwiftlyTokens.TV.Spacing.md)
            if let words = view.outage ?? view.note ?? count(view) {
                Text(verbatim: words).font(MusicTVType.meta).foregroundStyle(Theme.fontQuiet).lineLimit(1)
            }
        }
        .padding(.horizontal, Theme.edgePage)
        .focusSection()
        .defaultFocus($focus, Self.first(view), priority: .userInitiated)
        .padding(.top, MusicTVSpec.filterTop)
    }

    /// Where the focus stands at first: on the filter that is on, else on the first one.
    private static func first(_ view: LibraryView) -> Place { .capsule(view.selected ?? view.capsules.first?.capsule ?? .playlists) }

    private func count(_ view: LibraryView) -> String? {
        // Lieblingssongs stands among the playlists, so it counts as one: the number is that of the tiles.
        let own = view.selected == .playlists ? favourites(view).count : 0
        guard let count = view.count.map({ Int($0) + own }), count > 0 else { return nil }
        return switch view.selected {
        case .albums: String(localized: "\(count) Alben")
        case .songs: String(localized: "\(count) Songs")
        case .artists: String(localized: "\(count) Künstler")
        case .playlists: String(localized: "\(count) Playlists")
        case nil: nil
        }
    }

    // MARK: The list

    @ViewBuilder private func content(_ view: LibraryView) -> some View {
        let songs = view.selected == .songs
        switch view.screen {
        case .loading:
            if songs {
                MusicTVSongsPlaceholder(top: MusicTVSpec.songsTop, leading: Theme.edgePage, width: MusicTVSpec.contentWidth, pitch: MusicTVSpec.coverRowPitchWide)
                    .transition(.opacity)
            } else {
                MusicTVGridPlaceholder(round: view.selected == .artists, top: MusicTVSpec.gridTop).transition(.opacity)
            }
        case .loaded(let rows, let end, _):
            if songs {
                MusicTVSongList(songs: rows.map { MusicTVSong($0) }, numbered: false, end: end, top: MusicTVSpec.songsTop,
                                leading: Theme.edgePage, width: MusicTVSpec.contentWidth, pitch: MusicTVSpec.coverRowPitchWide, fades: false,
                                focus: $focus, mark: Place.item, play: play, actions: actions, more: { model.loadMore() }, retry: { model.retryMore() })
                    .transition(.opacity)
            } else {
                MusicTVGrid(entries: favourites(view) + rows.compactMap { MusicTVEntry($0) }, end: end, top: MusicTVSpec.gridTop,
                            focus: $focus, mark: Place.item, more: { model.loadMore() }, retry: { model.retryMore() })
                    // Another place or order starts at its top.
                    .id(ListKey(capsule: view.selected, sort: view.sort))
                    .transition(.opacity)
            }
        case .empty(let title):
            if favourites(view).isEmpty {
                MusicTVStatus(mode: .empty, symbol: "books.vertical", title: title, button: String(localized: "Aktualisieren"), takesFocus: false) { model.refresh() }
            } else {
                MusicTVGrid(entries: favourites(view), top: MusicTVSpec.gridTop, focus: $focus, mark: Place.item)
            }
        case .offline(let title, let retry):
            MusicTVStatus(mode: .offline, symbol: OfflineWords.symbol, title: OfflineWords.title(title), button: retry, takesFocus: false) { model.retry() }
        case .failed(let words, let retry):
            MusicTVStatus(mode: .error, symbol: "wifi.exclamationmark", title: String(localized: "Server ist abgetaucht"), text: words, button: retry,
                          takesFocus: false) { model.retry() }
        }
    }

    private struct ListKey: Hashable {
        let capsule: LibraryCapsule?
        let sort: LibrarySort
    }

    /// Lieblingssongs stand before the playlists.
    private func favourites(_ view: LibraryView) -> [MusicTVEntry] {
        view.pinned.filter { $0.kind == .favourites }.map { MusicTVEntry(favourites: $0) }
    }

    private func play(_ song: MusicTVSong) {
        guard case .track(let id) = song.place else { return }
        model.playSong(id: id)
        session.recentChanged()
    }

    private func actions(_ song: MusicTVSong) -> MusicTVSongActions? {
        MusicTVSongActions(song: song, next: { model.songPlayNext(id: song.track) }, queue: { model.songAddToQueue(id: song.track) },
                           mix: { model.songMix(id: song.track) }, heart: { model.toggleFavourite(id: song.track) })
    }

    private static func stands(_ screen: LibraryScreen) -> Bool {
        if case .loaded = screen { true } else { false }
    }

    private static func failed(_ screen: LibraryScreen) -> Bool {
        switch screen {
        case .offline, .failed: true
        default: false
        }
    }

    private static func loads(_ screen: LibraryScreen) -> Bool { if case .loading = screen { true } else { false } }

    private static func tint(_ screen: LibraryScreen) -> String? {
        guard case .loaded(let rows, _, _) = screen else { return nil }
        return rows.lazy.compactMap(\.tintKey).first
    }

    // MARK: Panels

    private func sorting(_ view: LibraryView) -> some View {
        MusicTVMenu(opened: $sorts, title: Text("Sortieren"), rows: view.sortChoices.map { choice in
            MusicTVMenuRow(symbol: nil, title: Text(verbatim: choice.label), selected: choice.selected) { model.setSort(choice.sort) }
        })
    }

    private func sources(_ view: LibraryView) -> some View {
        MusicTVMenu(opened: $picks, title: Text("Welche Musik?"), rows: view.libraries.map { choice in
            MusicTVMenuRow(symbol: nil, title: Text(verbatim: Self.name(choice)), selected: choice.selected) {
                Task { await model.selectLibrary(id: choice.id) }
            }
        })
    }

    private static func name(_ choice: LibraryChoice) -> String { choice.id == nil ? String(localized: "Alle Musik") : choice.name }
}
