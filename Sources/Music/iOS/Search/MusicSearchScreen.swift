import SwiftlyDesign
import SwiftUI
import SwiftlyMusicCore

/// **Suche on `SearchModel`, built like the Player's iPhone search** (`SearchView`, narrow): the tab page's header with the
/// title, the field floating at the bottom above the mini player and riding on the keyboard, "Zuletzt gesucht" with the
/// Player's rows, then the genres.
///
/// Typing: every keystroke goes to the core, which debounces 300 ms, shows `searching` at once and keeps the old hits.
/// Results: capsules, the top hit, Songs, Alben, Künstler, Playlists. A result that opens sends `submit` so the term is
/// remembered. `SearchScreen` decides idle / searching / results / no results / failed / offline.
///
/// The way in is the round button beside the mini player (`MusicRoot`): it brings this page and opens the
/// field (`musicSearchFocusTick`).
struct MusicSearchScreen: View {
    let model: SearchModel
    /// Room under the content: the bar, the mini player row and the gap (from `MusicRoot`).
    let bottomClearance: CGFloat
    @Environment(\.musicPush) private var push
    @Environment(\.swiftlyZoomPick) private var pick
    @Environment(\.tabStillTimes) private var tabAgain
    private let requests = AppCore.shared.session.requests
    /// The typed term and the field's focus, shared with the floating field the root draws (`MusicSearchFieldHost`).
    @Bindable var input: MusicSearchInput
    @Environment(\.sectionActive) private var sectionActive
    @Environment(\.musicSearchFocusTick) private var focusTick
    @Environment(\.horizontalSizeClass) private var sizeClass
    /// Old hits dim only when the new ones take longer than a blink (a fast answer never flickers).
    @State private var dimmed = false
    /// The Start glow's colour, kept while a term is typed so the glow stays (the Player keeps its glow too).
    @State private var idleGlow: Color?
    /// The idle page has waited long enough for recents and genres that "nothing" is the honest answer.
    private var wide: Bool { Theme.isWide(sizeClass) }

    var body: some View {
        let view = model.view
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                // Without network the hits come from the files: one quiet line says so.
                if let note = view.note {
                    Text(verbatim: note)
                        .growing(13)   // token-lint: allow quiet line, as the page notes
                        .foregroundStyle(Theme.fontQuiet)
                        .padding(.horizontal, Theme.edgeSpacing)
                        .padding(.bottom, 8)   // token-lint: allow note to list
                }
                switch view.screen {
                case .idle(let recentsTitle, _, let recents, let genresTitle, let genres, let genresLoading):
                    OutageNotice(text: view.outage) { Task { await model.start() } }
                    idle(recentsTitle, recents, genresTitle, genres, genresLoading: genresLoading)
                // One branch for the old hits and the new ones: a row stays the same row while a term is typed, so nothing
                // blinks and a row pulled open stays open.
                case .searching, .results:
                    if let hits = Self.hits(view.screen) {
                        let old = isSearching && dimmed
                        results(hits, view: view)
                            .opacity(old ? 0.5 : 1)   // token-lint: allow old hits while the new ones load
                            .animation(SwiftlyMotion.animation(.quick, reduceMotion: Theme.motionReduced), value: old)
                    } else {
                        RowsPlaceholder(count: 5)
                    }
                case .noResults(let term, let title):
                    PageMessage(title: title, line: String(localized: "Zu „\(term)“ gibt es hier nichts."), symbol: "magnifyingglass")
                case .failed(_, let message, let retry):
                    LoadFailed(title: String(localized: "Server ist abgetaucht"), line: message, retry: retry, action: model.retry)
                case .offline(_, let title, let retry):
                    OfflineMessage(title: title, retry: retry, action: model.retry)
                }
            }
            // Regular width (iPad): hits stand centred at the read width; the idle page centres its recents itself so the
            // genre grid can use the full width.
            .musicReadColumn(wide: wide && !isIdle && !showsResults)
            .padding(.top, PageHeader.contentGap)
            // The last row stays clear of the floating field, the mini player and the bar.
            .padding(.bottom, bottomClearance + fieldRoom)
        }
        .scrollIndicators(.hidden)
        // Scrolling closes the keyboard: at once while nothing is typed (the Player's search), with the finger once a word stands.
        .scrollDismissesKeyboard(input.text.isEmpty ? .immediately : .interactively)
        // The capsules are pinned under the title: they sit in front of the top blur, never under it.
        .toTop(anotherTime: tabAgain, active: sectionActive)
        .pinnedHeader("Suche", glowTone: glowTone(view.screen) ?? idleGlow) { chips }
        // Why a heart sprang back or a mix did not come (the core's words).
        .pageNotice(view.notice, dismiss: model.dismissNotice)
        .onChange(of: glowTone(view.screen), initial: true) { _, tone in if let tone, tone != idleGlow { idleGlow = tone } }
        // The search button beside the mini player: the page comes, then the field opens (and rides up on the keyboard).
        .onChange(of: focusTick, initial: true) { _, tick in if tick > 0 { input.focused = true } }
        .onChange(of: sectionActive) { _, shown in if !shown { input.focused = false } }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .background(Theme.reason.ignoresSafeArea())
        .onChange(of: input.text) { _, new in model.setText(new) }
        .task(id: isSearching) {
            guard isSearching else { dimmed = false; return }
            try? await Task.sleep(for: .milliseconds(200))   // token-lint: allow dim delay
            if !Task.isCancelled { dimmed = true }
        }
        // Only while this place is shown: the loop picks up from the core's version when the place comes back.
        .task(id: sectionActive) { if sectionActive { await model.observe() } }
        .followsRequests(sectionActive && view.screen.showsOutside)
        // The server is back: a search that failed asks again, and the genres that could not come are fetched.
        .onChange(of: ServerReturn.shared.round) {
            switch model.view.screen {
            case .failed, .offline: model.retry()
            case .idle(_, _, _, _, let genres, _) where genres.isEmpty: Task { await model.start() }
            default: break
            }
        }
        // The genres or the hits could not be read: the server's first answer brings them.
        .knocksAtServer(while: Self.waits(view)) { Task { await model.start() }; return true }
        .task {
            await model.start()
            #if DEBUG
            if let term = UserDefaults.standard.string(forKey: "MusicProofSearch") {
                try? await Task.sleep(for: .seconds(8))
                input.text = term
            }
            if SearchModeProof.requested {
                await SearchModeProof.run(inFront: { sectionActive }, enter: { input.focused = true }, leave: { input.text = ""; input.focused = false })
            }
            #endif
        }
    }

    private static func waits(_ view: SearchView) -> Bool {
        if case .failed = view.screen { return true }
        return view.outage != nil
    }

    /// The hits to show: the found ones, or the last ones while the next search runs.
    private static func hits(_ screen: SearchScreen) -> ResultsView? {
        let hits: ResultsView? = switch screen {
        case .searching(_, let previous): previous
        case .results(_, let found): found
        default: nil
        }
        #if DEBUG
        return hits.map { WorstCase.results(HolenProof.patched($0)) }
        #else
        return hits
        #endif
    }

    /// The top glow takes the first genre tile's fixed colour while idle (the tiles carry no cover any more).
    private func glowTone(_ screen: SearchScreen) -> Color? {
        guard case .idle(_, _, _, _, let genres, _) = screen, let first = genres.first else { return nil }
        return GenreLook.color(for: first.name)
    }

    // MARK: Field

    /// Room the floating field takes above the mini player row: the field and the gap under it.
    private var fieldRoom: CGFloat { SwiftlyTokens.Size.searchField + SwiftlyTokens.Spacing.floatGap }

    // MARK: Capsules

    @ViewBuilder
    private var chips: some View {
        if showsChips {
            ChipRow(items: model.view.chips.map { ($0.kind, $0.label, $0.selected) }) { model.toggle($0) }
                // The capsules scroll edge to edge: out of the header's side margins (they bring their own).
                .padding(.horizontal, -Theme.edgeSpacing)
                .padding(.top, PageHeader.chipsTop)
        }
    }

    /// Capsules belong to a search, not to its answer: they stand from the first typed letter and with every state of
    /// a search (loading, hits, none, failed), so they come and go with the page. Tied to the hits they arrived late
    /// on a real iPhone, after the network.
    private var showsChips: Bool { !(nothingFound && model.view.selected == nil) && !model.view.chips.isEmpty && (!isIdle || !input.text.isEmpty) }

    /// Nothing found: nothing to filter either. A chosen capsule stays all the same, it is the way back to the other hits.
    private var nothingFound: Bool {
        if case .noResults = model.view.screen { return true }
        return false
    }

    /// Hits on the page (also the old ones under a new search): lists take the read column themselves, the rail runs full width.
    private var showsResults: Bool {
        switch model.view.screen {
        case .results: true
        case .searching(_, let previous): previous != nil
        default: false
        }
    }

    private var isSearching: Bool {
        if case .searching = model.view.screen { return true }
        return false
    }

    private var isIdle: Bool {
        if case .idle = model.view.screen { return true }
        return false
    }

    // MARK: Idle

    @ViewBuilder
    private func idle(_ recentsTitle: String, _ recents: [String], _ genresTitle: String, _ genres: [GenreTile], genresLoading: Bool) -> some View {
        if !recents.isEmpty {
            recent(recentsTitle, recents).musicReadColumn(wide: wide)
        }
        asked
        // The genres of the own library, each tile with its colour and glyph (`GenreGridTile`). No genres from the server: no section.
        if !genres.isEmpty {
            GroupsTitle(verbatim: genresTitle)
                .accessibilityAddTraits(.isHeader)
                .padding(.top, recents.isEmpty ? 0 : SwiftlyTokens.Spacing.lg)
                .musicGridColumn(wide: wide)
            WidthColumns(wide: wide, margin: Theme.edgeSpacing, gap: LibraryMetric.gridGap, minTile: SwiftlyTokens.Size.gridTileGenreMin,
                         compact: StartMetric.searchGenreColumns(wide: false), regular: StartMetric.searchGenreColumns(wide: true),
                         capped: true) { count in
                let columns = Array(repeating: GridItem(.flexible(), spacing: LibraryMetric.gridGap, alignment: .top), count: count)
                LazyVGrid(columns: columns, spacing: LibraryMetric.gridGap) {
                    ForEach(genres, id: \.name) { genre in
                        Button { pick?.note(.genre(name: genre.name), row: "genre"); push(.genre(name: genre.name)) } label: { GenreGridTile(name: genre.name, images: genre.images, tintKey: genre.tintKey) }
                            .buttonStyle(Theme.PressButton())
                    }
                }
                .padding(.horizontal, Theme.edgeSpacing)
            }
        }
        if recents.isEmpty && genres.isEmpty {
            if genresLoading { genreSkeleton } else { emptyHint }
        }
    }

    /// "Zuletzt angefragt": what the account asked the Engine for, newest first; "Alle ›" opens the requests page. Only with
    /// an Engine that takes requests, and only once something was asked for.
    @ViewBuilder
    private var asked: some View {
        if requests.isOn, case .loaded(let mine, let waiting) = requests.part.lists, !mine.isEmpty || !waiting.isEmpty {
            OutsideRail(title: String(localized: "Zuletzt angefragt"), all: { push(.fetching) }) {
                ForEach(mine.prefix(Self.askedMost), id: \.id) { row in
                    OutsideTile(key: row.key, kind: row.kind, title: row.title, line: row.line, imageUrl: row.imageUrl,
                                side: StartMetric.smallSide(wide: wide), status: row.status, zoomRow: "asked") {
                        if let page = HolenRoute.route(for: row.key) { push(page) } else { push(.fetching) }
                    }
                }
            }
            .padding(.top, SwiftlyTokens.Spacing.lg)
            .padding(.bottom, SwiftlyTokens.Spacing.sm)
        }
    }

    /// The rail is a glance; the page behind "Alle" has the rest.
    private static let askedMost = 12   // token-lint: allow count

    /// **"Zuletzt gesucht", the Player's way** (`SearchView.recent`): the shared head with "Löschen", then one row per
    /// term with the clock glyph and a cross that forgets it. A tap searches the word again.
    private func recent(_ title: String, _ recents: [String]) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            RecentSearchesHeader(title: { category(title) }, clear: model.clearRecents)
                .padding(.horizontal, Theme.edgeSpacing)
            ForEach(recents, id: \.self) { term in
                // A swipe to the left forgets this one term (Apple Music's way); the tap searches it again.
                SongSwipeRow(leading: nil, trailing: forget(term), onTap: {
                    input.text = term
                    input.focused = false
                    model.tapRecent(term)
                }) {
                    HStack(spacing: SwiftlyTokens.Spacing.md) {
                        Image(icon: "clock.arrow.circlepath", size: 17)
                            .font(Theme.body)
                            .foregroundStyle(Theme.fontQuiet)
                            .frame(width: 20)   // token-lint: allow as the Player's recent row glyph column
                            .accessibilityHidden(true)
                        Text(verbatim: term)
                            .growing(Theme.listTitleStep)
                            .foregroundStyle(Theme.font)
                            .lineLimit(1)
                        Spacer(minLength: 0)
                        Button { model.removeRecent(term) } label: {
                            Image(icon: "xmark", size: 14)
                                .font(Theme.glyphInline)
                                .foregroundStyle(Theme.fontVeryQuiet)
                                .frame(width: SwiftlyTokens.Size.controlHeight, height: SwiftlyTokens.Size.controlHeight, alignment: .trailing)
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(SwiftlyWashPressStyle(.dim))
                        .accessibilityLabel(Text("Entfernen"))
                    }
                    .padding(.horizontal, Theme.edgeSpacing)
                    // `minHeight`: a larger system font grows the row instead of clipping the word.
                    .frame(minHeight: 44)   // token-lint: allow hit target, as the Player's
                    .contentShape(Rectangle())
                }
            }
        }
        // A swiped-away term leaves sideways, then the rows below close the gap in one move.
        .animation(Motion.noticeMove, value: recents.count)
    }

    private func forget(_ term: String) -> SwipeAct {
        SwipeAct(symbol: "minus.circle", label: "Entfernen", color: Color(token: SwiftlyDesignTokens.Palette.stateError), destructive: true, leaves: true) {
            model.removeRecent(term)
        }
    }

    /// The genre grid's place while recents and genres have not arrived: no hint flashing before the tiles.
    private var genreSkeleton: some View {
        WidthColumns(wide: wide, margin: Theme.edgeSpacing, gap: LibraryMetric.gridGap, minTile: SwiftlyTokens.Size.gridTileGenreMin,
                     compact: StartMetric.searchGenreColumns(wide: false), regular: StartMetric.searchGenreColumns(wide: true),
                     capped: true) { count in
            let columns = Array(repeating: GridItem(.flexible(), spacing: LibraryMetric.gridGap, alignment: .top), count: count)
            LazyVGrid(columns: columns, spacing: LibraryMetric.gridGap) {
                ForEach(0..<6, id: \.self) { _ in
                    SwiftlySkeleton(corner: SwiftlyCorner.card).frame(height: GenreGridTile.height)
                }
            }
            .padding(.horizontal, Theme.edgeSpacing)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("Lädt"))
    }

    /// Nothing typed, nothing searched yet and no genres: the Player's notice, not an empty state.
    private var emptyHint: some View {
        VStack(spacing: SwiftlyTokens.Spacing.sm) {
            Image(icon: "magnifyingglass", size: 44)   // token-lint: allow as the Player's empty-search glyph
                .font(.app(size: 44))   // token-lint: allow as the Player's empty-search glyph
                .foregroundStyle(Theme.font)
                .accessibilityHidden(true)
            Text("Künstler, Alben und Songs durchsuchen")
                .growing(15)   // token-lint: allow as the Player's empty-search line
                .foregroundStyle(Theme.fontQuiet)
                .multilineTextAlignment(.center)
                .padding(.horizontal, Theme.edgeSpacing)
        }
        .frame(maxWidth: .infinity)
        .padding(.top, SwiftlyTokens.Spacing.xl * 3)
    }

    /// The search heading at the level of every group title (the Player's `SearchView.category`).
    private func category(_ title: String) -> some View {
        Text(verbatim: title)
            .growing(20, .semibold)   // token-lint: allow Theme.rail, growing
            .tracking(Theme.lockSection)
            .foregroundStyle(Theme.font)
            .lineLimit(1)
            .accessibilityAddTraits(.isHeader)
    }

    // MARK: Results

    @ViewBuilder
    private func results(_ hits: ResultsView, view: SearchView) -> some View {
        if let top = hits.top {
            VStack(alignment: .leading, spacing: 0) {
                heading(top.title)
                EntityButton(row: top.row, open: open, place: "top") { EntityListRow(row: Self.named(top.row), place: "top") }
                    .padding(.bottom, SwiftlyTokens.Spacing.lg)
            }
            .musicReadColumn(wide: wide)
        }
        section(.songs, hits.songs, view: view) { row in
            EntitySongRow(row: row, play: { open(row) }, actions: SongActions(
                next: { model.songPlayNext(id: row.id) },
                queue: { model.songAddToQueue(id: row.id) },
                mix: { model.songMix(id: row.id) },
                playlist: { AppCore.shared.session.playlistEditModel().openAdd(.songs(ids: [row.id])) },
                heart: (row.favourite, { model.toggleFavourite(id: row.id) }),
                album: row.albumId.map { id in { push(.album(id: id)) } },
                artist: row.artistId.map { id in { push(.artist(id: id)) } },
                download: DownloadAction(state: row.downloaded ? .loaded : .notLoaded,
                                         load: { model.downloadSong(id: row.id) }, remove: { model.removeSongDownload(id: row.id) }),
                song: .init(title: row.title, line: row.line, images: row.images, tintKey: row.tintKey)
            ))
        }
        section(.albums, hits.albums, view: view) { row in
            EntityButton(row: row, open: open) { EntityListRow(row: row) }
        }
        section(.artists, hits.artists, view: view) { row in
            EntityButton(row: row, open: open) { EntityListRow(row: row) }
        }
        section(.playlists, hits.playlists, view: view) { row in
            EntityButton(row: row, open: open) { EntityListRow(row: row) }
        }
        // Holen: what the library lacks (only with an Engine that takes requests; the core sends none otherwise).
        if requests.isOn {
            let artists = hits.outside.filter { $0.kind == .artist }
            let titles = hits.outside.filter { $0.kind != .artist }
            if !titles.isEmpty { outside(hits.outsideTitle, titles) }
            if !artists.isEmpty { outside(String(localized: "Künstler, die noch fehlen"), artists) }
        }
        // The chosen capsule has no hits, the other kinds do.
        if isBare(hits) { PageMessage(title: String(localized: "Nichts gefunden"), symbol: "magnifyingglass") }
    }

    private func isBare(_ hits: ResultsView) -> Bool {
        hits.top == nil && hits.songs.isEmpty && hits.albums.isEmpty && hits.artists.isEmpty && hits.playlists.isEmpty
            && (!requests.isOn || hits.outside.isEmpty)
    }

    /// The top hit says what it is: an artist's row carries only a count of albums.
    private static func named(_ row: EntityRow) -> EntityRow {
        var row = row
        if row.kind == .artist { row.line = String(localized: "Künstler") }
        return row
    }

    private func outside(_ title: String, _ items: [OutsideItem]) -> some View {
        OutsideRail(title: title) {
            ForEach(items, id: \.key) { item in
                OutsideTile(key: item.key, kind: item.kind, title: item.title, line: item.line, imageUrl: item.imageUrl,
                            side: StartMetric.smallSide(wide: wide)) { openOutside(item) }
            }
        }
        .padding(.bottom, SwiftlyTokens.Spacing.lg)
    }

    private func openOutside(_ item: OutsideItem) {
        input.focused = false
        model.submit()
        // A song has no page of its own: its plus asks for it.
        if let page = HolenRoute.route(for: item.key) { push(page) }
        else if requests.item(item.key)?.canRequest ?? true { SwiftlyHaptics.tap(.light); requests.request(item.key) }
    }

    @ViewBuilder
    private func section<Row: View>(_ kind: SearchKind, _ rows: [EntityRow], view: SearchView, @ViewBuilder row: @escaping (EntityRow) -> Row) -> some View {
        if !rows.isEmpty {
            VStack(alignment: .leading, spacing: 0) {
                if !label(kind, view).isEmpty { heading(label(kind, view)) }
                LazyVStack(spacing: 0) { ForEach(rows, id: \.key) { row($0) } }
                    .padding(.bottom, SwiftlyTokens.Spacing.lg)
            }
            .musicReadColumn(wide: wide)
        }
    }

    private func label(_ kind: SearchKind, _ view: SearchView) -> String {
        view.chips.first { $0.kind == kind }?.label ?? ""
    }

    private func open(_ row: EntityRow) {
        input.focused = false
        model.submit()
        if row.kind == .song {
            model.playSong(id: row.id)
            AppCore.shared.session.recentChanged()
        } else {
            row.open(push: push)
        }
    }

    /// A results group heading: the shared group title (the Player's search headings sit at the same level).
    private func heading(_ title: String) -> some View {
        GroupsTitle(verbatim: title)
            .accessibilityAddTraits(.isHeader)
    }
}

/// **A genre as a card** (template „GenreTile“): the genre's fixed colour, the name on the left, its whole cover on the right (`GenreFace`).
struct GenreGridTile: View {   // lint-components: allow Music-only card; the package tile stays untouched
    let name: String
    var images: ImageUrls?
    var tintKey: String?
    /// Which place of the page the tile stands in, for the zoom (`musicZoomSource(_:row:)`).
    var zoomRow = "genre"
    @Environment(\.dynamicTypeSize) private var typeSize

    static let height: CGFloat = 72   // token-lint: allow template GenreTile

    var body: some View {
        let token = SwiftlyTokens.TypeScale.labelRowTitle
        let shape = RoundedRectangle(cornerRadius: SwiftlyCorner.card, style: .continuous)
        Color.clear
            .frame(height: Self.height)
            .frame(maxWidth: .infinity)
            .background {
                GenreFace(name: name, images: images, tintKey: tintKey)
            }
            .overlay(alignment: .leading) {
                Text(verbatim: name)
                    .partText(token)
                    .foregroundStyle(SwiftlyTokens.Colors.textPrimary.color)
                    // A grown name takes a second line; a word wider than the tile gives way a little before it is cut.
                    .lineLimit(typeSize > .xLarge ? 2 : 1)
                    .minimumScaleFactor(typeSize > .xLarge ? 0.8 : 1)
                    .multilineTextAlignment(.leading)
                    .padding(.leading, SwiftlyTokens.Spacing.lg)
                    .padding(.trailing, GenreFace.room(images))
            }
            .swiftlyFixedHeightType()
            .clipShape(shape)
            .contentShape(shape)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(Text(verbatim: name))
            .accessibilityAddTraits(.isButton)
            .musicZoomSource(.genre(name: name), row: zoomRow)
    }
}
