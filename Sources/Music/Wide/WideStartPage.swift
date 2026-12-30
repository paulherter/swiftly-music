import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

/// **Start on iPad and Mac**: the quick tiles and the rails, on the same `StartModel` as the phone's page. The playlists stand
/// in the sidebar, so their rail stays away here.
struct WideStartPage: View {
    /// The colours of what stands on Start: also the glow of a page that has no covers of its own.
    static var glow: [String] {
        let rails = AppCore.shared.session.start.rails
        return StartScreen.glowTints(rails.grid, rails: rails.rails)
    }

    let model: StartModel
    let bottomClearance: CGFloat
    private let session = AppCore.shared.session
    @Environment(\.tabStillTimes) private var tabAgain
    @Environment(\.sectionActive) private var sectionActive
    @Environment(\.musicSignInAgain) private var signInAgain
    /// The notice about the expired sign-in was closed; the next launch or the next expiry shows it again.
    @State private var expiredClosed = false
    /// The width between the margins, for the columns of the quick tiles.
    @State private var width: CGFloat = 0
    /// An iPad held upright, a small window: two columns instead of four.

    var body: some View {
        content
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
            .wideGround(.glow(of: Self.glow))
            .followsServerReturn(outage: model.rails.outage, loaded: stands, failed: failed) { model.refresh() }
    }

    private var stands: Bool { if case .content = model.status { true } else { false } }

    private var failed: Bool {
        switch model.status {
        case .offline, .failed: true
        default: false
        }
    }

    @ViewBuilder private var content: some View {
        if session.signInExpired && model.rails.rails.isEmpty {
            stands { WideExpired() }
        } else {
            switch model.status {
            case .signedOut, .loading, .content:
                rails
            case .empty(let title, _):
                stands {
                    WideStatus(symbol: "waveform", title: title, primary: SwiftlyStatusAction(Text("Neu laden"), perform: { model.refresh() }))
                }
            case .offline(let title, let retryLabel, _):
                stands { WideFailed(title: OfflineWords.title(title), retry: retryLabel) { model.retry() } }
            case .failed(let text, let retryLabel):
                stands { WideFailed(title: String(localized: "Server ist abgetaucht"), line: text, retry: retryLabel) { model.retry() } }
            }
        }
    }

    // MARK: Tiles and rails

    /// Nothing to show yet: the placeholders stand.
    private var waits: Bool {
        switch model.status {
        case .signedOut, .loading: model.rails.rails.isEmpty
        default: false
        }
    }

    private var shown: [Rail] {
        let asks = session.requests.isOn
        return model.rails.rails.filter { rail in
            if case .playlists = rail.kind { return false }
            // New releases outside the library only while asking for music is on.
            return asks || !rail.tiles.contains { if case .outside = $0.target { true } else { false } }
        }
    }

    private var rails: some View {
        ScrollView {
            WideWait(waits: waits) { tiles } shapes: { WideStartPlaceholders() }
            .onGeometryChange(for: CGFloat.self) { $0.size.width - 2 * WideMetric.pageMargin } action: { width = $0 }
            .padding(.top, WideMetric.startTop)
            .padding(.bottom, bottomClearance)
        }
        .toTop(anotherTime: tabAgain, active: sectionActive)
        .pageBounce()
        .swiftlyRefreshable { model.refresh() }
        .wideGroundScroll()
        .modifier(WideTopFade())
    }

    private var tiles: some View {
        LazyVStack(alignment: .leading, spacing: 0) {
            expiredNotice
            WideOutage(text: model.rails.outage) { model.refresh() }
            WideListenAgain(items: Self.again(model.rails), width: width)
            MusicSupportHint(wide: width >= MusicSupportHint.lineWidth, margin: WideMetric.pageMargin)
            ForEach(shown, id: \.kind) { rail in
                WideStartRail(rail: rail).id(rail.kind)
            }
        }
        .animation(Motion.noticeEase, value: session.signInExpired && !expiredClosed)
        // The covers of the ground behind "Wer hört?" at the next start.
        .task(id: model.rails.grid.map(\.id)) {
            StartPictures.urls = model.rails.grid.compactMap { $0.image?.px300 ?? $0.image?.px600 }.compactMap(URL.init(string:))
        }
    }

    /// Always nine: what was heard last, then what is heard often and what came last into the library.
    private static func again(_ rails: RailsPart) -> [WideAgain] {
        var all = rails.grid.map(WideAgain.init)
        let more = rails.rails.filter { $0.kind == .frequent } + rails.rails.filter { $0.kind == .added }
        for tile in more.flatMap(\.tiles) where all.count < WideAgain.most {
            let next = WideAgain(tile)
            if !all.contains(where: { $0.target.route == next.target.route }) { all.append(next) }
        }
        return Array(all.prefix(WideAgain.most))
    }

    @ViewBuilder private var expiredNotice: some View {
        if session.signInExpired && !expiredClosed {
            SwiftlyNotice(card: String(localized: "Die Anmeldung ist abgelaufen"), caption: "Melde dich neu an.",
                          hasPicture: false, picture: { EmptyView() },
                          actionTitle: "Neu anmelden", action: { signInAgain() },
                          closeGlyph: Image(icon: "xmark", size: 12), closeLabel: "Schließen") { expiredClosed = true }   // token-lint: allow close glyph, as the Player's notice
                .musicParts()
                .padding(.horizontal, WideMetric.pageMargin)
                .padding(.bottom, SwiftlyTokens.Spacing.lg)
                .transition(Motion.notice)
        }
    }

    // MARK: States

    private func stands<Status: View>(@ViewBuilder _ status: () -> Status) -> some View {
        ScrollView { status().padding(.bottom, bottomClearance) }
            .swiftlyRefreshable { model.refresh() }
    }
}

/// One title of "Weiterhören" on the Mac.
private struct WideAgain: Identifiable {
    let id: String
    let target: TileTarget
    let title: String
    let line: String?
    let images: ImageUrls?
    let tintKey: String?
    let trackCount: UInt32?
    var person = false

    static let most = 9   // token-lint: allow template: three rows of three

    init(_ item: StartGridItem) {
        id = item.id; target = item.target; title = item.title; line = item.line; images = item.image; tintKey = item.tintKey; trackCount = item.trackCount
        person = item.kind == .artist
    }

    init(_ tile: Tile) {
        id = "more " + tile.id; target = tile.target; title = tile.title; line = tile.line; images = tile.images; tintKey = tile.tintKey; trackCount = tile.trackCount
    }
}

/// **"Weiterhören"** (Mac): nine equal rows, cover and words, lit under the pointer; two columns where three would cut the names.
private struct WideListenAgain: View {
    let items: [WideAgain]
    let width: CGFloat

    private static let least: CGFloat = 236   // token-lint: allow template: a title of "Weiterhören"

    var body: some View {
        if !items.isEmpty {
            let columns = width > 0 && width < 3 * Self.least + 2 * SwiftlyTokens.Spacing.sm ? 2 : 3
            let shown = columns == 3 ? items : Array(items.prefix(8))   // token-lint: allow full rows
            VStack(alignment: .leading, spacing: StartMetric.titleToTiles) {
                MusicRailHeader(title: String(localized: "Weiterhören"))
                    .frame(minHeight: SwiftlyRailTheme.linkRowHeight)
                LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: SwiftlyTokens.Spacing.sm), count: columns), spacing: SwiftlyTokens.Spacing.xs) {
                    ForEach(shown) { WideAgainRow(item: $0) }
                }
                // The covers begin on the heading's line, the light under the pointer 8 before it.
                .padding(.horizontal, -SwiftlyTokens.Spacing.sm)
            }
            .padding(.horizontal, WideMetric.pageMargin)
            .padding(.bottom, StartMetric.gapBetweenRails)
            .accessibilityElement(children: .contain)
        }
    }
}

private struct WideAgainRow: View {
    let item: WideAgain
    @State private var hovers = false
    @Environment(\.musicPush) private var push
    @Environment(\.swiftlyZoomPick) private var pick

    private static let height: CGFloat = 72   // token-lint: allow template: a title of "Weiterhören"
    private static let cover: CGFloat = 56    // token-lint: allow template: its cover

    private var playing: Bool {
        guard let now = AppCore.shared.session.player?.now, case .album(let id)? = item.target.route else { return false }
        return now.albumId == id
    }

    var body: some View {
        let playing = playing
        Button {
            pick?.note(item.target.route, row: "again")
            if case .album(let id)? = item.target.route { AlbumOpen.open(id: id, trackCount: item.trackCount, push: push) } else if let route = item.target.route { push(route) }
        } label: {
            HStack(spacing: SwiftlyTokens.Spacing.md) {
                cover
                VStack(alignment: .leading, spacing: 2) {   // token-lint: allow title to line, as a song row
                    Text(verbatim: item.title).growing(Theme.listTitleStep).foregroundStyle(playing ? Theme.accent : Theme.font)
                    if let line = item.line { Text(verbatim: line).growing(Theme.captionDefaultStep).foregroundStyle(Theme.fontQuiet) }
                }
                .lineLimit(1)
                .frame(maxWidth: .infinity, alignment: .leading)
                if playing { MusicPlayingBars(size: PageMetric.marker).foregroundStyle(Theme.accent).padding(.trailing, SwiftlyTokens.Spacing.sm) }
            }
            .padding(SwiftlyTokens.Spacing.sm)
            .frame(height: Self.height)
            .background(Theme.font.opacity(hovers ? 0.1 : 0), in: RoundedRectangle(cornerRadius: SwiftlyTokens.Radius.tile, style: .continuous))   // token-lint: allow template: row under the pointer
            .animation(SwiftlyMotion.animation(.toggle, reduceMotion: Theme.motionReduced), value: hovers)
            .contentShape(Rectangle())
        }
        .buttonStyle(Theme.PressButton(.wide))
        .modifier(WideHover(on: $hovers))
        .collectionMenu(item.target.route, shape: .small, place: "again")
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(playing ? .isSelected : [])
    }

    @ViewBuilder private var cover: some View {
        if case .favourites = item.target {
            HeartCover(side: Self.cover, glyph: 22)   // token-lint: allow heart in a small cover
                .musicZoomSource(item.target.route, row: "again", corner: SwiftlyTokens.Radius.thumb)
        } else {
            CoverImage(urls: item.images, tintKey: item.tintKey, side: Self.cover, symbol: item.person ? NoCover.person : NoCover.music)
                .musicZoomSource(item.target.route, row: "again", corner: SwiftlyTokens.Radius.thumb, images: item.images, tintKey: item.tintKey)
        }
    }
}

/// One rail of Start. Which rails have a longer list behind them is `StartRail`'s rule.
private struct WideStartRail: View {
    let rail: Rail
    @Environment(\.musicPush) private var push

    private var all: MusicRoute? {
        guard rail.tiles.count > 3 else { return nil }
        switch rail.kind {
        case .genreAlbums(let name): return .genre(name: name)
        case .newReleases, .added, .frequent, .genres, .mixes, .favouriteAlbums, .unheard: return .rail(rail.kind)
        default: return nil
        }
    }

    var body: some View {
        WideRail(title: rail.title, all: all.map { route in { push(route) } }) {
            ForEach(rail.tiles, id: \.rowKey) { tile in
                switch rail.kind {
                case .genres:
                    WideGenreTile(name: tile.genreName, images: tile.images, tintKey: tile.tintKey, zoomRow: "rail")
                        .frame(width: WideGenreTile.least)
                default:
                    CoverTile(tile: tile, side: WideMetric.tile, place: "rail-\(rail.kind)")
                        .modifier(WidePlayable(route: tile.route, side: WideMetric.tile, artist: tile.albumArtist))
                }
            }
        }
    }
}

/// Loading: the shape of the page that is coming, quiet.
private struct WideStartPlaceholders: View {
    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            again
            ForEach(0 ..< 4, id: \.self) { _ in
                VStack(alignment: .leading, spacing: StartMetric.titleToTiles) {
                    SwiftlySkeletonBar(width: 150, height: 18, fill: Theme.area)   // token-lint: allow template placeholder title
                        .frame(height: SwiftlyRailTheme.linkRowHeight)
                    HStack(spacing: Theme.tileSpacing) {
                        ForEach(0 ..< 12, id: \.self) { _ in WideTileShapes(side: WideMetric.tile) }
                    }
                    .fixedSize()
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .padding(.leading, WideMetric.pageMargin)
                .padding(.bottom, StartMetric.gapBetweenRails)
                .clipped()
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("Lädt"))
    }

    private var again: some View {
        VStack(alignment: .leading, spacing: StartMetric.titleToTiles) {
            SwiftlySkeletonBar(width: 150, height: 18, fill: Theme.area)   // token-lint: allow template placeholder title
                .frame(height: SwiftlyRailTheme.linkRowHeight)
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: SwiftlyTokens.Spacing.sm), count: 3), spacing: SwiftlyTokens.Spacing.xs) {   // token-lint: allow three rows of three
                ForEach(0 ..< WideAgain.most, id: \.self) { _ in
                    HStack(spacing: SwiftlyTokens.Spacing.md) {
                        SwiftlySkeleton(corner: SwiftlyTokens.Radius.thumb, fill: Theme.area).frame(width: 56, height: 56)   // token-lint: allow template: cover
                        SwiftlySkeletonBar(width: 110, height: 14, fill: Theme.area)   // token-lint: allow placeholder title
                        Spacer(minLength: 0)
                    }
                    .frame(height: 72)   // token-lint: allow template: a title of "Weiterhören"
                }
            }
        }
        .padding(.horizontal, WideMetric.pageMargin)
        .padding(.bottom, StartMetric.gapBetweenRails)
    }
}
