import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **"Alle ›" on a rail** on `RailListModel`: every tile of that rail, paged by the core, in the tile grid under the
/// Player's subpage title (genres as their own cards). Loading, empty, offline and failed come from the core.
struct RailAllScreen: View {
    var kind: RailKind = .recent
    /// Set for an artist's Alben ("Alle" on the artist page): the core's list of that artist's albums.
    var artistId: String?
    let bottomClearance: CGFloat
    let back: () -> Void

    @State private var model: RailListModel?
    @State private var builtFor: String?
    @State private var gridWidth: CGFloat = 0
    @State private var side: CGFloat = 175   // token-lint: allow template grid tile, until the width is measured
    @Environment(\.horizontalSizeClass) private var sizeClass
    private var wide: Bool { Theme.isWide(sizeClass) }

    var body: some View {
        let view = model?.view
        ScrollView {
            // One over the other, so the placeholder fades out under the tiles.
            ZStack(alignment: .topLeading) { content(view).transition(.opacity) }
                .animation(Theme.reveal, value: Self.loads(view))
                // Regular width: the grid stops at its widest and stands centred (as Bibliothek's album grid).
                .musicGridColumn(wide: wide)
                .padding(.top, PageHeader.contentGap)
                .padding(.bottom, bottomClearance)
        }
        // A space until the core has said the title: the title row stands from the first frame, nothing jumps.
        .musicSubpage(view?.title ?? " ", back: back)
        .background(Theme.reason.ignoresSafeArea())
        .task(id: artistId ?? "\(kind)") {
            // Rebuild only for another list; on reappear the model keeps its page and only observing restarts.
            let key = artistId ?? "\(kind)"
            if model == nil || builtFor != key {
                let session = AppCore.shared.session
                let made = artistId.map { session.artistAlbumsListModel(artistId: $0) } ?? session.railListModel(kind: kind)
                model = made
                builtFor = key
                await made.start()
            }
            await model?.observe()
        }
    }

    private static func loads(_ view: RailListView?) -> Bool {
        switch view?.screen {
        case nil, .loading: true
        default: false
        }
    }

    @ViewBuilder
    private func content(_ view: RailListView?) -> some View {
        switch view?.screen {
        case nil, .loading:
            VStack(alignment: .leading, spacing: 0) { grid(placeholder: 8) }
        case .loaded(let tiles, let end):
            VStack(alignment: .leading, spacing: 0) { grid(tiles: tiles, end: end) }
        case .empty(let title):
            PageMessage(title: title, symbol: "books.vertical")
        case .offline(let title, let retry):
            OfflineMessage(title: title, retry: retry, action: { model?.retry() })
        case .failed(let message, let retry):
            LoadFailed(title: String(localized: "Server ist abgetaucht"), line: message, retry: retry, action: { model?.retry() })
        }
    }

    private func columns() -> [GridItem] {
        switch kind {
        case .genres: Array(repeating: GridItem(.flexible(), spacing: StartMetric.gridGap), count: StartMetric.searchGenreColumns(wide: wide))
        default: StartMetric.allItems(width: gridWidth, wide: wide)
        }
    }

    @ViewBuilder
    private func grid(tiles: [Tile] = [], end: ListEnd = .complete, placeholder: Int = 0) -> some View {
        LazyVGrid(columns: columns(), alignment: .leading, spacing: kind == .genres ? StartMetric.gridGap : StartMetric.gridRowGap) {
            if placeholder > 0 {
                ForEach(0 ..< placeholder, id: \.self) { _ in
                    SwiftlySkeleton(corner: kind == .genres ? Theme.cornerTile : SwiftlyCorner.tileSmall, fill: Theme.groupsArea)
                        .frame(height: kind == .genres ? StartMetric.genreHeight : side)
                        .padding(.bottom, kind == .genres ? 0 : SwiftlyTokens.Size.controlHeight)   // the captions' room
                }
            }
            ForEach(tiles, id: \.rowKey) { tile in
                tileView(tile)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .onAppear {
                        guard end.wantsMore, let at = tiles.firstIndex(where: { $0.rowKey == tile.rowKey }), at >= tiles.count - 6 else { return }   // token-lint: allow paging window
                        model?.loadMore()
                    }
            }
        }
        .padding(.horizontal, Theme.margin(wide: wide))
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { gridWidth = $0; side = StartMetric.allSide(width: $0, wide: wide) }
        .accessibilityElement(children: placeholder > 0 ? .ignore : .contain)
        .accessibilityLabel(placeholder > 0 ? Text("Lädt") : Text(verbatim: ""))
        MusicListEnd(end: end, retry: { model?.retryMore() }, more: { model?.loadMore() }, look: MusicPartsA.statusLook)
    }

    @ViewBuilder
    private func tileView(_ tile: Tile) -> some View {
        switch kind {
        case .genres: GenreCard(tile: tile, zoomRow: "all", fills: true)
        default: CoverTile(tile: tile, side: side)
        }
    }
}
