import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

/// **An album on iPad and Mac**: the shared frame (`WideDetailPage`) with the album's songs and "Mehr von" under them. The same
/// `AlbumModel`, actions and menus as the phone's `AlbumScreen`.
struct WideAlbumPage: View {
    let albumId: String
    let bottomClearance: CGFloat

    @State private var model: AlbumModel?
    @State private var builtFor: String?
    /// Where the line of artists stands: the menu opens under it.
    @State private var artistLine = SleeveLinePlace()
    @Environment(\.musicPush) private var push

    init(albumId: String, bottomClearance: CGFloat) {
        self.albumId = albumId
        self.bottomClearance = bottomClearance
        let ready = WideAhead.shared.model(.album(id: albumId), as: AlbumModel.self)
        _model = State(initialValue: ready)
        _builtFor = State(initialValue: ready == nil ? nil : albumId)
    }

    private var route: MusicRoute { .album(id: albumId) }

    var body: some View {
        #if DEBUG
        let view = WorstCase.album(model?.view)
        #else
        let view = model?.view
        #endif
        let head = view.flatMap(Self.head(of:))
        WideHold(waits: Self.waits(view)) { loads in page(loads ? nil : view) }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
            .wideGround(nil)
            .animation(Theme.reveal, value: Self.failed(view))
            .pageNotice(view?.notice) { model?.dismissNotice() }
            .followsServerReturn(outage: view?.outage, loaded: head != nil, failed: Self.failed(view)) { model?.retry() }
            .onChange(of: head?.tintKey, initial: true) {
                if let head { PageTintMemory.shared.remember(route, images: head.cover, tintKey: head.tintKey) }
            }
            #if DEBUG
            .onChange(of: head != nil) { _, loaded in
                // Proof run: play once the tracks are there (`-MusicProofPlay all|shuffle`).
                guard loaded, let model, let how = MusicProof.play else { return }
                if how == "shuffle" { model.shuffle() } else { model.playAll() }
                played()
            }
            #endif
            .task(id: albumId) {
                // Rebuild only for another album; on reappear the model keeps its page and only observing restarts.
                if model == nil || builtFor != albumId {
                    let made = AppCore.shared.session.albumModel(albumId: albumId)
                    model = made
                    builtFor = albumId
                    await made.start()
                }
                await model?.observe()
            }
    }

    private static func head(of view: AlbumView) -> AlbumHead? {
        switch view.screen {
        case .loaded(let head, _), .empty(let head, _): head
        default: nil
        }
    }

    private static func waits(_ view: AlbumView?) -> Bool {
        switch view?.screen {
        case nil, .loading: true
        default: false
        }
    }

    private static func failed(_ view: AlbumView?) -> Bool {
        if case .error = view?.screen { true } else { false }
    }

    // MARK: The page

    @ViewBuilder private func page(_ view: AlbumView?) -> some View {
        if case .error(let message, let retryLabel) = view?.screen {
            WideFailed(title: String(localized: "Album nicht geladen"), line: message, retry: retryLabel) { model?.retry() }
                .musicPushedChrome()
                .transition(.opacity)
        } else {
            content(view).transition(.opacity)
        }
    }

    private func content(_ view: AlbumView?) -> some View {
        let head = view.flatMap(Self.head(of:))
        return WideDetailPage(head: WideDetailHead(text: words(head), hero: hero(head), line: artistLine), bottomClearance: bottomClearance,
                              rows: Self.ids(view)) {
            if let view, case .loaded(let head, let rows) = view.screen {
                WideDetailActions(actions: buttons(view.playLabel, head, rows), fields: head.favouriteKnown ? 4 : 3, menu: menu(head))
            } else if head == nil { PageActionsPlaceholder().wideShapes() }
        } content: { width in
            WideOutage(text: view?.outage, margin: 0) { model?.retry() }
            ZStack(alignment: .top) {
                switch view?.screen {
                case .loaded(let head, let rows): songs(head, rows, width: width).transition(.opacity)
                case .empty(_, let title): WideStatus(symbol: "music.note.list", title: title, share: WideStatus.list).transition(.opacity)
                default: WideTrackShapes().wideShapes().transition(.opacity)
                }
            }
            .animation(Theme.reveal, value: head == nil)
        }
    }

    private static func ids(_ view: AlbumView?) -> [String] {
        if case .loaded(_, let rows) = view?.screen { rows.map(\.place) } else { [] }
    }

    /// The album's cover; until it has loaded, the one of the tile that opened it.
    private func hero(_ head: AlbumHead?) -> PageHero {
        if let head { return PageHero(images: head.cover, tintKey: head.tintKey) }
        guard let known = PageTintMemory.shared.look(for: route), let cover = known.cover else { return PageHero(kind: .loading) }
        return PageHero(images: cover, tintKey: known.tintKey)
    }

    private func words(_ head: AlbumHead?) -> SleeveText {
        guard let head else { return SleeveText() }
        // On the Mac every name is a way of its own; a finger gets the line as one button and its menu.
        let names = !WideMetric.desktop ? [] : ArtistPick.reachable(head.artists).map { artist in
            SleeveText.Name(name: artist.name) { if let id = artist.id { openArtist(id) } }
        }
        return SleeveText(title: head.title, line: head.artistLine, names: names, openLine: openArtists(head), facts: head.facts)
    }

    private func buttons(_ playLabel: String, _ head: AlbumHead, _ rows: [TrackRow]) -> PageActions {
        var heart: (on: Bool, toggle: () -> Void)?
        // The core knows the heart only from the server: a page read from the device has none.
        if head.favouriteKnown { heart = (on: head.favourite, toggle: { model?.toggleFavourite(.album) }) }
        let loaded = rows.filter { $0.download == .loaded }.count
        let download = PageActions.Download(state: head.download, loaded: loaded, total: rows.count, stops: true) {
            WideDownload.tapped(head.download, load: { model?.download() }, remove: { model?.removeDownload() })
        }
        return PageActions(playLabel: playLabel, play: { model?.playAll(); played() }, shuffle: { model?.shuffle(); played() },
                           favourite: heart, download: download, more: { openMenu(head) })
    }

    // MARK: The songs

    private func songs(_ head: AlbumHead, _ rows: [TrackRow], width: CGFloat) -> some View {
        let tile = WideMetric.railTile(column: width)
        return VStack(alignment: .leading, spacing: 0) {
            LazyVStack(alignment: .leading, spacing: 0) {
                ForEach(rows, id: \.place) { row in
                    if let disc = row.discTitle { WideDiscHeading(title: disc, first: row.index == rows.first?.index) }
                    StableRow(row: row) { row in
                        WideTrackRow(row: row, actions: actions(row, head: head)) { model?.play(from: Int(row.index)); played() }
                    }
                    .equatable()
                }
            }
            .scrollTargetLayout()
            if let moreBy = head.moreBy {
                WideRail(title: moreBy.title, margin: 0, gap: 0) {
                    ForEach(moreBy.albums, id: \.id) { card in
                        AlbumCardTile(card: card, side: tile, place: "more-by")
                            .modifier(WidePlayable(route: .album(id: card.id), side: tile))
                    }
                }
                .padding(.top, WideMetric.moreTop)
            }
        }
    }

    // MARK: Actions

    private func openArtist(_ id: String) { push(.artist(id: id)) }

    private func openArtists(_ head: AlbumHead) -> (() -> Void)? {
        if !ArtistPick.reachable(head.artists).isEmpty { return { WideMenus.artists(head.artists, at: artistLine.frame) { openArtist($0) } } }
        return head.artistId.map { id in { openArtist(id) } }
    }

    private func menu(_ head: AlbumHead) -> [WideAction] {
        var actions = [
            WideAction(symbol: "forward.end", title: String(localized: "Als Nächstes")) { SwiftlyHaptics.tap(.light); model?.playNext() },
            WideAction(symbol: "music.note.list", title: String(localized: "Ans Ende der Warteschlange")) { SwiftlyHaptics.tap(.light); model?.addToQueue() },
            WideAction(symbol: "plus", title: String(localized: "Zu Playlist hinzufügen"), group: 1) { AppCore.shared.session.playlistEditModel().openAdd(.album(id: albumId)) },
        ]
        for artist in ArtistPick.reachable(head.artists) {
            actions.append(WideAction(symbol: "person", title: String(localized: "Zu \(artist.name)"), group: 2) { if let id = artist.id { openArtist(id) } })
        }
        return actions
    }

    private func openMenu(_ head: AlbumHead) {
        ActionSheetState.shared.open(ActionSheetRequest(
            header: .init(title: head.title, line: head.artistLine, images: head.cover, tintKey: head.tintKey), actions: menu(head).map(\.sheet)))
    }

    private func actions(_ row: TrackRow, head: AlbumHead) -> SongActions {
        let index = Int(row.index)
        let names = row.artists.map(\.name).joined(separator: ", ")
        var heart: (on: Bool, toggle: () -> Void)?
        if head.favouriteKnown { heart = (on: row.favourite, toggle: { model?.toggleFavourite(.track(index: row.index)) }) }
        return SongActions(
            next: { model?.songPlayNext(index) },
            queue: { model?.songAddToQueue(index) },
            mix: { model?.songMix(index) },
            playlist: { AppCore.shared.session.playlistEditModel().openAdd(.songs(ids: [row.id])) },
            heart: heart,
            download: DownloadAction(state: row.download, load: { model?.downloadSong(index) }, remove: { model?.removeSongDownload(index) }),
            artists: row.artists, openArtist: { openArtist($0) },   // no "Zum Album": this is the album
            song: .init(title: row.title, line: names.isEmpty ? head.artistLine : names, images: head.cover, tintKey: head.tintKey))
    }

    /// An album started: the recently-heard rail on Start changes.
    private func played() { AppCore.shared.session.recentChanged() }
}

private extension TrackRow {
    /// Its id for the scroll place, which wants one type on every page.
    var place: String { String(index) }
}

/// "CD 2" over a disc's first song, as quiet as the numbers under it.
struct WideDiscHeading: View {
    let title: String
    let first: Bool

    private static let leading: CGFloat = 18                        // token-lint: allow template: over the numbers
    private static let row: CGFloat = 32                            // token-lint: allow template: heading to its songs

    var body: some View {
        Text(verbatim: title)
            .growing(Theme.listTitleStep)
            .foregroundStyle(Theme.fontQuiet)
            .lineLimit(1)
            .padding(.leading, Self.leading)
            .frame(minHeight: Self.row, alignment: .topLeading)
            .padding(.top, first ? 0 : SwiftlyTokens.Spacing.xl)
            .accessibilityAddTraits(.isHeader)
    }
}

/// **A song beside the cover.** On the Mac the row under the pointer gets a surface and a play glyph instead of its number, a
/// click plays; on the iPad the row swipes as on the phone. "…" and the long press or right click open the same menu.
private struct WideTrackRow: View {
    let row: TrackRow
    let actions: SongActions
    let play: () -> Void
    @State private var hovers = false

    var body: some View {
        Group {
            if WideMetric.desktop {
                Button(action: play) { WideTrackLine(row: row, hovers: hovers) { Color.clear.frame(width: SwiftlyTokens.Size.controlHeight) } }
                    .buttonStyle(Theme.PressButton(.wide))
                    .modifier(WideLinks(on: hovers, ways: actions.wordWays(line: row.extraArtists, album: nil)))
                    .overlay(alignment: .trailing) { SongMore(actions: actions) }
                    .overlay(alignment: .trailing) { WideRowPlus(on: row.favourite, shown: hovers, time: row.duration, actions: actions) }
                    .modifier(WideHover(on: $hovers))
            } else {
                SongSwipeRow(leading: actions.swipeNext, trailing: actions.swipeHeart, endZone: SongMore.wideZone(actions), onTap: play) {
                    WideTrackLine(row: row, hovers: false) { SongMore(actions: actions) }
                }
            }
        }
        .songMenu(actions, grouped: true)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: [row.title, row.extraArtists, row.favourite ? String(localized: "In Lieblingssongs") : nil, row.download.rowWord, row.duration].compactMap { $0 }.joined(separator: ", ")))
        .accessibilityAddTraits(row.playing ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction { play() }
        .songSpokenActions(actions)
        .accessibilityIdentifier("song-row-\(row.index)")
    }
}

struct WideTrackLine<Trailing: View>: View {
    let row: TrackRow
    let hovers: Bool
    @ViewBuilder let trailing: () -> Trailing

    private static var slot: CGFloat { 56 }       // token-lint: allow template: number centred at 28
    private static var titleGap: CGFloat { 4 }    // token-lint: allow template: title at 60
    private static var play: CGFloat { 16 }       // token-lint: allow template: play under the pointer

    var body: some View {
        HStack(spacing: 0) {
            mark.frame(width: Self.slot)
            VStack(alignment: .leading, spacing: 2) {   // token-lint: allow title to line, as AlbumTrackLine
                Text(verbatim: row.title)
                    .growing(Theme.listTitleStep)
                    .foregroundStyle(row.playing ? Theme.accent : Theme.font)
                if let guests = row.extraArtists {
                    Text("mit \(guests)").growing(Theme.captionDefaultStep).foregroundStyle(Theme.fontQuiet).swiftlyWord(.line)
                }
            }
            .lineLimit(1)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.leading, Self.titleGap)
            HStack(spacing: SwiftlyTokens.Spacing.md) {
                RowDownloadMark(state: row.download)
                if WideMetric.desktop { Color.clear.frame(width: WideRowPlus.slot, height: 1) }
                if let duration = row.duration {
                    Text(verbatim: duration)
                        .growing(Theme.captionDefaultStep)
                        .monospacedDigit()
                        .lineLimit(1)
                        .fixedSize()
                        .foregroundStyle(Theme.fontQuiet)
                        .frame(width: WideMetric.desktop ? WideRowPlus.width(duration) : nil, alignment: .trailing)
                }
            }
            .padding(.leading, SwiftlyTokens.Spacing.md)
            .padding(.trailing, SwiftlyTokens.Spacing.sm)
            trailing()
        }
        .frame(minHeight: PageMetric.trackRow)
        .modifier(WideRowSurface(on: hovers))
        .contentShape(Rectangle())
    }

    @ViewBuilder private var mark: some View {
        if row.playing {
            MusicPlayingBars(size: PageMetric.marker).foregroundStyle(Theme.accent)
        } else if hovers {
            Image(icon: "play.fill", size: Self.play).font(.app(size: Self.play)).foregroundStyle(Theme.font)
        } else {
            Text(verbatim: String(row.number))
                .growing(Theme.bodyStep)
                .monospacedDigit()
                .lineLimit(1)
                .minimumScaleFactor(0.7)   // token-lint: allow as AlbumTrackLine
                .foregroundStyle(Theme.fontVeryQuiet)
        }
    }
}
