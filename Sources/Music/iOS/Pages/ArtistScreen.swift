import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **One artist on `ArtistModel`**: the content page's frame (`MusicContentPage`) with the artist's picture, Top-Songs, then
/// the rails (Alben, Singles, Fehlt noch, Ähnliche Künstler, Erscheint auf) and the text about them. A section the core has
/// nothing for is left out.
struct ArtistScreen: View {
    let artistId: String
    let bottomClearance: CGFloat
    let back: () -> Void

    @State private var model: ArtistModel?
    @State private var builtFor: String?
    @Environment(\.musicPush) private var push
    @Environment(\.sectionActive) private var sectionActive

    private var route: MusicRoute { .artist(id: artistId) }

    var body: some View {
        #if DEBUG
        let view = WorstCase.artist(model?.view)
        #else
        let view = model?.view
        #endif
        let head = Self.head(of: view)
        let missing = Self.shownMissing(of: view)
        page(view)
            // Only failed or not: loading to loaded fades inside the page, its rows and rails stay still.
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
            .task(id: missing.map(\.key)) { await loadMissingCovers(missing) }
    }

    // MARK: Pieces

    private static func missing(of view: ArtistView?) -> [MissingRelease] {
        if case .loaded(_, _, _, _, let missing, _, _) = view?.screen { return missing }
        return []
    }

    /// The missing releases the rail shows (the DEBUG proof adds made-up ones).
    private static func shownMissing(of view: ArtistView?) -> [MissingRelease] {
        guard AppCore.shared.session.requests.isOn else { return [] }
        #if DEBUG
        return HolenProof.patched(missing(of: view))
        #else
        return missing(of: view)
        #endif
    }

    /// Loads the covers of all missing releases as the page arrives, also those still off screen in the rail, so a tile
    /// scrolled to finds its picture in memory. The tiles stand in their place from the start: the rail never jumps.
    private func loadMissingCovers(_ releases: [MissingRelease]) async {
        await withTaskGroup(of: Void.self) { group in
            for release in releases {
                if let url = release.imageUrl { group.addTask { await OutsideCover.warm(url, auth: release.imageAuth) } }
            }
        }
    }

    private static func head(of view: ArtistView?) -> ArtistHead? {
        if case .loaded(let head, _, _, _, _, _, _) = view?.screen { return head }
        return nil
    }

    private static func failed(_ view: ArtistView?) -> Bool {
        if case .error = view?.screen { true } else { false }
    }

    @ViewBuilder
    private func page(_ view: ArtistView?) -> some View {
        if case .error(let message, let retryLabel) = view?.screen {
            PageFailed(title: String(localized: "Künstler nicht geladen"), message: message, retry: retryLabel,
                       action: { model?.retry() }, back: back)
                .transition(.opacity)
        } else {
            #if DEBUG
            ScrollViewReader { reader in
                content(view)
                    // Proof run: `-MusicProofScroll <place>` brings a section into view.
                    .task(id: Self.head(of: view) != nil) { await proofScroll(reader, view) }
            }
            .transition(.opacity)
            #else
            content(view).transition(.opacity)
            #endif
        }
    }

    #if DEBUG
    private func proofScroll(_ reader: ScrollViewProxy, _ view: ArtistView?) async {
        guard let want = UserDefaults.standard.string(forKey: "MusicProofScroll"), Self.head(of: view) != nil else { return }
        try? await Task.sleep(for: .seconds(3))
        let target: String = switch want {
        case "about": "artist-about-section"
        case "similar": view?.similarTitle ?? ""
        case "appears": view?.appearsTitle ?? ""
        default: HolenProof.scene == "artist" ? "holen-missing" : (view?.albumsTitle ?? "")
        }
        reader.scrollTo(target, anchor: .center)
    }
    #endif

    /// One view for loading and loaded, so the picture the tile brought along stays the same picture.
    private func content(_ view: ArtistView?) -> some View {
        let head = Self.head(of: view)
        return MusicContentPage(title: head?.name ?? "", hero: hero(head), bottomClearance: bottomClearance,
                                sleeve: SleeveText(title: head?.name, facts: head?.facts ?? "", titleID: "artist-name", bars: .plain), round: true, back: back) {
            if let view, case .loaded(let head, let top, let albums, let singles, _, _, _) = view.screen {
                if !(top.isEmpty && albums.isEmpty && singles.isEmpty) {
                    PageActions(playLabel: view.playLabel, play: { model?.playTop(); played() },
                                shuffle: { model?.shuffle(); played() },
                                favourite: head.favourite.map { on in (on: on, toggle: { model?.toggleArtistHeart() }) })
                }
            } else { PageActionsPlaceholder(fields: 2) }
        } content: {
            // One over the other, so the placeholder fades out under the sections.
            ZStack(alignment: .top) {
                if let view, let head { sections(view, head).transition(.opacity) } else { RowsPlaceholder(count: 5, song: true).transition(.opacity) }
            }
            .animation(Theme.reveal, value: head == nil)
        }
    }

    /// The artist's one picture, the same as on every tile (`ArtistHead.picture`); without one the quiet field with a person, as there.
    private func hero(_ head: ArtistHead?) -> PageHero {
        guard let head else {
            guard let look = PageTintMemory.shared.look(for: route), let cover = look.cover else { return PageHero(kind: .loading) }
            return PageHero(images: cover, tintKey: look.tintKey, symbol: NoCover.person)
        }
        head.lendImageAuth()
        return PageHero(images: head.picture, tintKey: head.picture?.px300, symbol: NoCover.person)
    }

    @ViewBuilder
    private func sections(_ view: ArtistView, _ head: ArtistHead) -> some View {
        if case .loaded(_, let topSongs, let albums, let singles, _, let similar, let appearsOn) = view.screen {
            let missing = Self.shownMissing(of: view)
            let about = head.about ?? ""
            VStack(alignment: .leading, spacing: 0) {
                OutageNotice(text: view.outage, top: SwiftlyTokens.Spacing.xl) { model?.retry() }
                if topSongs.isEmpty, albums.isEmpty, singles.isEmpty, appearsOn.isEmpty, similar.isEmpty, missing.isEmpty, about.isEmpty {
                    PageMessage(title: String(localized: "Noch keine Musik von diesem Künstler"))
                }
                if !topSongs.isEmpty { topList(view.topSongsTitle, topSongs, head) }
                albumRail(view.albumsTitle, albums, all: albums.count > 3 ? { push(.artistAlbums(id: artistId)) } : nil)   // token-lint: allow as the rails of Start
                albumRail(view.singlesTitle, singles)
                missingRail(view.missingTitle, missing)
                if !similar.isEmpty {
                    ContentRail(title: view.similarTitle) { side in
                        ForEach(similar, id: \.key) { row in
                            StableRow(row: row, extra: AnyHashable(side)) { row in
                                MusicTile(images: row.images, tintKey: row.tintKey, title: row.title, side: side, zoom: row.route, zoomRow: "artist-similar",
                                          action: { push(.artist(id: row.id)) }, round: true)
                                    .collectionMenu(.artist(id: row.id), shape: .tile, place: "artist-similar")
                            }
                            .equatable()
                        }
                    }
                    .accessibilityIdentifier("artist-similar")
                    .id(view.similarTitle)
                }
                albumRail(view.appearsTitle, appearsOn)
                if !about.isEmpty {
                    ArtistAbout(title: view.aboutTitle, text: about, credit: head.credit, creditUrl: head.creditUrl)
                        .contentListInset()
                        .id("artist-about-section")
                }
            }
            // A rail brings its own gap to what stands above it; as the first thing under the buttons it would count twice.
            .padding(.top, topSongs.isEmpty ? -SwiftlyTokens.Spacing.page : 0)
        }
    }

    private func topList(_ title: String, _ songs: [SongRow], _ head: ArtistHead) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            MusicRailHeader(title: title, all: songs.count >= 5 ? { push(.artistTop(id: artistId, name: head.name)) } : nil)   // token-lint: allow the list pays off from five rows
                .frame(minHeight: SwiftlyRailTheme.linkRowHeight)
                .padding(.horizontal, Theme.edgeSpacing)
                .padding(.top, SwiftlyTokens.Spacing.xs)
                .padding(.bottom, SwiftlyTokens.Spacing.sm)
            ForEach(songs, id: \.rowKey) { row in
                StableRow(row: row) { row in
                    SongRowView(row: row, play: { model?.play(from: Int(row.index)); played() }, actions: songActions(row))
                }
                .equatable()
            }
        }
        .contentListInset()
    }

    @ViewBuilder
    private func albumRail(_ title: String, _ cards: [AlbumCard], all: (() -> Void)? = nil) -> some View {
        if !cards.isEmpty {
            ContentRail(title: title, all: all) { side in
                ForEach(cards, id: \.rowKey) { card in
                    StableRow(row: card, extra: AnyHashable(side)) { card in AlbumCardTile(card: card, side: side, place: title) }
                        .equatable()
                }
            }
            .id(title)
        }
    }

    /// What the library lacks of this artist (only with an Engine that takes requests); a tap opens the title's own page.
    @ViewBuilder
    private func missingRail(_ title: String, _ releases: [MissingRelease]) -> some View {
        if !releases.isEmpty {
            OutsideRail(title: title) {
                ForEach(releases, id: \.key) { release in
                    MissingTile(release: release) { if let route = HolenRoute.route(for: release.key) { push(route) } }
                }
            }
            .padding(.top, StartMetric.gapBetweenRails)
            .id("holen-missing")
        }
    }

    /// The top song's actions (menu and right swipe); the core takes `SongRow.index`.
    private func songActions(_ row: SongRow) -> SongActions {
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
            song: .init(title: row.title, line: row.line, images: row.images, tintKey: row.tintKey)
        )
    }

    private func played() { AppCore.shared.session.recentChanged() }
}

/// One missing release: the shared tile with "Album · 2024" under the title.
private struct MissingTile: View {
    let release: MissingRelease
    let open: () -> Void
    @Environment(\.wide) private var wide

    var body: some View {
        OutsideTile(key: release.key, kind: .album, title: release.title, line: line, imageUrl: release.imageUrl,
                    side: StartMetric.tileSide(wide: wide), zoomRow: "artist-missing", open: open)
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

extension ArtistHead {
    /// **The artist's picture everywhere**: the photo, as on the tiles. The server's wide backdrop is another motif and stands
    /// in only where there is no photo (the tiles then show no picture). Its 300 px address is the tint key, as in the core.
    var picture: ImageUrls? { photo ?? hero }

    /// Hands the picture cache the header the head's picture wants (a photo the Engine filled in); call before it is drawn.
    @MainActor func lendImageAuth() {
        guard let imageAuth else { return }
        for images in [hero, photo].compactMap({ $0 }) {
            for tier in [images.px120, images.px300, images.px600, images.px1000, images.px1200] {
                if let url = tier.flatMap(URL.init(string:)) { ImageCache.shared.lend(imageAuth, to: url) }
            }
        }
    }
}

/// The text about the artist: four lines, "Mehr" opens the rest; the button only stands when the text is longer. Under it the
/// credit the core built ("Foto: Autor · Lizenz", "Text: Wikipedia · Lizenz") when the Engine filled picture or text in from
/// an open source: the licences ask for it. A tap opens the source page.
private struct ArtistAbout: View {
    let title: String
    let text: String
    let credit: String?
    let creditUrl: String?
    @State private var open = false
    @Environment(\.openURL) private var openURL

    private static let lines = 4
    /// The text's height in `lines` lines and in full, measured at the page's width and type size: more than four lines get
    /// the button.
    @State private var short: CGFloat = 0
    @State private var whole: CGFloat = 0
    private var long: Bool { whole > short + 1 }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            MusicRailHeader(title: title).frame(minHeight: SwiftlyRailTheme.linkRowHeight)
            Text(verbatim: text)
                .growing(Theme.bodyStep)
                .foregroundStyle(Theme.fontQuiet)
                .lineLimit(open ? nil : Self.lines)
                .multilineTextAlignment(.leading)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(alignment: .topLeading) {
                    ZStack(alignment: .topLeading) {
                        measure(lines: Self.lines) { short = $0 }
                        measure(lines: nil) { whole = $0 }
                    }
                    .hidden()
                    .accessibilityHidden(true)
                }
                .padding(.top, SwiftlyTokens.Spacing.sm)
                .accessibilityIdentifier("artist-about")
            if long {
                Button {
                    withAnimation(Motion.noticeMove) { open.toggle() }
                } label: {
                    Text(open ? "Weniger" : "Mehr")
                        .growing(Theme.listTitleStep)
                        .foregroundStyle(Theme.font)
                        .padding(.vertical, SwiftlyTokens.Spacing.sm)
                        .frame(minHeight: SwiftlyTokens.Size.controlHeight)
                        .contentShape(Rectangle())
                }
                .buttonStyle(SwiftlyWashPressStyle(.dim))
                .accessibilityIdentifier("artist-about-more")
            }
            if let credit, !credit.isEmpty {
                let line = Text(verbatim: credit)
                    .growing(Theme.smallStep)
                    .foregroundStyle(Theme.fontVeryQuiet)
                    .multilineTextAlignment(.leading)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.vertical, SwiftlyTokens.Spacing.sm)
                if let url = creditUrl.flatMap(URL.init(string:)) {
                    Button { openURL(url) } label: {
                        line.frame(minHeight: SwiftlyTokens.Size.controlHeight).contentShape(Rectangle())
                    }
                        .buttonStyle(SwiftlyWashPressStyle(.dim))
                        .accessibilityIdentifier("artist-about-credit")
                        .accessibilityAddTraits(.isLink)
                } else {
                    line.accessibilityIdentifier("artist-about-credit")
                }
            }
        }
        .padding(.horizontal, Theme.edgeSpacing)
        .padding(.top, StartMetric.gapBetweenRails)
    }

    private func measure(lines: Int?, _ height: @escaping (CGFloat) -> Void) -> some View {
        Text(verbatim: text)
            .growing(Theme.bodyStep)
            .lineLimit(lines)
            .multilineTextAlignment(.leading)
            .frame(maxWidth: .infinity, alignment: .leading)
            .fixedSize(horizontal: false, vertical: true)
            .onGeometryChange(for: CGFloat.self, of: \.size.height, action: height)
    }
}
