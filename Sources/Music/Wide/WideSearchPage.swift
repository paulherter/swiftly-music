import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

/// **Suche on iPad and Mac**: what was searched and asked for last and the genres, from the first letter on the hits; on the
/// same `SearchModel` as the phone's page. The field stands in the top row (`WideTopRow`).
struct WideSearchPage: View {
    let model: SearchModel
    let bottomClearance: CGFloat
    let input: MusicSearchInput
    /// Escape in the empty search: back to where the search was opened.
    let leave: () -> Void

    @State private var loaded = false
    /// Old hits dim only when the new ones take longer than a blink.
    @State private var dimmed = false
    @Environment(\.musicPush) private var push
    @Environment(\.tabStillTimes) private var tabAgain
    @Environment(\.sectionActive) private var sectionActive
    @Environment(\.musicSearchFocusTick) private var focusTick
    private let requests = AppCore.shared.session.requests

    /// The empty search stands as low as Start.
    private static let idleRise: CGFloat = WideMetric.startTop   // token-lint: allow template: first line of the empty search
    private static let chipsRow: CGFloat = 56.5    // token-lint: allow template: chips to the hits
    private static let chipsRise: CGFloat = 4   // token-lint: allow template: chips under the search row
    private static let nothing: CGFloat = 0.38     // token-lint: allow template: the notice's middle in the page
    private static let blockGap: CGFloat = 34      // token-lint: allow template: chips to the next heading

    var body: some View {
        let view = model.view
        GeometryReader { box in
            let width = max(box.size.width - 2 * WideMetric.pageMargin, 0)
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    // Without a network the hits come from the files: one quiet line says so.
                    if let note = view.note {
                        Text(verbatim: note)
                            .growing(Theme.captionDefaultStep)
                            .foregroundStyle(Theme.fontQuiet)
                            .padding(.horizontal, WideMetric.pageMargin)
                            .padding(.bottom, SwiftlyTokens.Spacing.md)
                    }
                    // The server was gone when the search opened: why the genres are missing, and the way to ask again.
                    if isIdle(view), input.text.isEmpty { WideOutage(text: view.outage) { Task { await model.start() } } }
                    if showsChips(view) { chips(view) }
                    content(view, width: width, height: box.size.height)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.top, isIdle(view) ? Self.idleRise : showsChips(view) ? Self.chipsRise : 0)
                .padding(.bottom, bottomClearance)
            }
            // Scrolling closes the keyboard; the word stays.
            .scrollDismissesKeyboard(.immediately)
            .toTop(anotherTime: tabAgain, active: sectionActive)
            .wideGroundScroll()
            .modifier(WideTopFade())
            #if DEBUG
            // Proof run (`-MusicProofScroll end`): the page stands at its end.
            .defaultScrollAnchor(UserDefaults.standard.string(forKey: "MusicProofScroll") == "end" ? .bottom : nil)
            #endif
        }
        .pageNotice(view.notice) { model.dismissNotice() }
        .followsServerReturn(search: model)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .wideGround(.glow(of: tints(view.screen)))
        // Escape empties the field, once more it leads back.
        .background { if sectionActive { Color.clear.swiftlyEscapeLayer(escape) } }
        .onChange(of: input.text) { _, new in model.setText(new) }
        .onChange(of: focusTick, initial: true) { _, tick in if tick > 0 { input.focused = true } }
        .onChange(of: sectionActive) { _, shown in if !shown { input.focused = false } }
        .task(id: isSearching(view)) {
            guard isSearching(view) else { dimmed = false; return }
            try? await Task.sleep(for: .milliseconds(200))   // token-lint: allow dim delay, as the phone's page
            if !Task.isCancelled { dimmed = true }
        }
        // Only while this place is shown: the loop picks up from the core's version when the place comes back.
        .task(id: sectionActive) { if sectionActive { await model.observe() } }
        .followsRequests(sectionActive && view.screen.showsOutside)
        .task {
            guard !loaded else { return }
            loaded = true
            await model.start()
            #if DEBUG
            // Proof run (`-MusicProofSearch <term>`): the term in the field once the genres stand.
            if let term = UserDefaults.standard.string(forKey: "MusicProofSearch") {
                try? await Task.sleep(for: .seconds(2))
                input.text = term
            }
            #endif
        }
    }

    private func escape() {
        if input.text.isEmpty { leave() } else { input.text = "" }
    }

    // MARK: What stands

    private func isIdle(_ view: SearchView) -> Bool {
        if case .idle = view.screen { true } else { false }
    }

    private func isSearching(_ view: SearchView) -> Bool {
        if case .searching = view.screen { true } else { false }
    }

    /// Chips belong to a search, not to its answer: they stand from the first letter. With nothing found there is nothing to
    /// filter; a chosen one stays as the way back to the other hits.
    private func showsChips(_ view: SearchView) -> Bool {
        if case .noResults = view.screen, view.selected == nil { return false }
        return !view.chips.isEmpty && (!isIdle(view) || !input.text.isEmpty)
    }

    /// The found hits, or the last ones while the next search runs.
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

    private func tints(_ screen: SearchScreen) -> [String] {
        guard let hits = Self.hits(screen) else { return WideStartPage.glow }
        return ([hits.top?.row.tintKey] + hits.albums.prefix(4).map(\.tintKey)).compactMap { $0 }   // token-lint: allow count
    }

    private func chips(_ view: SearchView) -> some View {
        HStack(spacing: SwiftlyTokens.Spacing.sm) {
            ForEach(Array(view.chips.enumerated()), id: \.offset) { _, chip in
                SwiftlyChip(chip.label, selected: chip.selected) { SwiftlyHaptics.select(); model.toggle(chip.kind) }
                    .accessibilityIdentifier(chip.label)
            }
        }
        .musicParts()
        .frame(height: Self.chipsRow, alignment: .top)
        .padding(.horizontal, WideMetric.pageMargin)
    }

    @ViewBuilder private func content(_ view: SearchView, width: CGFloat, height: CGFloat) -> some View {
        switch view.screen {
        case .idle(let recentsTitle, let clearLabel, let recents, let genresTitle, let genres, let genresLoading):
            if input.text.isEmpty {
                idle(recentsTitle, clearLabel, recents, genresTitle, genres, genresLoading, width: width)
            } else { waiting }   // the first letters are on their way to the core
        // One branch for the old hits and the new ones: nothing blinks while a term is typed.
        case .searching, .results:
            if let hits = Self.hits(view.screen) {
                let old = isSearching(view) && dimmed
                WideHits(hits: hits, chips: view.chips, model: model, width: width, open: open, openOutside: openOutside)
                    .opacity(old ? 0.5 : 1)   // token-lint: allow old hits while the new ones load
                    .animation(SwiftlyMotion.animation(.quick, reduceMotion: Theme.motionReduced), value: old)
            } else { waiting }
        case .noResults(_, let title):
            WideNothing(title: title).frame(maxWidth: .infinity).padding(.top, max(height * Self.nothing - WideNothing.half, 0))
        case .failed(_, let message, let retry):
            WideFailed(title: String(localized: "Server ist abgetaucht"), line: message, retry: retry, action: model.retry)
        case .offline(_, let title, let retry):
            WideFailed(title: OfflineWords.title(title), retry: retry, action: model.retry)
        }
    }

    private var waiting: some View { WideSongsPlaceholder(count: 5).padding(.horizontal, WideMetric.pageMargin) }   // token-lint: allow count

    // MARK: Nothing typed

    @ViewBuilder
    private func idle(_ recentsTitle: String, _ clearLabel: String, _ recents: [String], _ genresTitle: String, _ genres: [GenreTile], _ genresLoading: Bool,
                      width: CGFloat) -> some View {
        if !recents.isEmpty {
            VStack(alignment: .leading, spacing: SwiftlyTokens.Spacing.sm) {
                HStack {
                    MusicRailHeader(title: recentsTitle)
                    Spacer(minLength: SwiftlyTokens.Spacing.sm)
                    Button { model.clearRecents() } label: {
                        Text(verbatim: clearLabel)
                            .growing(Theme.captionDefaultStep)
                            .foregroundStyle(Theme.fontQuiet)
                            .frame(minHeight: SwiftlyRailTheme.linkRowHeight)
                            .contentShape(Rectangle().inset(by: -SwiftlyTokens.Spacing.sm))
                    }
                    .buttonStyle(SwiftlyWashPressStyle(.dim))
                }
                WideFlow(spacing: SwiftlyTokens.Spacing.sm) {
                    ForEach(recents, id: \.self) { term in
                        WideRecentChip(term: term, forget: { model.removeRecent(term) }) {
                            input.text = term
                            input.focused = false
                            model.tapRecent(term)
                        }
                    }
                }
            }
            .padding(.horizontal, WideMetric.pageMargin)
            .padding(.bottom, Self.blockGap)
            .animation(Motion.noticeMove, value: recents.count)
        }
        asked
        if !genres.isEmpty {
            MusicRailHeader(title: genresTitle)
                .padding(.horizontal, WideMetric.pageMargin)
                .padding(.bottom, SwiftlyTokens.Spacing.md)
            WideGrid(items: genres, id: \.name, width: width, least: WideGenreTile.least, rowGap: WideMetric.tileGap) { genre, _ in
                WideGenreTile(name: genre.name, images: genre.images, tintKey: genre.tintKey)
            }
        } else if genresLoading, recents.isEmpty {
            WideGrid(items: Array(0 ..< 8), id: \.self, width: width, least: WideGenreTile.least, rowGap: WideMetric.tileGap) { _, _ in   // token-lint: allow count
                SwiftlySkeleton(corner: SwiftlyCorner.card, fill: Theme.groupsArea).frame(height: WideGenreTile.height)
            }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(Text("Lädt"))
        }
    }

    /// "Zuletzt angefragt", only with an Engine that takes requests and once something was asked for.
    @ViewBuilder private var asked: some View {
        if requests.isOn, case .loaded(let mine, let waiting) = requests.part.lists, !mine.isEmpty || !waiting.isEmpty {
            WideRail(title: String(localized: "Zuletzt angefragt"), all: { push(.fetching) }) {
                ForEach(mine.prefix(12), id: \.id) { row in   // token-lint: allow count, as the phone's page
                    OutsideTile(key: row.key, kind: row.kind, title: row.title, line: row.line, imageUrl: row.imageUrl, side: WideMetric.tile,
                                status: row.status, zoomRow: "asked") {
                        push(HolenRoute.route(for: row.key) ?? .fetching)
                    }
                }
            }
        }
    }

    // MARK: Ways

    private func open(_ row: EntityRow) {
        input.focused = false
        model.submit()
        if row.kind == .song {
            model.playSong(id: row.id)
            AppCore.shared.session.recentChanged()
        } else { row.open(push: push) }
    }

    private func openOutside(_ item: OutsideItem) {
        input.focused = false
        model.submit()
        // A song has no page of its own: its plus asks for it.
        if let page = HolenRoute.route(for: item.key) { push(page) }
        else if requests.item(item.key)?.canRequest ?? true { SwiftlyHaptics.tap(.light); requests.request(item.key) }
    }
}

/// Everything found: the best hit beside the songs, then a rail for each other kind.
private struct WideHits: View {
    let hits: ResultsView
    let chips: [SearchChip]
    let model: SearchModel
    let width: CGFloat
    let open: (EntityRow) -> Void
    let openOutside: (OutsideItem) -> Void
    @Environment(\.musicPush) private var push
    private let requests = AppCore.shared.session.requests

    private static let columnGap: CGFloat = 40        // token-lint: allow template: songs 380 from the best hit's left edge
    private static let songs = 4                      // token-lint: allow template: songs beside the best hit
    private static let songsLeast: CGFloat = 340      // token-lint: allow narrowest list beside the best hit
    /// Under the songs stand rails with their own gap.
    private static let blockGap = StartMetric.gapBetweenRails

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Group {
                if hits.top != nil, !hits.songs.isEmpty, width >= WideTopHit.width + Self.columnGap + Self.songsLeast {
                    HStack(alignment: .top, spacing: Self.columnGap) { best; songList(Array(hits.songs.prefix(Self.songs))) }
                        .padding(.bottom, Self.blockGap)
                } else {
                    if hits.top != nil { best.padding(.bottom, Self.blockGap) }
                    if !hits.songs.isEmpty { songList(hits.songs).padding(.bottom, Self.blockGap) }
                }
            }
            .padding(.horizontal, WideMetric.pageMargin)
            rail(.albums, hits.albums)
            rail(.artists, hits.artists)
            rail(.playlists, hits.playlists)
            // What the library lacks, only with an Engine that takes requests.
            if requests.isOn {
                outside(hits.outsideTitle, hits.outside.filter { $0.kind != .artist })
                outside(String(localized: "Künstler, die noch fehlen"), hits.outside.filter { $0.kind == .artist })
            }
            // The chosen chip has no hits, the other kinds do.
            if bare { WideNothing(title: String(localized: "Nichts gefunden")).frame(maxWidth: .infinity).padding(.top, SwiftlyTokens.Spacing.xl) }
        }
    }

    private var bare: Bool {
        hits.top == nil && hits.songs.isEmpty && hits.albums.isEmpty && hits.artists.isEmpty && hits.playlists.isEmpty
            && (!requests.isOn || hits.outside.isEmpty)
    }

    private func label(_ kind: SearchKind) -> String { chips.first { $0.kind == kind }?.label ?? "" }

    @ViewBuilder private var best: some View {
        if let top = hits.top {
            VStack(alignment: .leading, spacing: StartMetric.titleToTiles) {
                MusicRailHeader(title: top.title).frame(minHeight: SwiftlyRailTheme.linkRowHeight)
                WideTopHit(row: top.row, open: { open(top.row) }, play: play(top.row))
            }
        }
    }

    /// An artist has nothing to start without the page.
    private func play(_ row: EntityRow) -> (() -> Void)? {
        if row.kind == .song { return { open(row) } }
        guard let route = row.route, WidePlay.plays(route) else { return nil }
        return { model.submit(); WidePlay.start(route, push: push) }
    }

    private func songList(_ rows: [EntityRow]) -> some View {
        VStack(alignment: .leading, spacing: StartMetric.titleToTiles) {
            MusicRailHeader(title: label(.songs)).frame(minHeight: SwiftlyRailTheme.linkRowHeight)
            LazyVStack(spacing: 0) {
                ForEach(rows, id: \.key) { row in
                    StableRow(row: row, extra: AnyHashable(AppCore.shared.session.online)) { row in
                        WideSongRow(song: WideSong(row), actions: actions(row)) { open(row) }
                    }
                    .equatable()
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder private func rail(_ kind: SearchKind, _ rows: [EntityRow]) -> some View {
        if !rows.isEmpty {
            WideRail(title: label(kind)) {
                ForEach(rows, id: \.key) { row in
                    WideEntityTile(row: row, side: WideMetric.tile, place: "hit")
                        // Opening a hit remembers the word.
                        .simultaneousGesture(TapGesture().onEnded { model.submit() })
                }
            }
        }
    }

    @ViewBuilder private func outside(_ title: String, _ items: [OutsideItem]) -> some View {
        if !items.isEmpty {
            WideRail(title: title) {
                ForEach(items, id: \.key) { item in
                    OutsideTile(key: item.key, kind: item.kind, title: item.title, line: item.line, imageUrl: item.imageUrl, side: WideMetric.tile) { openOutside(item) }
                }
            }
        }
    }

    private func actions(_ row: EntityRow) -> SongActions {
        SongActions(
            next: { model.songPlayNext(id: row.id) },
            queue: { model.songAddToQueue(id: row.id) },
            mix: { model.songMix(id: row.id) },
            playlist: { AppCore.shared.session.playlistEditModel().openAdd(.songs(ids: [row.id])) },
            heart: (row.favourite, { model.toggleFavourite(id: row.id) }),
            album: row.albumId.map { id in { push(.album(id: id)) } },
            artist: row.artistId.map { id in { push(.artist(id: id)) } },
            download: DownloadAction(state: row.downloaded ? .loaded : row.download,
                                     load: { model.downloadSong(id: row.id) }, remove: { model.removeSongDownload(id: row.id) }),
            artists: row.artists,
            openArtist: { push(.artist(id: $0)) },
            song: .init(title: row.title, line: row.line, images: row.images, tintKey: row.tintKey))
    }
}

/// **The best hit as a card**: picture, name, what it is, and the white play button where it can be started at once.
private struct WideTopHit: View {
    let row: EntityRow
    let open: () -> Void
    let play: (() -> Void)?

    static let width: CGFloat = 340              // token-lint: allow template: best hit
    private static let height: CGFloat = 224     // token-lint: allow template: best hit
    private static let picture: CGFloat = 110    // token-lint: allow template: best hit
    private static let name: CGFloat = 24        // token-lint: allow template: best hit
    private static let glyph: CGFloat = 18       // token-lint: allow template: play mark

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: SwiftlyCorner.tileWide, style: .continuous)
        Button(action: open) {
            VStack(alignment: .leading, spacing: SwiftlyTokens.Spacing.xs) {
                EntityArt(row: row, side: Self.picture)
                    .musicZoomSource(row.route, row: "top", corner: row.kind == .artist ? Self.picture / 2 : Theme.cornerSmall, images: row.images, tintKey: row.tintKey)
                Spacer(minLength: 0)
                VStack(alignment: .leading, spacing: SwiftlyTokens.Spacing.xs) {
                    Text(verbatim: row.title).growing(Self.name, .bold).foregroundStyle(Theme.font)
                    Text(verbatim: line).growing(Theme.captionDefaultStep).foregroundStyle(Theme.fontQuiet)
                }
                // Both lines end before the play button.
                .padding(.trailing, play == nil ? 0 : SwiftlyTokens.Size.controlHeight + SwiftlyTokens.Spacing.md)
            }
            .lineLimit(1)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(SwiftlyTokens.Spacing.page)
            .frame(maxWidth: Self.width)
            .frame(height: Self.height)
            .background(Theme.area, in: shape)
            .contentShape(shape)
        }
        .buttonStyle(Theme.PressButton())
        .musicPointer()
        .swiftlyFixedHeightType()
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: [row.title, line].joined(separator: ", ")))
        .accessibilityAddTraits(.isButton)
        .accessibilityAction(.default, open)
        .overlay(alignment: .bottomTrailing) {
            if let play {
                Button(action: play) {
                    Image(icon: "play.fill", size: Self.glyph)
                        .font(.app(size: Self.glyph))
                        .foregroundStyle(SwiftlyTokens.Colors.surfaceBase.color)
                        .frame(width: SwiftlyTokens.Size.controlHeight, height: SwiftlyTokens.Size.controlHeight)
                        .background(SwiftlyTokens.Colors.baseWhite.color, in: Circle())
                        .contentShape(Circle())
                }
                .buttonStyle(Theme.PressButton())
                .padding(SwiftlyTokens.Spacing.page)
                .accessibilityLabel(Text("Abspielen"))
            }
        }
        .collectionMenu(row.route, shape: .small, place: "top", download: row.downloaded ? .loaded : row.download, favourite: row.favourite, artistID: row.artistId)
    }

    /// The card says what it is; an artist's own line only counts the albums.
    private var line: String {
        switch row.kind {
        case .artist: String(localized: "Künstler")
        case .album: [String(localized: "Album"), row.line].compactMap { $0 }.joined(separator: " · ")
        case .playlist, .song: row.line ?? ""
        }
    }
}

/// A word searched before; the right click or a long press forgets it.
private struct WideRecentChip: View {
    let term: String
    let forget: () -> Void
    let search: () -> Void

    private static let height: CGFloat = 40   // token-lint: allow template: chip of a searched word
    private static let clock: CGFloat = 17    // token-lint: allow template: chip of a searched word
    private static let cross: CGFloat = 13    // token-lint: allow template: chip of a searched word

    var body: some View {
        HStack(spacing: 0) {
            Button(action: search) {
                HStack(spacing: SwiftlyTokens.Spacing.sm) {
                    Image(icon: "clock.arrow.circlepath", size: Self.clock).font(.app(size: Self.clock)).foregroundStyle(Theme.fontQuiet)
                    Text(verbatim: term).growing(Theme.bodyStep).foregroundStyle(Theme.font).lineLimit(1)
                }
                .padding(.leading, SwiftlyTokens.Spacing.md)
                .frame(height: Self.height)
                .contentShape(Rectangle())
            }
            .buttonStyle(SwiftlyWashPressStyle(.dim))
            Button(action: forget) {
                Image(icon: "xmark", size: Self.cross)
                    .font(.app(size: Self.cross))
                    .foregroundStyle(Theme.fontVeryQuiet)
                    .frame(width: Self.height, height: Self.height)
                    .contentShape(Rectangle())
            }
            .buttonStyle(SwiftlyWashPressStyle(.dim))
            .accessibilityLabel(Text(verbatim: term + ", " + String(localized: "Entfernen")))
        }
        .background(Theme.area, in: Capsule())
        .swiftlyFixedHeightType()
    }
}

/// Nothing found: the glyph on its disc and the one line.
private struct WideNothing: View {
    let title: String
    private static let glyph: CGFloat = 28   // token-lint: allow status glyph, as PageMessage
    /// Half its height, so the page can put its middle somewhere.
    static let half = SwiftlyTokens.Size.stateDisc / 2 + SwiftlyTokens.Spacing.xl

    var body: some View {
        VStack(spacing: SwiftlyTokens.Spacing.lg) {
            Image(icon: "magnifyingglass", size: Self.glyph)
                .font(.app(size: Self.glyph))
                .foregroundStyle(Theme.font)
                .frame(width: SwiftlyTokens.Size.stateDisc, height: SwiftlyTokens.Size.stateDisc)
                .background(Theme.area, in: Circle())
                .accessibilityHidden(true)
            Text(verbatim: title)
                .growing(SwiftlyTokens.TypeScale.headingState.size, .semibold)
                .foregroundStyle(Theme.font)
        }
    }
}

/// Chips one after another, broken into lines.
private struct WideFlow: Layout {
    let spacing: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let places = places(in: proposal.width ?? .infinity, subviews)
        return CGSize(width: proposal.width ?? places.map(\.maxX).max() ?? 0, height: places.map(\.maxY).max() ?? 0)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for (view, place) in zip(subviews, places(in: bounds.width, subviews)) {
            view.place(at: CGPoint(x: bounds.minX + place.minX, y: bounds.minY + place.minY), proposal: ProposedViewSize(place.size))
        }
    }

    private func places(in width: CGFloat, _ subviews: Subviews) -> [CGRect] {
        var at = CGPoint.zero, line: CGFloat = 0
        return subviews.map { view in
            let own = view.sizeThatFits(.unspecified)
            let size = CGSize(width: min(own.width, width), height: own.height)
            if at.x > 0, at.x + size.width > width { at = CGPoint(x: 0, y: at.y + line + spacing); line = 0 }
            defer { at.x += size.width + spacing; line = max(line, size.height) }
            return CGRect(origin: at, size: size)
        }
    }
}
