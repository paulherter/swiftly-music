import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

extension AppCore {
    /// The language the Player's search keyboard lays its letters out for.
    nonisolated static var language: String { Bundle.main.preferredLocalizations.first.map { String($0.prefix(2)) } ?? "en" }
}

/// **Suche on Apple TV**: the Player's keyboard stands at the left, the hits beside it. Every letter searches, the old hits stay
/// until the new ones are there. Right from the keyboard leads to the first hit, Menu back to the last key, and from there out.
struct MusicTVSearch: View {
    let model: SearchModel
    let session: MusicSession
    let leave: () -> Void

    @State private var term = ""
    @FocusState private var focus: SearchTarget?
    /// The key pressed last: whoever comes back lands on it.
    @State private var lastKey = "A"
    /// The hit that had the focus, until the hits change.
    @State private var lastHit: SearchTarget?
    /// Where the focus stood last, and where it stood when a page opened over this one: Menu there leads back to it.
    @State private var lastPlace: SearchTarget?
    @State private var opened: SearchTarget?
    /// The column of hits goes back to its beginning.
    @State private var tops = 0

    /// What the field finds, short enough for the keyboard's width.
    private static let kinds = [String(localized: "Songs"), String(localized: "Alben"), String(localized: "Künstler")].joined(separator: ", ")
    private static let hits = "hits", chips = "chips", songs = "songs", recents = "recents", genres = "genres"

    var body: some View {
        let view = model.view
        let found = Self.found(view.screen)
        ZStack(alignment: .topLeading) {
            // Without covers of its own the page takes Start's colour.
            MusicTVBackdropTeller(look: .glow(MusicTVTone.glow(Self.tint(view.screen, found)) ?? MusicTVTone.start))
            TVSearchKeyboard(term: $term, focus: $focus, placeholder: Self.kinds)
                .focusSection()
                .defaultFocus($focus, .key(lastKey), priority: .userInitiated)
                .padding(.leading, Theme.edgePage)
                .padding(.top, MusicTVSpec.filterTop)
            // One surface: the chips lie over the hits, they do not push them down.
            ZStack(alignment: .topLeading) { column(view, found) }
                .frame(width: Theme.screenWidth - Self.leading, height: Theme.screenHeight, alignment: .topLeading)
                .focusSection()
                .defaultFocus($focus, lastHit ?? Self.first(view, found), priority: .userInitiated)
                .padding(.leading, Self.leading)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .ignoresSafeArea()
        .onExitCommand {
            guard focus != nil, !Self.isKey(focus) else { return leave() }
            focus = .key(lastKey)
            tops += 1
        }
        .onChange(of: focus) { _, now in
            guard let now else { return }
            lastPlace = now
            opened = nil
            if case .key(let id) = now { lastKey = id } else { lastHit = now }
        }
        .onChange(of: term) { _, new in if new != model.view.text { model.setText(new) } }
        .onChange(of: found) { _, _ in
            guard Self.isKey(focus) else { return }
            lastHit = nil
            tops += 1
        }
        .tvFocusGuard("search", key: Self.kind(view.screen))
        .musicTVNotice(view.notice) { model.dismissNotice() }
        .followsRequests(view.screen.showsOutside)
        .onDisappear { opened = lastPlace }
        // "Erneut versuchen" goes with its message: the keyboard has the focus again, as when the search opened.
        .musicTVRefocus(place: Self.failed(view), free: { focus == nil }) { focus = .key(lastKey) }
        .followsServerReturn(search: model)
        .task { await model.observe() }
        .task {
            term = model.view.text
            // Whoever comes here wants to type: the focus goes to the last key, or back to the hit a page was opened from. Once
            // more after tvOS made its own move, as the Player's search does.
            let target = opened ?? .key(lastKey)
            focus = target
            try? await Task.sleep(for: .milliseconds(120))   // token-lint: allow the Player's TV search waits as long
            if !Task.isCancelled, opened != nil || !Self.isKey(focus) { focus = target }
        }
        .task {
            if case .idle = model.view.screen { await model.start() }
            #if DEBUG
            // Proof run (`-MusicProofSearch <term>`): the term on the keyboard once the genres stand.
            if let proof = UserDefaults.standard.string(forKey: "MusicProofSearch") {
                try? await Task.sleep(for: .seconds(2))
                term = proof
            }
            #endif
        }
    }

    // MARK: What there is

    /// A message with "Erneut versuchen" stands where the hits belong.
    private static func failed(_ view: SearchView) -> Bool {
        switch view.screen {
        case .failed, .offline: true
        case .idle(_, _, let recents, _, let genres, _): recents.isEmpty && genres.isEmpty && view.outage != nil
        default: false
        }
    }

    /// The hits to show: the found ones, or the last ones while the next search runs.
    private static func found(_ screen: SearchScreen) -> ResultsView? {
        let hits: ResultsView? = switch screen {
        case .searching(_, let previous): previous
        case .results(_, let results): results
        default: nil
        }
        guard var hits else { return nil }
        #if DEBUG
        hits = HolenProof.patched(hits)
        #endif
        if !AppCore.shared.session.requests.isOn { hits.outside = [] }
        return WorstCase.results(hits)
    }

    private static func isKey(_ target: SearchTarget?) -> Bool { if case .key = target { true } else { false } }

    /// Whether there can be a hit under the focus; a change asks the focus engine again.
    private static func kind(_ screen: SearchScreen) -> Int {
        switch screen {
        case .idle: 0
        case .searching, .results: 1
        case .noResults: 2
        case .failed: 3
        case .offline: 4
        }
    }

    private static func tint(_ screen: SearchScreen, _ hits: ResultsView?) -> String? {
        if case .idle(_, _, _, _, let genres, _) = screen { return genres.lazy.compactMap(\.tintKey).first }
        return hits?.top?.row.tintKey ?? hits.flatMap { ($0.songs + $0.albums + $0.artists + $0.playlists).lazy.compactMap(\.tintKey).first }
    }

    /// Where "right" from the keyboard leads.
    private static func first(_ view: SearchView, _ hits: ResultsView?) -> SearchTarget? {
        if case .idle(_, _, let recents, _, let genres, _) = view.screen {
            return recents.first.map { SearchTarget.recent($0) } ?? genres.first.map { SearchTarget.rail(Self.genres, $0.name) }
        }
        guard let hits else { return nil }
        if view.selected == nil {
            if let top = hits.top { return .hit(top.row.key) }
            if let song = hits.songs.first { return .rail(songs, song.key) }
            return rails(hits).first.flatMap { rail in rail.entries.first.map { SearchTarget.rail(rail.id, $0.id) } }
        }
        if view.selected == .songs { return hits.songs.first.map { SearchTarget.rail(songs, $0.key) } }
        return tiles(hits).first.map { SearchTarget.rail(Self.hits, $0.id) }
    }

    private struct Row: Identifiable {
        let id: String
        let title: String?
        let entries: [MusicTVEntry]
    }

    private static func rails(_ hits: ResultsView) -> [Row] {
        let rows: [Row] = [
            Row(id: "albums", title: nil, entries: hits.albums.compactMap { MusicTVEntry($0) }),
            Row(id: "artists", title: nil, entries: hits.artists.compactMap { MusicTVEntry($0) }),
            Row(id: "playlists", title: nil, entries: hits.playlists.compactMap { MusicTVEntry($0) }),
            Row(id: "outside", title: hits.outsideTitle, entries: outside(hits.outside.filter { $0.kind != .artist })),
            Row(id: "outside-artists", title: String(localized: "Künstler, die noch fehlen"), entries: outside(hits.outside.filter { $0.kind == .artist })),
        ]
        return rows.filter { !$0.entries.isEmpty }
    }

    /// Everything of the chosen kind in one grid; what the library lacks comes last and says so.
    private static func tiles(_ hits: ResultsView) -> [MusicTVEntry] {
        (hits.albums + hits.artists + hits.playlists).compactMap { MusicTVEntry($0) } + outside(hits.outside)
    }

    private static func outside(_ items: [OutsideItem]) -> [MusicTVEntry] {
        items.map { MusicTVEntry($0).lent() }
    }

    // MARK: The column

    /// The scroll surfaces begin left of the drawn edge, so a focused tile there is not cut.
    private static var leading: CGFloat { SearchLayout.historyLeft - MusicTVSpec.hitsGrowth }

    @ViewBuilder private func column(_ view: SearchView, _ hits: ResultsView?) -> some View {
        switch view.screen {
        case .idle(let recentsTitle, _, let recents, let genresTitle, let genres, let loads):
            if recents.isEmpty, genres.isEmpty {
                if let outage = view.outage {
                    status(.error, "wifi.exclamationmark", String(localized: "Server ist abgetaucht"), outage, button: String(localized: "Erneut versuchen")) {
                        Task { await model.start() }
                    }
                } else if !loads { status(.empty, "magnifyingglass", String(localized: "Künstler, Alben und Songs durchsuchen")) }
            } else {
                idle(recentsTitle, recents, genresTitle, genres).transition(.opacity)
            }
        // One branch for the old hits and the new ones: a tile stays the same tile while a word is typed.
        case .searching, .results:
            capsules(view)
            if let hits { results(view, hits) }
        case .noResults(_, let title):
            // A chosen kind is the way back to the other hits.
            if view.selected != nil { capsules(view) }
            status(.empty, "magnifyingglass", title)
        case .failed(_, let words, let retry):
            status(.error, "wifi.exclamationmark", String(localized: "Server ist abgetaucht"), words, button: retry)
        case .offline(_, let title, let retry):
            status(.offline, OfflineWords.symbol, OfflineWords.title(title), button: retry)
        }
    }

    /// The keyboard keeps the focus.
    private func status(_ mode: SwiftlyStatusMode, _ symbol: String, _ title: String, _ text: String? = nil, button: String? = nil,
                        action: (() -> Void)? = nil) -> some View {
        MusicTVStatus(mode: mode, symbol: symbol, title: title, text: text, button: button, takesFocus: false) {
            if let action { action() } else { model.retry() }
        }
            .frame(width: MusicTVSpec.hitsWidth)
            .padding(.leading, MusicTVSpec.hitsGrowth)
    }

    private func capsules(_ view: SearchView) -> some View {
        HStack(spacing: SwiftlyTokens.TV.Spacing.sm) {
            ForEach(view.chips, id: \.label) { chip in
                Button { if !chip.selected { model.toggle(chip.kind) } } label: { Text(verbatim: chip.label) }
                    .buttonStyle(.tvChip(selected: chip.selected))
                    .accessibilityAddTraits(chip.selected ? .isSelected : [])
                    .focused($focus, equals: .rail(Self.chips, chip.label))
            }
            Spacer(minLength: SwiftlyTokens.TV.Spacing.md)
            if let note = view.note {
                Text(verbatim: note).font(MusicTVType.meta).foregroundStyle(Theme.fontQuiet).lineLimit(1)
            }
        }
        .padding(.leading, MusicTVSpec.hitsGrowth)
        .padding(.trailing, Theme.edgePage)
        .focusSection()
        .padding(.top, MusicTVSpec.filterTop)
    }

    // MARK: Nothing typed

    private func idle(_ recentsTitle: String, _ recents: [String], _ genresTitle: String, _ genres: [GenreTile]) -> some View {
        ScrollView(.vertical) {
            VStack(alignment: .leading, spacing: 0) {
                if !recents.isEmpty {
                    title(recentsTitle)
                    ScrollView(.horizontal) {
                        HStack(spacing: SwiftlyTokens.TV.Spacing.sm) {
                            ForEach(recents, id: \.self) { word in
                                Button { again(word) } label: { Text(verbatim: word).lineLimit(1) }
                                    .buttonStyle(.tvCapsule())
                                    .focused($focus, equals: .recent(word))
                            }
                            Button {
                                focus = .key(lastKey)
                                model.clearRecents()
                            } label: { Text("Verlauf löschen") }
                                .buttonStyle(.tvCapsule(leading: Image(icon: "trash")))
                                .focused($focus, equals: .rail(Self.recents, ""))
                        }
                        .frame(maxHeight: .infinity, alignment: .top)
                    }
                    .contentMargins(.leading, MusicTVSpec.hitsGrowth, for: .scrollContent)
                    .contentMargins(.trailing, Theme.edgePage, for: .scrollContent)
                    .scrollIndicators(.hidden)
                    .scrollClipDisabled()
                    .focusSection()
                    .frame(height: MusicTVSpec.recentsRow)
                }
                if !genres.isEmpty {
                    title(genresTitle)
                    MusicTVGenres(genres: genres.map { MusicTVGenreItem($0) }, width: MusicTVSpec.hitsWidth, focus: $focus,
                                  mark: { .rail(Self.genres, $0) })
                        .padding(.leading, MusicTVSpec.hitsGrowth)
                }
            }
            .padding(.top, MusicTVSpec.listFadeTop)
            .padding(.bottom, SwiftlyTokens.TV.Spacing.headerTop)
        }
        .scrollIndicators(.hidden)
        .mask { MusicTVTopFade(height: MusicTVSpec.listFadeTop) }
        .padding(.top, MusicTVSpec.filterTop - MusicTVSpec.listFadeTop)
    }

    private func title(_ words: String) -> some View {
        MusicTVBlockTitle(title: words)
            .padding(.leading, MusicTVSpec.hitsGrowth)
            .frame(height: MusicTVSpec.recentsTitle, alignment: .top)
    }

    /// The word of an earlier search: its capsule goes, so the focus waits on the keyboard for the hits.
    private func again(_ word: String) {
        focus = .key(lastKey)
        term = word
        model.tapRecent(word)
    }

    // MARK: Hits

    @ViewBuilder private func results(_ view: SearchView, _ hits: ResultsView) -> some View {
        if view.selected == .songs, !hits.songs.isEmpty {
            MusicTVSongList(songs: hits.songs.map { MusicTVSong($0) }, numbered: false, top: MusicTVSpec.hitsTop,
                            leading: MusicTVSpec.hitsGrowth - MusicTVSpec.coverRowInset, width: MusicTVSpec.hitsWidth + 2 * MusicTVSpec.coverRowInset,
                            pitch: MusicTVSpec.coverRowPitchWide, focus: $focus, mark: { .rail(Self.songs, $0) }, play: play, actions: actions)
        } else if view.selected != nil {
            let tiles = Self.tiles(hits)
            if tiles.isEmpty { status(.empty, "magnifyingglass", String(localized: "Nichts gefunden")) } else {
                MusicTVGrid(entries: tiles, top: MusicTVSpec.hitsTop, columns: MusicTVSpec.hitsColumns, leading: MusicTVSpec.hitsGrowth,
                            focus: $focus, mark: { .rail(Self.hits, $0) }, press: open)
            }
        } else {
            let rails = Self.rails(hits)
            let first = hits.top != nil || !hits.songs.isEmpty
            if rails.isEmpty, !first { status(.empty, "magnifyingglass", String(localized: "Nichts gefunden")) } else {
                MusicTVShelf(heights: Array(repeating: MusicTVSpec.hitsBlock, count: rails.count + (first ? 1 : 0)), top: MusicTVSpec.hitsTop,
                             at: Self.block(focus, first: first, rails: rails.map(\.id)), toTop: tops) {
                    if first { best(hits, songsTitle: label(.songs, view)) }
                    ForEach(rails) { rail in
                        MusicTVRail(title: rail.title ?? label(rail.id, view), entries: rail.entries, focus: $focus, mark: { .rail(rail.id, $0) },
                                    growth: MusicTVSpec.hitsGrowth, gap: MusicTVSpec.gridGap, height: MusicTVSpec.hitsBlock, press: open, beside: Self.isKey)
                    }
                }
            }
        }
    }

    /// The block that holds the focus.
    private static func block(_ place: SearchTarget?, first: Bool, rails: [String]) -> Int? {
        switch place {
        case .hit: 0
        case .rail(Self.songs, _): 0
        case .rail(let row, _): rails.firstIndex(of: row).map { $0 + (first ? 1 : 0) }
        default: nil
        }
    }

    /// The best hit as a tile, the first songs beside it.
    private func best(_ hits: ResultsView, songsTitle: String) -> some View {
        HStack(alignment: .top, spacing: 0) {
            if let top = hits.top {
                VStack(alignment: .leading, spacing: 0) {
                    MusicTVBlockTitle(title: top.title).frame(height: MusicTVSpec.railTitle, alignment: .top)
                    Button { open(top.row) } label: { MusicTVTopHit(row: top.row) }
                        .buttonStyle(TileStyle())
                        .focused($focus, equals: .hit(top.row.key))
                        .musicTVSongMenu(top.row.kind == .song ? actions(MusicTVSong(top.row)) : nil)
                        .modifier(TopHitMenu(entry: MusicTVEntry(top.row)))
                }
                .frame(width: MusicTVSpec.topHitWidth, alignment: .leading)
                .focusSection()
            }
            if !hits.songs.isEmpty {
                VStack(alignment: .leading, spacing: 0) {
                    MusicTVBlockTitle(title: songsTitle)
                        .padding(.leading, MusicTVSpec.hitsSongsLead)
                        .frame(height: MusicTVSpec.topSongsTitle, alignment: .top)
                    ForEach(hits.songs.prefix(MusicTVSpec.topHitSongs).map { MusicTVSong($0) }) { song in
                        Button { play(song) } label: { MusicTVSongLine(song: song) }
                            .buttonStyle(.tvRow(tall: true))
                            .focused($focus, equals: .rail(Self.songs, song.id))
                            .musicTVSongMenu(actions(song))
                            .frame(height: MusicTVSpec.hitsSongPitch, alignment: .top)
                    }
                }
                .padding(.leading, hits.top == nil ? -MusicTVSpec.coverRowInset : 0)
                .padding(.trailing, Theme.edgePage)
                .focusSection()
            }
        }
        .padding(.leading, MusicTVSpec.hitsGrowth)
        .frame(height: MusicTVSpec.hitsBlock, alignment: .top)
    }

    private func label(_ kind: SearchKind, _ view: SearchView) -> String { view.chips.first { $0.kind == kind }?.label ?? "" }

    private func label(_ rail: String, _ view: SearchView) -> String {
        label(rail == "albums" ? .albums : rail == "artists" ? .artists : .playlists, view)
    }

    // MARK: A press

    /// A hit that opens is what was searched for: the core remembers the word.
    private func open(_ entry: MusicTVEntry) {
        model.submit()
        MusicTVPlay.shared.press(entry, push: push)
    }

    private func open(_ row: EntityRow) {
        if row.kind == .song { play(MusicTVSong(row)) } else if let entry = MusicTVEntry(row) { open(entry) }
    }

    private func actions(_ song: MusicTVSong) -> MusicTVSongActions? {
        MusicTVSongActions(song: song, next: { model.songPlayNext(id: song.track) }, queue: { model.songAddToQueue(id: song.track) },
                           mix: { model.songMix(id: song.track) }, heart: { model.toggleFavourite(id: song.track) })
    }

    private func play(_ song: MusicTVSong) {
        guard case .track(let id) = song.place else { return }
        model.submit()
        model.playSong(id: id)
        session.recentChanged()
    }

    @Environment(\.musicPush) private var push
}

/// The long press of the best hit where it is no song.
private struct TopHitMenu: ViewModifier {
    let entry: MusicTVEntry?

    func body(content: Content) -> some View {
        if let entry { content.musicTVTileMenu(entry) } else { content }
    }
}

/// The best hit: the tile of its kind, and a line that says what an artist is.
private struct MusicTVTopHit: View {
    let row: EntityRow

    var body: some View {
        let artist = row.kind == .artist
        SwiftlyTile(mode: artist ? .person : .square, size: .tv, title: row.title, subtitle: artist ? String(localized: "Künstler") : row.line,
                    width: MusicTVSpec.tile, look: .musicTile) {
            if let images = row.images {
                CoverImage(urls: images, tintKey: row.tintKey, side: MusicTVSpec.tile, symbol: artist ? NoCover.person : NoCover.music)
            } else {
                MusicTVNoCover(side: MusicTVSpec.tile, symbol: artist ? NoCover.person : NoCover.music)
            }
        }
    }
}
