import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **Bibliothek on `LibraryModel`** (template `Bibliothek*.png`).
///
/// Title and account circle like Start, four capsules (the same one again clears it), a second row with the order, the
/// chosen music library, "Neue Playlist" and shuffle, the pinned Lieblingssongs and Geladen tiles (the core shows them
/// only without a capsule or under Playlists), then the grid of covers, two in a row; songs stay rows. Paging is
/// the core's `loadMore`, asked for when the last rows come into view. `LibraryScreen` decides loading / list / empty /
/// offline / failed.
///
/// Feel: rows press with `PressRow`, switching a capsule changes the list at once (no stagger on a frequent action), the
/// choices are the Player's own sheet, pull to refresh is the system's.
struct MusicLibraryScreen: View {
    let model: LibraryModel
    /// The first load ran (see the `.task`): returning to the place must not load again or reset the sort.
    @State private var loaded = false
    /// The page has shown an answer once: only the first one fades in, a capsule changes the list at once.
    @State private var answered = false
    let bottomClearance: CGFloat
    @Environment(\.musicPush) private var push
    @Environment(\.tabStillTimes) private var tabAgain
    @Environment(\.musicSelect) private var select
    @Environment(\.sectionActive) private var sectionActive
    @Environment(\.horizontalSizeClass) private var sizeClass
    private var wide: Bool { Theme.isWide(sizeClass) }
    private let edit = AppCore.shared.session.playlistEditModel()

    var body: some View {
        #if DEBUG
        let view = WorstCase.library(model.view)
        #else
        let view = model.view
        #endif
        // The whole library is empty, not just one capsule: no capsules and no empty Lieblingssongs (template `Bibliothek_·_leer.png`).
        let nothing = view.selected == nil && Self.isBare(view.screen)
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                OutageNotice(text: view.outage) { model.refresh() }
                tools(view)
                // No network or "Nur Heruntergeladenes": one quiet line says why the lists are short.
                if let note = view.note {
                    Text(verbatim: note)
                        .growing(13)   // token-lint: allow quiet line, as the page notes
                        .foregroundStyle(Theme.fontQuiet)
                        .padding(.horizontal, Theme.edgeSpacing)
                        .padding(.vertical, SwiftlyTokens.Spacing.sm)
                }
                if view.selected != .songs { grid(view, pinned: view.pinned.filter { !nothing || $0.kind != .favourites }) }
                switch view.screen {
                case .loading:
                    if view.selected == .songs { RowsPlaceholder(song: true).transition(.opacity) }
                case .loaded(let rows, let end, _):
                    if view.selected == .songs { list(rows: rows, end: end) } else {
                        MusicListEnd(end: end, retry: model.retryMore, more: model.loadMore, look: MusicPartsA.statusLook)
                    }
                case .empty(let title):
                    PageMessage(title: title, symbol: "books.vertical",
                                button: String(localized: "Aktualisieren"), calm: true, action: model.refresh)
                case .offline(let title, let retry):
                    OfflineMessage(title: title, retry: retry, action: model.retry)
                case .failed(let title, let retry):
                    LoadFailed(title: String(localized: "Server ist abgetaucht"), line: title, retry: retry, action: model.retry)
                }
            }
            .animation(Theme.reveal, value: !answered && Self.loads(view.screen))
            .onChange(of: Self.loads(view.screen), initial: true) { _, loads in if !loads { answered = true } }
            .musicReadColumn(wide: wide)
            .padding(.top, SwiftlyTokens.Spacing.xs)
            .padding(.bottom, bottomClearance)
        }
        // Another list or order starts at its top.
        .toTop(order: "\(String(describing: view.selected)) \(view.sort)", anotherTime: tabAgain, active: sectionActive)
        // The capsules stay under the title while the list scrolls, in front of the top blur like Suche's.
        .pinnedHeader("Bibliothek", glow: Self.glowPicture(view.screen)) {
            if !nothing {
                ChipRow(items: view.capsules.map { ($0.capsule, $0.label, $0.selected) }, tap: { model.toggle($0) })
                    // The capsules scroll edge to edge: out of the header's side margins (they bring their own).
                    .padding(.horizontal, -Theme.edgeSpacing)
                    .padding(.top, PageHeader.chipsTop)
            }
        }
        .swiftlyRefreshable { model.refresh() }
        .followsServerReturn(outage: view.outage, loaded: Self.isLoaded(view.screen), failed: Self.isFailed(view.screen)) {
            if Self.isFailed(view.screen) { model.retry() } else { model.refresh() }
        }
        // Why nothing plays after shuffle (the core's words).
        .overlay(alignment: .top) {
            if let notice = view.notice {
                SwiftlyToast(text: notice, placement: .top, close: { model.dismissNotice() })
                    .environment(\.swiftlyToastLook, MusicPartsA.toastLook)
                    .id(notice)
            }
        }
        .animation(Motion.noticeEase, value: view.notice)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .background(Theme.reason.ignoresSafeArea())
        // Only while this place is shown: the loops pick up from the core's version when the place comes back.
        .task(id: sectionActive) { if sectionActive { await model.observe() } }
        .task {
            // Once per screen: coming back must neither refetch nor reset the sort the user picked.
            guard !loaded else { return }
            loaded = true
            // Off the main thread: the core's restore writes to its database.
            await model.start()
            #if DEBUG
            if let name = UserDefaults.standard.string(forKey: "MusicProofCapsule") {
                try? await Task.sleep(for: .seconds(8))
                let want: LibraryCapsule = ["albums": .albums, "artists": .artists, "songs": .songs][name] ?? .playlists
                if model.view.selected != want { model.toggle(want) }
            }
            #endif
        }
    }

    /// The top glow takes its colour from the first row's cover.
    private static func glowPicture(_ screen: LibraryScreen) -> URL? {
        guard case .loaded(let rows, _, _) = screen else { return nil }
        return rows.lazy.compactMap { $0.images?.glowPicture }.first
    }

    /// The second row: the order, the music library, then "Neue Playlist" and shuffle at the right edge. An empty
    /// list has nothing to sort or shuffle; the music library (the way back out of an empty one) and "Neue Playlist" stay.
    @ViewBuilder
    private func tools(_ view: LibraryView) -> some View {
        let bare = Self.isBare(view.screen)
        let libraries = view.libraries
        let addsPlaylist = !view.deviceOnly && (view.selected == nil || view.selected == .playlists)
        if !bare || !libraries.isEmpty || addsPlaylist {
            HStack(spacing: SwiftlyTokens.Spacing.sm) {
                // Long names scroll like the capsules above (`ChipRow`); the glyphs keep their place at the right edge.
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: SwiftlyTokens.Spacing.sm) {
                        let choices = view.sortChoices
                        if !bare, choices.count > 1 {
                            SwiftlyChip(view.sortLabel, icon: Image(icon: "arrow.up.arrow.down", size: 16)) {
                                select(SelectionRequest(title: String(localized: "Sortieren"),
                                                        entries: choices.enumerated().map { .init(id: $0.offset, label: $0.element.label, selected: $0.element.selected) },
                                                        select: { model.setSort(choices[$0].sort) }))
                            }
                            .accessibilityLabel(Text(verbatim: String(localized: "Sortieren") + ": " + view.sortLabel))
                        }
                        if !libraries.isEmpty {
                            SwiftlyChip(libraries.first(where: \.selected).map(Self.name) ?? String(localized: "Alle Musik"),
                                        icon: Image(icon: "line.3.horizontal.decrease", size: 16)) {
                                select(SelectionRequest(title: String(localized: "Welche Musik?"),
                                                        entries: libraries.enumerated().map { .init(id: $0.offset, label: Self.name($0.element), selected: $0.element.selected) },
                                                        select: { index in Task { await model.selectLibrary(id: libraries[index].id) } }))
                            }
                        }
                    }
                    // Inside the scroll view, so the chips run out at the screen edge and not at the margin.
                    .padding(.leading, Theme.edgeSpacing)
                    // The scroll view cuts at its own height: the 44 pt of the glyphs keep the chips' touch fields whole.
                    .frame(minHeight: SwiftlyTokens.Size.controlHeight)
                }
                .scrollBounceBehavior(.basedOnSize, axes: .horizontal)
                if addsPlaylist {
                    ToolGlyph(symbol: "plus", label: String(localized: "Neue Playlist"), action: newPlaylist)
                }
                if !bare, !view.deviceOnly {
                    ToolGlyph(symbol: "shuffle", label: view.shuffleLabel, busy: view.shuffling) { model.shuffleAll() }
                }
            }
            .musicParts()
            // The glyphs' 44 pt fields reach past the margin so their ink ends on it.
            .padding(.trailing, Theme.edgeSpacing - ToolGlyph.overhang)
            // The 44 pt fields reach past the 32 pt chips; the template measures from the chips: 16 above, 20 to the rows.
            .padding(.vertical, -(SwiftlyTokens.Size.controlHeight - SwiftlyTokens.Size.chipHeight) / 2)
            .padding(.bottom, SwiftlyTokens.Spacing.md)
        }
    }

    private static func name(_ library: LibraryChoice) -> String { library.id == nil ? String(localized: "Alle Musik") : library.name }

    private static func loads(_ screen: LibraryScreen) -> Bool {
        if case .loading = screen { return true }
        return false
    }

    private static func isLoaded(_ screen: LibraryScreen) -> Bool {
        if case .loaded = screen { return true }
        return false
    }

    private static func isFailed(_ screen: LibraryScreen) -> Bool {
        switch screen {
        case .offline, .failed: true
        default: false
        }
    }

    private static func isBare(_ screen: LibraryScreen) -> Bool {
        if case .empty = screen { return true }
        return false
    }

    /// Lieblingssongs, Geladen and everything with a page of its own, as covers.
    @ViewBuilder
    private func grid(_ view: LibraryView, pinned: [PinnedView]) -> some View {
        let loading = Self.loads(view.screen)
        let (rows, end): ([EntityRow], ListEnd?) = if case .loaded(let rows, let end, _) = view.screen { (rows, end) } else { ([], nil) }
        if !pinned.isEmpty || !rows.isEmpty || loading {
            WidthGrid(wide: wide, margin: Theme.edgeSpacing, gap: StartMetric.gridGap, minTile: SwiftlyTokens.Size.gridTileAlbumMin,
                      compact: 2, regular: StartMetric.libraryColumns(wide: true)) { count, side in
                LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: StartMetric.gridGap, alignment: .top), count: count),
                          alignment: .leading, spacing: StartMetric.gridRowGap) {
                    ForEach(pinned, id: \.kind) { pinned in
                        let heart = pinned.kind == .favourites
                        let route: MusicRoute = heart ? .favourites : .downloaded
                        MusicTile(images: nil, tintKey: nil, title: pinned.title, line: pinned.line, side: side, zoom: heart ? route : nil, zoomRow: "library-pinned",
                                  action: { push(route) }, heart: heart, glyph: heart ? nil : "arrow.down")
                    }
                    ForEach(rows, id: \.key) { row in
                        // Equal rows are left alone: every page that arrives hands over the whole list again.
                        StableRow(row: row, extra: AnyHashable(side)) { row in
                            MusicTile(images: row.images, tintKey: row.tintKey, title: row.title, line: row.line, side: side, zoom: row.route, zoomRow: "library",
                                      action: { open(row) }, round: row.kind == .artist, downloaded: row.downloaded)
                                .collectionMenu(row.route, shape: .tile, place: "library", editName: row.title, download: row.download)
                        }
                        .equatable()
                        .onAppear { if let end { paging(row, in: rows, end: end) } }
                    }
                    if loading {
                        ForEach(0 ..< 6, id: \.self) { _ in LibraryTilePlaceholder(side: side, round: view.selected == .artists) }
                            .transition(.opacity)
                    }
                }
                .padding(.horizontal, Theme.edgeSpacing)
            }
            .padding(.top, SwiftlyTokens.Spacing.xs)
        }
    }

    @ViewBuilder
    private func list(rows: [EntityRow], end: ListEnd) -> some View {
            ForEach(rows, id: \.key) { row in
                // Equal rows are left alone: every page that arrives hands over the whole list again.
                StableRow(row: row) { row in
                        EntitySongRow(row: row, play: { open(row) }, actions: SongActions(
                            next: { model.songPlayNext(id: row.id) },
                            queue: { model.songAddToQueue(id: row.id) },
                            mix: { model.songMix(id: row.id) },
                            playlist: { edit.openAdd(.songs(ids: [row.id])) },
                            heart: (row.favourite, { model.toggleFavourite(id: row.id) }),
                            album: row.albumId.map { id in { push(.album(id: id)) } },
                            artist: row.artistId.map { id in { push(.artist(id: id)) } },
                            download: DownloadAction(state: row.downloaded ? .loaded : .notLoaded,
                                                     load: { model.downloadSong(id: row.id) }, remove: { model.removeSongDownload(id: row.id) }),
                            song: .init(title: row.title, line: row.line, images: row.images, tintKey: row.tintKey)
                        ))
                }
                .equatable()
                .onAppear { paging(row, in: rows, end: end) }
            }
        MusicListEnd(end: end, retry: model.retryMore, more: model.loadMore, look: MusicPartsA.statusLook)
    }

    /// The core pages 100 at a time: ask for the next page when one of the last thirty rows appears, most of a second before a
    /// fast flick reaches the end.
    private func paging(_ row: EntityRow, in rows: [EntityRow], end: ListEnd) {
        guard end.wantsMore, rows.suffix(30).contains(where: { $0.key == row.key }) else { return }   // only the last keys: no O(n) search per tile
        model.loadMore()
    }

    /// "Neue Playlist": the name first, then the core makes it (the list refreshes by itself).
    private func newPlaylist() {
        edit.ask(title: String(localized: "Neue Playlist"), button: String(localized: "Anlegen")) { edit.create(name: $0) }
    }

    private func open(_ row: EntityRow) {
        if row.kind == .song {
            model.playSong(id: row.id)
            AppCore.shared.session.recentChanged()
        } else {
            row.open(push: push)
        }
    }
}

/// A bare glyph button of the second row: 22 pt in a 44 pt field; a ring stands in while its work runs.
private struct ToolGlyph: View {
    let symbol: String
    let label: String
    var busy = false
    let action: () -> Void

    private static let glyph: CGFloat = 22   // token-lint: allow template glyph
    /// How far the field reaches past the ink.
    static let overhang = (SwiftlyTokens.Size.controlHeight - glyph) / 2

    var body: some View {
        Button(action: action) {
            Group {
                if busy { SwiftlySpinner(color: Theme.font) } else {
                    Image(icon: symbol, size: Self.glyph).font(.system(size: Self.glyph)).foregroundStyle(Theme.font)   // token-lint: allow template glyph
                }
            }
            .frame(width: SwiftlyTokens.Size.controlHeight, height: SwiftlyTokens.Size.controlHeight)
            .contentShape(Rectangle())
        }
        .buttonStyle(SwiftlyWashPressStyle(.dim))
        .disabled(busy)
        .accessibilityLabel(Text(verbatim: label))
    }
}

/// A tile that is on its way: the cover and its two lines, quiet.
private struct LibraryTilePlaceholder: View {
    let side: CGFloat
    let round: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: SwiftlyTokens.Spacing.sm) {
            SwiftlySkeleton(corner: round ? side / 2 : SwiftlyCorner.tileSmall, fill: Theme.area).frame(width: side, height: side)
            SwiftlySkeletonBar(width: side * 0.7, height: 12, fill: Theme.area)   // token-lint: allow placeholder title
            SwiftlySkeletonBar(width: side * 0.4, height: 10, fill: Theme.area)   // token-lint: allow placeholder line
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("Lädt"))
    }
}

/// A pinned row of Bibliothek: a square the caller fills, title, quiet line (Lieblingssongs, Geladen).
struct PinnedLine<Art: View>: View {
    let title: String
    let line: String?
    @ViewBuilder let art: Art

    var body: some View {
        EntityLine(title: title, line: line) {
            art.clipShape(RoundedRectangle(cornerRadius: Theme.cornerSmall, style: .continuous))
        }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(Text(verbatim: [title, line].compactMap { $0 }.joined(separator: ", ")))
    }
}
