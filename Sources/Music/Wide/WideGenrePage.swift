import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

/// **One genre on iPad and Mac**: its name, the facts, the genre mix as a chip and its albums, on the same `GenreModel` as the
/// phone's page.
struct WideGenrePage: View {
    let genre: String
    let bottomClearance: CGFloat

    @State private var model: GenreModel?
    @State private var builtFor: String?

    var body: some View {
        let view = model?.view
        let head = view.flatMap(Self.head(of:))
        WideListPage(title: head?.name ?? genre, count: head?.facts ?? " ", tintKeys: [head?.tintKey].compactMap { $0 },
                     tone: head != nil && head?.tintKey == nil ? GenreLook.color(for: genre) : nil, bottomClearance: bottomClearance) {
            if let head, case .loaded = view?.screen {
                SwiftlyChip(head.mixLabel, icon: Image(icon: "play.fill", size: 14)) {   // token-lint: allow glyph of the small button
                    model?.playMix()
                    AppCore.shared.session.recentChanged()
                }
            } else { Color.clear.frame(height: WideMetric.tool) }
        } content: { width in
            VStack(alignment: .leading, spacing: 0) {
                WideOutage(text: view?.outage) { model?.retry() }
                WideWait(waits: Self.loads(view)) { content(view, width: width) } shapes: { WideGridPlaceholder(width: width) }
            }
        }
        .pageNotice(view?.notice) { model?.dismissNotice() }
        .followsServerReturn(outage: view?.outage, loaded: head != nil, failed: Self.failed(view)) { model?.retry() }
        .task(id: genre) {
            // Rebuild only for another genre; on reappear the model keeps its page and only observing restarts.
            if model == nil || builtFor != genre {
                let made = AppCore.shared.session.genreModel(genre: genre)
                model = made
                builtFor = genre
                await made.start()
            }
            await model?.observe()
        }
    }

    private static func head(of view: GenreView) -> GenreHead? {
        switch view.screen {
        case .loaded(let head, _, _), .empty(let head, _): head
        default: nil
        }
    }

    private static func failed(_ view: GenreView?) -> Bool {
        if case .error = view?.screen { true } else { false }
    }

    private static func loads(_ view: GenreView?) -> Bool {
        switch view?.screen {
        case nil, .loading: true
        default: false
        }
    }

    @ViewBuilder private func content(_ view: GenreView?, width: CGFloat) -> some View {
        switch view?.screen {
        case nil, .loading: EmptyView()   // `WideWait` shows the shapes
        case .loaded(_, let albums, let end):
            VStack(alignment: .leading, spacing: 0) {
                WideGrid(items: albums, id: \.rowKey, width: width, more: end.wantsMore ? { model?.loadMore() } : nil) { card, side in
                    AlbumCardTile(card: card, side: side)
                        .modifier(WidePlayable(route: .album(id: card.id), side: side, artist: card.artistId))
                }
                MusicListEnd(end: end, retry: { model?.retryMore() }, more: { model?.loadMore() }, look: MusicPartsA.statusLook)
            }
            .transition(.opacity)
        case .empty(_, let title):
            WideStatus(symbol: "books.vertical", title: title).transition(.opacity)
        case .error(let message, let retryLabel):
            WideFailed(title: String(localized: "Server ist abgetaucht"), line: message, retry: retryLabel, action: { model?.retry() })
                .transition(.opacity)
        }
    }
}

/// **"Alle ›" of a rail, or of an artist's Alben**: every tile of it, paged by the core (`RailListModel`).
struct WideRailPage: View {
    enum Source: Hashable {
        case rail(RailKind)
        case artistAlbums(id: String)
    }

    let source: Source
    let bottomClearance: CGFloat

    @State private var model: RailListModel?
    @State private var builtFor: Source?

    private var genres: Bool { source == .rail(.genres) }

    var body: some View {
        let view = model?.view
        // A space until the core has said the title: its line stands from the first frame, nothing jumps.
        WideListPage(title: view?.title ?? " ", tintKeys: Self.tints(view), bottomClearance: bottomClearance) { width in
            WideWait(waits: Self.loads(view)) { content(view, width: width) } shapes: { WideGridPlaceholder(width: width) }
        }
        .followsServerReturn(outage: nil, loaded: Self.stands(view), failed: Self.failed(view)) { model?.retry() }
        .task(id: source) {
            if model == nil || builtFor != source {
                let session = AppCore.shared.session
                let made = switch source {
                case .rail(let kind): session.railListModel(kind: kind)
                case .artistAlbums(let id): session.artistAlbumsListModel(artistId: id)
                }
                model = made
                builtFor = source
                await made.start()
            }
            await model?.observe()
        }
    }

    private static func stands(_ view: RailListView?) -> Bool {
        if case .loaded = view?.screen { true } else { false }
    }

    private static func failed(_ view: RailListView?) -> Bool {
        switch view?.screen {
        case .offline, .failed: true
        default: false
        }
    }

    private static func loads(_ view: RailListView?) -> Bool {
        switch view?.screen {
        case nil, .loading: true
        default: false
        }
    }

    private static func tints(_ view: RailListView?) -> [String] {
        guard case .loaded(let tiles, _) = view?.screen else { return [] }
        return tiles.prefix(8).compactMap(\.tintKey)   // token-lint: allow count
    }

    @ViewBuilder private func content(_ view: RailListView?, width: CGFloat) -> some View {
        switch view?.screen {
        case nil, .loading: EmptyView()   // `WideWait` shows the shapes
        case .loaded(let tiles, let end):
            VStack(alignment: .leading, spacing: 0) {
                let more: (() -> Void)? = end.wantsMore ? { model?.loadMore() } : nil
                if genres {
                    WideGrid(items: tiles, id: \.rowKey, width: width, least: WideGenreTile.least, rowGap: WideMetric.tileGap, more: more) { tile, _ in
                        WideGenreTile(name: tile.title, images: tile.images, tintKey: tile.tintKey, zoomRow: "all")
                    }
                } else {
                    WideGrid(items: tiles, id: \.rowKey, width: width, more: more) { tile, side in
                        CoverTile(tile: tile, side: side)
                            .modifier(WidePlayable(route: tile.route, side: side, artist: tile.albumArtist))
                    }
                }
                MusicListEnd(end: end, retry: { model?.retryMore() }, more: { model?.loadMore() }, look: MusicPartsA.statusLook)
            }
            .transition(.opacity)
        case .empty(let title):
            WideStatus(symbol: "books.vertical", title: title).transition(.opacity)
        case .offline(let title, let retry):
            WideFailed(title: OfflineWords.title(title), retry: retry, action: { model?.retry() }).transition(.opacity)
        case .failed(let message, let retry):
            WideFailed(title: String(localized: "Server ist abgetaucht"), line: message, retry: retry, action: { model?.retry() })
                .transition(.opacity)
        }
    }
}

/// **A genre as a wide low tile**: its colour, the name on the left, its cover on the right (`GenreFace`).
struct WideGenreTile: View {   // lint-components: allow Music-only card; the phone's card has another height
    let name: String
    var images: ImageUrls?
    var tintKey: String?
    var zoomRow = "genre"
    @Environment(\.musicPush) private var push
    @Environment(\.swiftlyZoomPick) private var pick

    static let least: CGFloat = 230    // token-lint: allow template: genre tile
    static let height: CGFloat = 72    // token-lint: allow template: genre tile

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: SwiftlyCorner.card, style: .continuous)
        Button {
            pick?.note(.genre(name: name), row: zoomRow)
            push(.genre(name: name))
        } label: {
            Color.clear
                .frame(height: Self.height)
                .frame(maxWidth: .infinity)
                .background { GenreFace(name: name, images: images, tintKey: tintKey) }
                .overlay(alignment: .leading) {
                    Text(verbatim: name)
                        .growing(Theme.listTitleStep)
                        .foregroundStyle(Theme.font)
                        .lineLimit(1)
                        .padding(.leading, SwiftlyTokens.Spacing.lg)
                        .padding(.trailing, GenreFace.room(images))
                }
                .clipShape(shape)
                .contentShape(shape)
                .musicZoomSource(.genre(name: name), row: zoomRow, corner: SwiftlyCorner.card)
        }
        .buttonStyle(Theme.PressButton())
        .musicPointer()
        .swiftlyFixedHeightType()
        .accessibilityLabel(Text(verbatim: name))
    }
}
