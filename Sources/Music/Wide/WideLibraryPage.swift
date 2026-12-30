import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

/// **Bibliothek on iPad and Mac**: everything mixed; Playlists, Alben, Künstler and Songs are filters that go on and off, on the same `LibraryModel` as
/// the phone's page (the sidebar has one of its own). Order and music library are menus at their chips, "Neue Playlist" and shuffle round buttons at the right.
struct WideLibraryPage: View {
    let model: LibraryModel
    let bottomClearance: CGFloat
    /// The first load ran: returning to the place must not load again or reset the order.
    @State private var loaded = false
    @Environment(\.musicPush) private var push
    @Environment(\.sectionActive) private var sectionActive
    private let edit = AppCore.shared.session.playlistEditModel()

    var body: some View {
        #if DEBUG
        let view = WorstCase.library(model.view)
        #else
        let view = model.view
        #endif
        WideListPage(title: String(localized: "Bibliothek"), tintKeys: Self.tints(view.screen), bottomClearance: bottomClearance,
                     refresh: { model.refresh() },
                     order: "\(String(describing: view.selected)) \(view.sort)") {
            tools(view)
        } content: { width in
            VStack(alignment: .leading, spacing: 0) {
                WideOutage(text: view.outage) { model.refresh() }
                // No network or "Nur Heruntergeladenes": one quiet line says why the list is short.
                if let note = view.note {
                    Text(verbatim: note)
                        .growing(Theme.captionDefaultStep)
                        .foregroundStyle(Theme.fontQuiet)
                        .padding(.horizontal, WideMetric.pageMargin)
                        .padding(.bottom, SwiftlyTokens.Spacing.md)
                }
                WideWait(waits: Self.loads(view.screen)) { content(view, width: width) } shapes: {
                    if view.selected == .songs { WideSongsPlaceholder().padding(.horizontal, WideMetric.pageMargin) } else {
                        WideGridPlaceholder(width: width, round: view.selected == .artists)
                    }
                }
            }
        }
        .pageNotice(view.notice) { model.dismissNotice() }
        .followsServerReturn(outage: view.outage, loaded: Self.stands(view.screen), failed: Self.failed(view.screen)) {
            if Self.failed(view.screen) { model.retry() } else { model.refresh() }
        }
        // Only while this place is shown: the loop picks up from the core's version when the place comes back.
        .task(id: sectionActive) { if sectionActive { await model.observe() } }
        .task {
            guard !loaded else { return }
            loaded = true
            await model.start()
            #if DEBUG
            // Proof run (`-MusicProofCapsule albums|artists|songs|playlists`): that row of the sidebar.
            if let name = UserDefaults.standard.string(forKey: "MusicProofCapsule") {
                let want: LibraryCapsule = ["albums": .albums, "artists": .artists, "songs": .songs][name] ?? .playlists
                model.choose(want)
            }
            #endif
        }
    }

    /// The glow takes its colour from the first covers.
    private static func tints(_ screen: LibraryScreen) -> [String] {
        guard case .loaded(let rows, _, _) = screen else { return [] }
        return rows.prefix(8).compactMap(\.tintKey)   // token-lint: allow count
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

    private static func loads(_ screen: LibraryScreen) -> Bool {
        if case .loading = screen { true } else { false }
    }

    private static func isBare(_ screen: LibraryScreen) -> Bool {
        if case .empty = screen { true } else { false }
    }

    // MARK: Chips

    /// An empty list has nothing to sort or shuffle; the music library (the way back out of an empty one) and "Neue Playlist" stay.
    @ViewBuilder private func tools(_ view: LibraryView) -> some View {
        let bare = Self.isBare(view.screen)
        let playlists = view.selected == .playlists, mixed = view.selected == nil
        let choices = view.sortChoices, libraries = view.libraries
        // They take the room the other tools leave and scroll in a narrow window.
        if !nothing(view) { WideCapsules(capsules: view.capsules, margin: 0) { model.toggle($0) } }
        if !bare, !choices.isEmpty {
            WideChipMenu(symbol: "arrow.up.arrow.down", word: view.sortLabel, about: String(localized: "Sortieren"),
                         choices: choices.map { .init(label: $0.label, selected: $0.selected) }) { model.setSort(choices[$0].sort) }
        }
        if !libraries.isEmpty, !playlists {
            WideChipMenu(symbol: "line.3.horizontal.decrease", word: libraries.first(where: \.selected).map(Self.name) ?? String(localized: "Alle Musik"),
                         about: String(localized: "Welche Musik?"),
                         choices: libraries.map { .init(label: Self.name($0), selected: $0.selected) }) { index in
                let id = libraries[index].id
                Task { await model.selectLibrary(id: id) }
            }
        }
        if playlists || mixed, !view.deviceOnly {
            WideTool(symbol: "plus", label: Text("Neue Playlist"), action: newPlaylist)
        }
        if !playlists, !bare, !view.deviceOnly {
            WideTool(symbol: "shuffle", label: Text(verbatim: view.shuffleLabel), busy: view.shuffling) { model.shuffleAll() }
        }
    }

    /// The whole library is empty, not just one filter: neither filters nor empty Lieblingssongs.
    private func nothing(_ view: LibraryView) -> Bool { view.selected == nil && Self.isBare(view.screen) }

    private static func name(_ library: LibraryChoice) -> String { library.id == nil ? String(localized: "Alle Musik") : library.name }

    /// The name first, then the core makes it (the list refreshes by itself).
    private func newPlaylist() {
        WideNameState.shared.ask(title: String(localized: "Neue Playlist"), button: String(localized: "Anlegen")) { edit.create(name: $0) }
    }

    // MARK: Content

    @ViewBuilder private func content(_ view: LibraryView, width: CGFloat) -> some View {
        // Lieblingssongs lead the playlists as a tile of their own, also before the first playlist exists; Geladen the whole library.
        let leads = view.selected == nil || view.selected == .playlists
        let heart = leads && !nothing(view) ? view.pinned.first { $0.kind == .favourites } : nil
        let loaded = view.selected == nil ? view.pinned.first { $0.kind != .favourites } : nil
        switch view.screen {
        case .loading: EmptyView()   // `WideWait` shows the shapes
        case .loaded(let rows, let end, _):
            VStack(alignment: .leading, spacing: 0) {
                if view.selected == .songs { songs(rows, end) } else { tiles(rows, pinned: [heart, loaded].compactMap { $0 }, end, width: width) }
                MusicListEnd(end: end, retry: model.retryMore, more: model.loadMore, look: MusicPartsA.statusLook)
            }
            .transition(.opacity)
        case .empty(let title):
            if let heart, heart.line != nil {
                tiles([], pinned: [heart], .complete, width: width).transition(.opacity)
            } else {
                WideStatus(symbol: "books.vertical", title: title, primary: SwiftlyStatusAction(Text("Neu laden"), perform: model.refresh))
                    .transition(.opacity)
            }
        case .offline(let title, let retry):
            WideFailed(title: OfflineWords.title(title), retry: retry, action: model.retry).transition(.opacity)
        case .failed(let message, let retry):
            WideFailed(title: String(localized: "Server ist abgetaucht"), line: message, retry: retry, action: model.retry).transition(.opacity)
        }
    }

    /// A tile of the grid: the heart, Geladen, or a row of the core.
    private enum Cell {
        case pinned(PinnedView)
        case row(EntityRow)

        var key: String {
            switch self {
            case .pinned(let pinned): "\(pinned.kind)"
            case .row(let row): row.key
            }
        }
    }

    private func tiles(_ rows: [EntityRow], pinned: [PinnedView], _ end: ListEnd, width: CGFloat) -> some View {
        WideGrid(items: pinned.map(Cell.pinned) + rows.map(Cell.row), id: \.key, width: width,
                 more: end.wantsMore ? { model.loadMore() } : nil) { cell, side in
            switch cell {
            case .pinned(let pinned):
                let heart = pinned.kind == .favourites
                let route: MusicRoute = heart ? .favourites : .downloaded
                MusicTile(images: nil, tintKey: nil, title: pinned.title, line: pinned.line, side: side, zoom: heart ? route : nil, zoomRow: "library-pinned",
                          action: { push(route) }, heart: heart, glyph: heart ? nil : "arrow.down")
                    .modifier(WidePlayable(route: heart ? route : nil, side: side))
            case .row(let row):
                // Equal rows are left alone: every page that arrives hands over the whole list again.
                StableRow(row: row, extra: AnyHashable([side, AppCore.shared.session.online ? 1 : 0])) { row in
                    WideEntityTile(row: row, side: side, edits: true)
                }
                .equatable()
            }
        }
    }

    private func songs(_ rows: [EntityRow], _ end: ListEnd) -> some View {
        let last = Set(rows.suffix(30).map(\.key))   // token-lint: allow paging window, as Bibliothek
        return LazyVStack(spacing: 0) {
            ForEach(rows, id: \.key) { row in
                StableRow(row: row, extra: AnyHashable(AppCore.shared.session.online)) { row in
                    WideSongRow(song: WideSong(row), actions: model.wideActions(row, push: { push($0) })) {
                        model.playSong(id: row.id)
                        AppCore.shared.session.recentChanged()
                    }
                }
                .equatable()
                .onAppear { if end.wantsMore, last.contains(row.key) { model.loadMore() } }
            }
        }
        .padding(.horizontal, WideMetric.pageMargin)
    }
}

extension LibraryModel {
    /// What a song of the library's list offers, on the page and in the sidebar.
    func wideActions(_ row: EntityRow, push: @escaping @MainActor (MusicRoute) -> Void) -> SongActions {
        SongActions(
            next: { self.songPlayNext(id: row.id) },
            queue: { self.songAddToQueue(id: row.id) },
            mix: { self.songMix(id: row.id) },
            playlist: { AppCore.shared.session.playlistEditModel().openAdd(.songs(ids: [row.id])) },
            heart: (row.favourite, { self.toggleFavourite(id: row.id) }),
            album: row.albumId.map { id in { push(.album(id: id)) } },
            artist: row.artistId.map { id in { push(.artist(id: id)) } },
            download: DownloadAction(state: row.downloaded ? .loaded : row.download,
                                     load: { self.downloadSong(id: row.id) }, remove: { self.removeSongDownload(id: row.id) }),
            artists: row.artists,
            openArtist: { push(.artist(id: $0)) },
            song: .init(title: row.title, line: row.line, images: row.images, tintKey: row.tintKey))
    }
}

/// The round button at the right end of the chips.
struct WideTool: View {
    let symbol: String
    let label: Text
    var busy = false
    let action: () -> Void

    var body: some View {
        WideGlassButton(symbol: symbol, label: label, glyph: WideMetric.toolGlyph, side: WideMetric.tool, busy: busy, action: action)
    }
}
