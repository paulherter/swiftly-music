import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **One genre on `GenreModel`**: the Player's subpage title over a glow in the genre's colour, the facts, the genre mix as
/// one small button, then the albums in the tile grid, paged by the core.
struct GenreScreen: View {
    let genre: String
    let bottomClearance: CGFloat
    let back: () -> Void

    @State private var model: GenreModel?
    @State private var builtFor: String?
    /// The subpage frame keeps 18 under its title; the facts belong closer to it.
    private static let factsLift: CGFloat = -14   // token-lint: allow template facts at 142 under the title's 138
    private static let gridTop: CGFloat = 22      // token-lint: allow template button to grid
    @Environment(\.horizontalSizeClass) private var sizeClass
    private var wide: Bool { Theme.isWide(sizeClass) }

    var body: some View {
        let view = model?.view
        let head = view.flatMap(Self.head(of:))
        ScrollView {
            OutageNotice(text: view?.outage) { model?.retry() }
            // One over the other, so the placeholder fades out under the albums. Only loading or not: a further page of
            // albums stays still.
            ZStack(alignment: .topLeading) { content(view) }
                .animation(Theme.reveal, value: Self.loads(view))
                .musicGridColumn(wide: wide)
                .padding(.top, Self.factsLift)
                .padding(.bottom, bottomClearance)
        }
        .modifier(CoverGlow(tintKeys: [head?.tintKey].compactMap { $0 }, tone: head != nil && head?.tintKey == nil ? GenreLook.color(for: genre) : nil))
        .musicSubpage(head?.name ?? genre, back: back)
        .followsServerReturn(outage: view?.outage, loaded: head != nil, failed: Self.failed(view)) { model?.retry() }
        .background(Theme.reason.ignoresSafeArea())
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

    @ViewBuilder
    private func content(_ view: GenreView?) -> some View {
        switch view?.screen {
        case nil, .loading:
            VStack(alignment: .leading, spacing: 0) {
                VStack(alignment: .leading, spacing: SwiftlyTokens.Spacing.md) {
                    SwiftlySkeletonBar(width: 120, height: 12, fill: Theme.groupsArea)   // token-lint: allow placeholder facts
                        .frame(height: SwiftlyTokens.TypeScale.captionDefault.lineHeight)
                    SwiftlySkeletonBar(width: 120, height: 32, fill: Theme.groupsArea)   // token-lint: allow placeholder button
                }
                .padding(.horizontal, Theme.margin(wide: wide))
                AlbumGrid(cards: [], end: .complete, placeholder: 8, loadMore: {}, retryMore: {})
                    .padding(.top, Self.gridTop)
            }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(Text("Lädt"))
            .transition(.opacity)
        case .loaded(let head, let albums, let end):
            VStack(alignment: .leading, spacing: 0) {
                headBlock(head, view)
                AlbumGrid(cards: albums, end: end, loadMore: { model?.loadMore() }, retryMore: { model?.retryMore() })
                    .padding(.top, Self.gridTop)
            }
            .transition(.opacity)
        case .empty(let head, let title):
            VStack(alignment: .leading, spacing: 0) {
                headBlock(head, view)
                PageMessage(title: title)
            }
            .transition(.opacity)
        case .error(let message, let retryLabel):
            LoadFailed(title: String(localized: "Server ist abgetaucht"), line: message, retry: retryLabel, action: { model?.retry() })
                .transition(.opacity)
        }
    }

    private func headBlock(_ head: GenreHead, _ view: GenreView?) -> some View {
        VStack(alignment: .leading, spacing: SwiftlyTokens.Spacing.md) {
            // The line keeps its room without facts, so the button stands at one height on every genre.
            Text(verbatim: head.facts.isEmpty ? " " : head.facts)
                .growing(Theme.captionDefaultStep)
                .foregroundStyle(Theme.fontQuiet)
                .lineLimit(2)
                .accessibilityHidden(head.facts.isEmpty)
            if let notice = view?.notice {
                Button { model?.dismissNotice() } label: {
                    Text(verbatim: notice).growing(Theme.captionDefaultStep).foregroundStyle(Theme.fontQuiet).multilineTextAlignment(.leading)
                }
                .buttonStyle(SwiftlyWashPressStyle(.dim))
                .spokenNotice(notice)
            }
            if case .loaded = view?.screen {
                SwiftlyChip(head.mixLabel, icon: Image(icon: "play.fill", size: 14)) {   // token-lint: allow glyph of the small button
                    model?.playMix()
                    AppCore.shared.session.recentChanged()
                }
                .musicParts()
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, Theme.margin(wide: wide))
    }
}

/// Albums in the tile grid (two columns on the phone), paged: the next page is asked for when one of the
/// last six tiles appears.
struct AlbumGrid: View {
    let cards: [AlbumCard]
    let end: ListEnd
    /// Quiet tiles in the grid's own shape while the first page loads.
    var placeholder = 0
    let loadMore: () -> Void
    let retryMore: () -> Void
    @State private var gridWidth: CGFloat = 0
    @State private var side: CGFloat = 175   // token-lint: allow template grid tile, until the width is measured
    @Environment(\.horizontalSizeClass) private var sizeClass
    private var wide: Bool { Theme.isWide(sizeClass) }

    var body: some View {
        LazyVGrid(columns: StartMetric.allItems(width: gridWidth, wide: wide), alignment: .leading, spacing: StartMetric.gridRowGap) {
            ForEach(0 ..< placeholder, id: \.self) { _ in
                SwiftlySkeleton(corner: SwiftlyCorner.tileSmall, fill: Theme.groupsArea)
                    .frame(height: side)
                    .padding(.bottom, SwiftlyTokens.Size.controlHeight)   // the captions' room
            }
            ForEach(cards, id: \.rowKey) { card in
                AlbumCardTile(card: card, side: side)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .onAppear {
                        guard end.wantsMore, let at = cards.firstIndex(where: { $0.rowKey == card.rowKey }), at >= cards.count - 6 else { return }   // token-lint: allow paging window
                        loadMore()
                    }
            }
        }
        .padding(.horizontal, Theme.margin(wide: wide))
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { gridWidth = $0; side = StartMetric.allSide(width: $0, wide: wide) }
        MusicListEnd(end: end, retry: retryMore, more: loadMore, look: MusicPartsA.statusLook)
    }
}
