import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

/// **An artist on iPad and Mac**: the shared frame with the round picture, the best known songs, then the rails and the text
/// about them, on the same `ArtistModel` as the phone's page. A section the core has nothing for is left out.
struct WideArtistPage: View {
    let artistId: String
    let bottomClearance: CGFloat

    @State private var model: ArtistModel?
    @State private var builtFor: String?
    @Environment(\.musicPush) private var push
    @Environment(\.sectionActive) private var sectionActive

    init(artistId: String, bottomClearance: CGFloat) {
        self.artistId = artistId
        self.bottomClearance = bottomClearance
        let ready = WideAhead.shared.model(.artist(id: artistId), as: ArtistModel.self)
        _model = State(initialValue: ready)
        _builtFor = State(initialValue: ready == nil ? nil : artistId)
    }

    private var route: MusicRoute { .artist(id: artistId) }

    var body: some View {
        #if DEBUG
        let view = WorstCase.artist(model?.view)
        #else
        let view = model?.view
        #endif
        let head = Self.head(of: view)
        let missing = Self.missing(of: view)
        WideHold(waits: Self.waits(view)) { loads in page(loads ? nil : view, missing) }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
            .wideGround(nil)
            .animation(Theme.reveal, value: Self.failed(view))
            .pageNotice(view?.notice) { model?.dismissNotice() }
            .followsServerReturn(outage: view?.outage, loaded: head != nil, failed: Self.failed(view)) { model?.retry() }
            .onChange(of: head?.picture, initial: true) {
                if let picture = head?.picture { PageTintMemory.shared.remember(route, images: picture, tintKey: picture.px300) }
            }
            .task(id: artistId) {
                // Rebuild only for another artist; on reappear the model keeps its page and only observing restarts.
                if model == nil || builtFor != artistId {
                    let made = AppCore.shared.session.artistModel(artistId: artistId)
                    model = made
                    builtFor = artistId
                    await made.start()
                }
                await model?.observe()
            }
            .followsRequests(sectionActive && !missing.isEmpty)
            .task(id: missing.map(\.key)) {
                // Also the covers still off screen, so a tile scrolled to finds its picture.
                await withTaskGroup(of: Void.self) { group in
                    for release in missing {
                        if let url = release.imageUrl { group.addTask { await OutsideCover.warm(url, auth: release.imageAuth) } }
                    }
                }
            }
    }

    private static func head(of view: ArtistView?) -> ArtistHead? {
        if case .loaded(let head, _, _, _, _, _, _) = view?.screen { head } else { nil }
    }

    private static func waits(_ view: ArtistView?) -> Bool {
        switch view?.screen {
        case nil, .loading: true
        default: false
        }
    }

    private static func failed(_ view: ArtistView?) -> Bool {
        if case .error = view?.screen { true } else { false }
    }

    /// What the library lacks, only while asking for music is on.
    private static func missing(of view: ArtistView?) -> [MissingRelease] {
        guard AppCore.shared.session.requests.isOn, case .loaded(_, _, _, _, let missing, _, _) = view?.screen else { return [] }
        #if DEBUG
        return HolenProof.patched(missing)
        #else
        return missing
        #endif
    }

    // MARK: The page

    @ViewBuilder private func page(_ view: ArtistView?, _ missing: [MissingRelease]) -> some View {
        if case .error(let message, let retryLabel) = view?.screen {
            WideFailed(title: String(localized: "Künstler nicht geladen"), line: message, retry: retryLabel) { model?.retry() }
                .musicPushedChrome()
                .transition(.opacity)
        } else {
            content(view, missing).transition(.opacity)
        }
    }

    /// The sections in their order: what the scroll place is kept by when the iPad turns.
    private enum Part: String, CaseIterable { case songs, albums, singles, missing, similar, appears, about }

    private func content(_ view: ArtistView?, _ missing: [MissingRelease]) -> some View {
        let head = Self.head(of: view)
        return WideDetailPage(head: WideDetailHead(text: SleeveText(title: head?.name, facts: head?.facts ?? "", titleID: "artist-name", bars: .plain), hero: hero(head), round: true),
                              bottomClearance: bottomClearance, rows: Part.allCases.map(\.rawValue)) {
            if let view, case .loaded(let head, let top, let albums, let singles, _, _, _) = view.screen {
                if !(top.isEmpty && albums.isEmpty && singles.isEmpty) {
                    PageActions(playLabel: view.playLabel, play: { model?.playTop(); played() },
                                shuffle: { model?.shuffle(); played() },
                                favourite: head.favourite.map { on in (on: on, toggle: { model?.toggleArtistHeart() }) })
                }
            } else { PageActionsPlaceholder(fields: 2).wideShapes() }
        } content: { width in
            ZStack(alignment: .top) {
                if let view, let head { sections(view, head, missing, width: width).transition(.opacity) } else {
                    WideSongsPlaceholder(count: 5, numberWidth: WideMetric.numberColumn(count: 0))   // token-lint: allow count
                        .padding(.top, SwiftlyRailTheme.linkRowHeight + SwiftlyTokens.Spacing.sm)
                        .wideShapes()
                        .transition(.opacity)
                }
            }
            .animation(Theme.reveal, value: head == nil)
        }
    }

    /// The artist's one picture, the same as on every tile; without one the quiet field with a person.
    private func hero(_ head: ArtistHead?) -> PageHero {
        guard let head else {
            guard let look = PageTintMemory.shared.look(for: route), let cover = look.cover else { return PageHero(kind: .loading) }
            return PageHero(images: cover, tintKey: look.tintKey, symbol: NoCover.person)
        }
        head.lendImageAuth()
        return PageHero(images: head.picture, tintKey: head.picture?.px300, symbol: NoCover.person)
    }

    // MARK: Sections

    @ViewBuilder
    private func sections(_ view: ArtistView, _ head: ArtistHead, _ missing: [MissingRelease], width: CGFloat) -> some View {
        if case .loaded(_, let topSongs, let albums, let singles, _, let similar, let appearsOn) = view.screen {
            let side = WideMetric.railTile(column: width)
            let about = head.about ?? ""
            VStack(alignment: .leading, spacing: 0) {
                // Without songs the first heading stands with the picture's edge.
                if topSongs.isEmpty, !WideMetric.desktop { Color.clear.frame(height: 0).padding(.bottom, -5) }   // token-lint: allow template: heading beside the picture
                WideOutage(text: view.outage, margin: 0) { model?.retry() }
                if topSongs.isEmpty, albums.isEmpty, singles.isEmpty, appearsOn.isEmpty, similar.isEmpty, missing.isEmpty, about.isEmpty {
                    WideStatus(symbol: "music.note.list", title: String(localized: "Noch keine Musik von diesem Künstler"), share: WideStatus.list)
                }
                if !topSongs.isEmpty { songs(view.topSongsTitle, topSongs, head).id(Part.songs.rawValue) }
                albumRail(.albums, view.albumsTitle, albums, side: side,
                          all: CGFloat(albums.count) * (side + WideMetric.tileGap) > width ? { push(.artistAlbums(id: artistId)) } : nil)
                albumRail(.singles, view.singlesTitle, singles, side: side)
                if !missing.isEmpty {
                    rail(.missing, view.missingTitle) {
                        ForEach(missing, id: \.key) { release in
                            WideMissingTile(release: release, side: side) { if let route = HolenRoute.route(for: release.key) { push(route) } }
                        }
                    }
                }
                if !similar.isEmpty {
                    rail(.similar, view.similarTitle) {
                        ForEach(similar, id: \.key) { row in
                            StableRow(row: row, extra: AnyHashable(side)) { row in
                                MusicTile(images: row.images, tintKey: row.tintKey, title: row.title, side: side, zoom: row.route, zoomRow: "artist-similar",
                                          action: { push(.artist(id: row.id)) }, round: true)
                            }
                            .equatable()
                        }
                    }
                    .accessibilityIdentifier("artist-similar")
                }
                albumRail(.appears, view.appearsTitle, appearsOn, side: side)
                if !about.isEmpty {
                    WideArtistAbout(title: view.aboutTitle, text: about, credit: head.credit, creditUrl: head.creditUrl)
                        .id(Part.about.rawValue)
                }
            }
            .scrollTargetLayout()
        }
    }

    private static let songsGap: CGFloat = 26   // token-lint: allow template: songs to the first rail

    private func songs(_ title: String, _ songs: [SongRow], _ head: ArtistHead) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            MusicRailHeader(title: title, all: songs.count >= 5 ? { push(.artistTop(id: artistId, name: head.name)) } : nil)   // token-lint: allow the list pays off from five rows
                .frame(minHeight: SwiftlyRailTheme.linkRowHeight)
                .padding(.bottom, SwiftlyTokens.Spacing.sm)
            ForEach(songs, id: \.rowKey) { row in
                StableRow(row: row, extra: AnyHashable(AppCore.shared.session.online)) { row in
                    WideSongRow(song: WideSong(row, number: Int(row.index) + 1), numberWidth: WideMetric.numberColumn(count: songs.count),
                                actions: actions(row), identifier: "song-row-\(row.index)") { model?.play(from: Int(row.index)); played() }
                }
                .equatable()
            }
        }
        .padding(.bottom, Self.songsGap)
    }

    /// A rail runs out at the page's edge, not at the list's: its margins lie outside the column.
    private func rail<Tiles: View>(_ part: Part, _ title: String, all: (() -> Void)? = nil, @ViewBuilder tiles: @escaping () -> Tiles) -> some View {
        WideRail(title: title, all: all, tiles: tiles)
            .padding(.horizontal, -WideMetric.pageMargin)
            .id(part.rawValue)
    }

    @ViewBuilder
    private func albumRail(_ part: Part, _ title: String, _ cards: [AlbumCard], side: CGFloat, all: (() -> Void)? = nil) -> some View {
        if !cards.isEmpty {
            rail(part, title, all: all) {
                ForEach(cards, id: \.rowKey) { card in
                    StableRow(row: card, extra: AnyHashable(side)) { card in
                        AlbumCardTile(card: card, side: side, place: title)
                            .modifier(WidePlayable(route: .album(id: card.id), side: side))
                    }
                    .equatable()
                }
            }
        }
    }

    private func actions(_ row: SongRow) -> SongActions {
        let index = Int(row.index)
        return SongActions(
            next: { model?.songPlayNext(index) },
            queue: { model?.songAddToQueue(index) },
            mix: { model?.songMix(index) },
            playlist: { AppCore.shared.session.playlistEditModel().openAdd(.songs(ids: [row.id])) },
            heart: (on: row.favourite, toggle: { model?.toggleSongHeart(index) }),
            album: row.albumId.map { id in { musicPush(push, album: id, images: row.images, tintKey: row.tintKey) } },
            download: DownloadAction(state: row.download, load: { model?.downloadSong(index) }, remove: { model?.removeSongDownload(index) }),
            // This artist's own page is already open: only the others lead somewhere.
            artists: row.artists.filter { $0.id != artistId },
            openArtist: { push(.artist(id: $0)) },
            song: .init(title: row.title, line: row.line, images: row.images, tintKey: row.tintKey))
    }

    private func played() { AppCore.shared.session.recentChanged() }
}

/// One missing release: the shared tile with "Album · 2024" under the title.
private struct WideMissingTile: View {
    let release: MissingRelease
    let side: CGFloat
    let open: () -> Void

    var body: some View {
        OutsideTile(key: release.key, kind: .album, title: release.title, line: line, imageUrl: release.imageUrl, side: side,
                    zoomRow: "artist-missing", open: open)
    }

    private var line: String? {
        let kind: String? = switch release.kind {
        case .album: String(localized: "Album")
        case .ep: "EP"
        case .single: String(localized: "Single")
        default: nil
        }
        let line = [kind, release.year.map { String($0) }].compactMap { $0 }.joined(separator: " · ")
        return line.isEmpty ? nil : line
    }
}

/// The text about the artist: three lines, "Mehr" opens the rest; under it who took the photo and wrote the text.
private struct WideArtistAbout: View {
    let title: String
    let text: String
    let credit: String?
    let creditUrl: String?
    @State private var open = false
    /// The text's height in three lines and in full, at the page's width and type size.
    @State private var short: CGFloat = 0
    @State private var whole: CGFloat = 0
    @Environment(\.openURL) private var openURL

    private static let lines = 3
    private static let most: CGFloat = 720   // token-lint: allow template: widest text
    private var long: Bool { whole > short + 1 }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            MusicRailHeader(title: title).frame(minHeight: SwiftlyRailTheme.linkRowHeight)
            words(open ? nil : Self.lines)
                .foregroundStyle(Theme.fontQuiet)
                .background(alignment: .topLeading) {
                    ZStack(alignment: .topLeading) {
                        words(Self.lines).fixedSize(horizontal: false, vertical: true).onGeometryChange(for: CGFloat.self, of: \.size.height) { short = $0 }
                        words(nil).fixedSize(horizontal: false, vertical: true).onGeometryChange(for: CGFloat.self, of: \.size.height) { whole = $0 }
                    }
                    .hidden()
                    .accessibilityHidden(true)
                }
                .padding(.top, SwiftlyTokens.Spacing.sm)
                .accessibilityIdentifier("artist-about")
            if long {
                Button { withAnimation(Motion.noticeMove) { open.toggle() } } label: {
                    Text(open ? "Weniger" : "Mehr")
                        .growing(Theme.listTitleStep)
                        .foregroundStyle(Theme.font)
                        .frame(minHeight: SwiftlyTokens.Size.controlHeight)
                        .contentShape(Rectangle())
                }
                .buttonStyle(SwiftlyWashPressStyle(.dim))
                .accessibilityIdentifier("artist-about-more")
            }
            if let credit, !credit.isEmpty {
                let line = Text(verbatim: credit).growing(Theme.smallStep).foregroundStyle(Theme.fontVeryQuiet)
                if let url = creditUrl.flatMap(URL.init(string:)) {
                    Button { openURL(url) } label: { line.frame(minHeight: SwiftlyTokens.Size.controlHeight).contentShape(Rectangle()) }
                        .buttonStyle(SwiftlyWashPressStyle(.dim))
                        .accessibilityAddTraits(.isLink)
                } else { line.padding(.vertical, SwiftlyTokens.Spacing.sm) }
            }
        }
        .frame(maxWidth: Self.most, alignment: .leading)
    }

    private func words(_ lines: Int?) -> some View {
        Text(verbatim: text)
            .growing(Theme.bodyStep)
            .lineSpacing(SwiftlyTokens.Spacing.xs)
            .lineLimit(lines)
            .multilineTextAlignment(.leading)
            .frame(maxWidth: .infinity, alignment: .leading)
    }
}
