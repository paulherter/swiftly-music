import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// The name of a list page and the quiet line under it, at the top left.
struct MusicTVPageHead: View {
    let title: String
    let facts: String?

    var body: some View {
        ZStack(alignment: .topLeading) {
            Text(verbatim: title)
                .font(MusicTVType.pageTitle)
                .foregroundStyle(Theme.font)
                .lineLimit(1)
                .accessibilityAddTraits(.isHeader)
                .padding(.top, MusicTVSpec.headTop)
            Text(verbatim: facts ?? "")
                .font(MusicTVType.meta)
                .foregroundStyle(Theme.fontQuiet)
                .lineLimit(1)
                .padding(.top, MusicTVSpec.headMetaTop)
        }
        .frame(width: MusicTVSpec.headWidth, alignment: .leading)
        .padding(.leading, Theme.edgePage)
    }
}

/// **A genre on Apple TV**: its name, "Genre-Mix", and its albums from edge to edge.
struct MusicTVGenre: View {
    let genre: String
    let session: MusicSession
    let playing: PlayerNowPlaying
    let door: MusicTVDoor
    @State private var model: GenreModel?

    enum Place: Hashable { case mix, album(String) }
    @FocusState private var focus: Place?
    @State private var last: Place?
    /// Pressed before the albums were there: it plays as soon as they are.
    @State private var playsWhenLoaded = false

    var body: some View {
        let screen = model?.view.screen ?? .loading
        let head = Self.head(screen)
        ZStack(alignment: .topLeading) {
            MusicTVPageGround(look: .glow(MusicTVTone.glow(head?.tintKey)))
            switch screen {
            case .loading:
                MusicTVGridPlaceholder(top: MusicTVSpec.gridTop).transition(.opacity)
            case .loaded(_, let albums, let end):
                MusicTVGrid(entries: albums.map { MusicTVEntry($0) }, end: end, top: MusicTVSpec.gridTop, focus: $focus, mark: Place.album,
                            more: { model?.loadMore() }, retry: { model?.retryMore() })
                    .transition(.opacity)
            case .empty(_, let title):
                MusicTVStatus(mode: .empty, symbol: "waveform", title: title, button: String(localized: "Neu laden")) { model?.load() }
            case .error(let words, let retry):
                MusicTVStatus(mode: .error, symbol: "wifi.exclamationmark", title: String(localized: "Server ist abgetaucht"), text: words, button: retry) { model?.retry() }
            }
            MusicTVPageHead(title: head?.name ?? genre, facts: model?.view.outage ?? head?.facts)
            if Self.plays(screen) {
                // It stands from the first frame, so the focus is there before the albums come.
                Button { playMix() } label: {
                    Label { Text(verbatim: head?.mixLabel ?? String(localized: "Genre-Mix")) } icon: { Image(icon: "play.fill") }
                }
                .buttonStyle(.secondary(stretches: false, loading: playsWhenLoaded))
                .focused($focus, equals: .mix)
                .frame(maxWidth: .infinity, alignment: .leading)
                .focusSection()
                .padding(.leading, Theme.edgePage)
                .padding(.top, MusicTVSpec.headButtonTop)
            }
            MusicTVCornerPill(playing: playing, door: door)
        }
        .musicTVPage()
        .animation(Theme.motion(SwiftlyMotion.standard), value: head == nil)
        .onChange(of: Self.waits(screen)) { _, waits in
            guard !waits, playsWhenLoaded else { return }
            playsWhenLoaded = false
            playMix()
        }
        .defaultFocus($focus, last ?? .mix, priority: .userInitiated)
        .onChange(of: focus) { _, now in if let now { last = now } }
        .tvFocusGuard("genre", key: Self.plays(screen))
        .musicTVNotice(model?.view.notice) { model?.dismissNotice() }
        .musicTVRefocus(failed: Self.failed(screen), free: { focus == nil }) { focus = .mix }
        .followsServerReturn(outage: model?.view.outage, loaded: head != nil, failed: Self.failed(screen)) { model?.retry() }
        .task {
            if model == nil {
                let made = session.genreModel(genre: genre)
                model = made
                await made.start()
            }
            await model?.observe()
        }
    }

    private func playMix() {
        guard case .loaded = model?.view.screen else { playsWhenLoaded = Self.waits(model?.view.screen ?? .loading); return }
        model?.playMix()
        session.recentChanged()
    }

    private static func waits(_ screen: GenreScreen) -> Bool {
        if case .loading = screen { true } else { false }
    }

    private static func head(_ screen: GenreScreen) -> GenreHead? {
        switch screen {
        case .loaded(let head, _, _), .empty(let head, _): head
        case .loading, .error: nil
        }
    }

    private static func failed(_ screen: GenreScreen) -> Bool {
        if case .error = screen { true } else { false }
    }

    private static func plays(_ screen: GenreScreen) -> Bool {
        switch screen {
        case .loading, .loaded: true
        case .empty, .error: false
        }
    }
}

// MARK: - "Alle"

/// **The longer list behind a row** ("Alle" at the end of a rail, an artist's albums): its name and one grid.
struct MusicTVRailAll: View {
    /// Makes the model once, when the page comes.
    let make: @MainActor () -> RailListModel
    let playing: PlayerNowPlaying
    let door: MusicTVDoor
    @State private var model: RailListModel?

    @FocusState private var focus: String?
    @State private var last: String?

    var body: some View {
        let view = model?.view
        let screen = view?.screen ?? .loading
        ZStack(alignment: .topLeading) {
            MusicTVPageGround(look: .glow(MusicTVTone.glow(Self.tint(screen))))
            switch screen {
            case .loading:
                // Something has to hold the focus, or Menu has nothing to close the page from.
                MusicTVGridPlaceholder(top: MusicTVSpec.plainGridTop).focusable().transition(.opacity)
            case .loaded(let tiles, let end):
                list(tiles, end).transition(.opacity)
            case .empty(let title):
                MusicTVStatus(mode: .empty, symbol: "waveform", title: title, button: String(localized: "Neu laden")) { model?.load() }
            case .offline(let title, let retry):
                MusicTVStatus(mode: .offline, symbol: OfflineWords.symbol, title: OfflineWords.title(title), button: retry) { model?.retry() }
            case .failed(let words, let retry):
                MusicTVStatus(mode: .error, symbol: "wifi.exclamationmark", title: String(localized: "Server ist abgetaucht"), text: words, button: retry) { model?.retry() }
            }
            MusicTVPageHead(title: view?.title ?? "", facts: Self.facts(screen))
            MusicTVCornerPill(playing: playing, door: door)
        }
        .musicTVPage()
        .animation(Theme.motion(SwiftlyMotion.standard), value: Self.loads(screen))
        .onChange(of: focus) { _, now in if let now { last = now } }
        .tvFocusGuard("list", key: Self.loads(screen))
        .followsServerReturn(outage: nil, loaded: Self.first(screen) != nil, failed: Self.failed(screen)) { model?.retry() }
        // Nothing here can hold the focus while it loads: the first tile takes it, unless the pill was chosen meanwhile.
        .task(id: Self.loads(screen)) {
            guard last == nil, let first = Self.first(screen) else { return }
            await swiftlyTakeFocus(free: { focus == nil && last == nil }) { focus = first }
        }
        .task {
            if model == nil {
                let made = make()
                model = made
                await made.start()
            }
            await model?.observe()
        }
    }

    private static func failed(_ screen: RailListScreen) -> Bool {
        switch screen {
        case .offline, .failed: true
        default: false
        }
    }

    @ViewBuilder private func list(_ tiles: [Tile], _ end: ListEnd) -> some View {
        if Self.genres(tiles) {
            let last = Set(tiles.suffix(30).map { MusicTVGenreItem($0).id })
            ScrollView(.vertical) {
                MusicTVGenres(genres: tiles.map { MusicTVGenreItem($0) }, width: MusicTVSpec.contentWidth, focus: $focus, mark: { $0 },
                              seen: { if end.wantsMore, last.contains($0.id) { model?.loadMore() } })
                    .padding(.horizontal, Theme.edgePage)
                    .padding(.top, SwiftlyTokens.TV.Spacing.tileGap)
                MusicListEnd(end: end, retry: { model?.retryMore() }, more: { model?.loadMore() }, look: MusicPartsA.statusLook)
                    .padding(.bottom, SwiftlyTokens.TV.Spacing.headerTop)
            }
            .scrollIndicators(.hidden)
            .mask { MusicTVTopFade(height: SwiftlyTokens.TV.Spacing.tileGap) }
            .padding(.top, MusicTVSpec.plainGridTop - SwiftlyTokens.TV.Spacing.tileGap)
        } else {
            MusicTVGrid(entries: tiles.map { MusicTVEntry($0) }, end: end, top: MusicTVSpec.plainGridTop, focus: $focus, mark: { $0 },
                        more: { model?.loadMore() }, retry: { model?.retryMore() })
        }
    }

    private static func genres(_ tiles: [Tile]) -> Bool {
        !tiles.isEmpty && tiles.allSatisfy { if case .genre = $0.target { true } else { false } }
    }

    private static func first(_ screen: RailListScreen) -> String? {
        guard case .loaded(let tiles, _) = screen, let tile = tiles.first else { return nil }
        return genres(tiles) ? MusicTVGenreItem(tile).id : MusicTVEntry(tile).id
    }

    /// How many there are, once all of them are here; the core counts only what it has loaded.
    private static func facts(_ screen: RailListScreen) -> String? {
        guard case .loaded(let tiles, .complete) = screen, !tiles.isEmpty else { return nil }
        let albums = tiles.allSatisfy { if case .collection(let collection) = $0.target { collection.kind == .album } else { false } }
        return albums ? String(localized: "\(tiles.count) Alben") : nil
    }

    private static func tint(_ screen: RailListScreen) -> String? {
        guard case .loaded(let tiles, _) = screen else { return nil }
        return tiles.lazy.compactMap(\.tintKey).first
    }

    private static func loads(_ screen: RailListScreen) -> Bool { if case .loading = screen { true } else { false } }
}
