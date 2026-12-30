import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore
import UIKit

/// One row of Start: "Weiterhören" (the core's start grid) or a rail of the core.
struct MusicTVRow: Identifiable {
    let id: String
    let title: Text
    let entries: [MusicTVEntry]
    /// The longer list behind the row, as the iPhone's "Alle" next to its heading.
    var all: MusicRoute?

    /// "Weiterhören" stands as cards, three in a row; every other row is a strip of tiles.
    var cards: Bool { id == Self.grid }
    static let grid = "grid"
    /// From its heading to the next one.
    var height: CGFloat { cards && entries.count > MusicTVSpec.cardColumns ? MusicTVSpec.cardsBlock
                          : cards ? MusicTVSpec.cardsBlock - MusicTVSpec.cardHeight - MusicTVSpec.cardRowGap : MusicTVSpec.railPitch }

    /// The mark of the last tile, which opens that list.
    static let allTile = "row-all"
}

/// **Start on Apple TV, built like the Player's**: a fixed zone with the focused thing's name and cover, and below it the rows,
/// one at a time under it. "Weiterhören" stands first, then the core's rails in the core's order.
///
/// A press opens or plays (`MusicTVPlay`), the remote's play button plays at once.
struct MusicTVStart: View {
    let model: StartModel
    /// Start is the page in front; only then may it take the focus.
    let front: Bool
    @Environment(\.musicPush) private var push

    /// Row and tile: the same album stands in several rows, and the focus needs one mark for each.
    private struct Mark: Hashable {
        let row: String
        let tile: String
    }

    @FocusState private var at: Mark?
    /// Where the focus was last: coming back from a page lands there again.
    @State private var last: Mark?
    /// The tile at the front of each row; only read when the focus changes rows, so nothing is drawn again when it changes.
    @State private var fronts = MusicTVFronts()
    /// The first rows may stand: they are complete and their covers are in memory. Never taken back.
    @State private var whole = false
    /// What the zone at the top shows; follows the focus once it rests.
    @State private var shown: MusicTVEntry?

    private var stands: Bool { if case .content = model.status { true } else { false } }

    private var failed: Bool {
        switch model.status {
        case .offline, .failed: true
        default: false
        }
    }

    var body: some View {
        let rows = rows
        ZStack(alignment: .topLeading) {
            switch model.status {
            case .signedOut, .loading, .content:
                if rows.isEmpty {
                    MusicTVStartPlaceholder().transition(.opacity)
                } else {
                    MusicTVHero(entry: shown ?? rows.first?.entries.first, front: front)
                    list(rows).transition(.opacity)
                }
            case .empty(let title, _):
                MusicTVStatus(mode: .empty, symbol: "waveform", title: title, button: String(localized: "Neu laden"), takesFocus: front) { model.refresh() }
            case .offline(let title, let retry, _):
                MusicTVStatus(mode: .offline, symbol: OfflineWords.symbol, title: OfflineWords.title(title), button: retry, takesFocus: front) { model.retry() }
            case .failed(let words, let retry):
                MusicTVStatus(mode: .error, symbol: "wifi.exclamationmark", title: String(localized: "Server ist abgetaucht"), text: words, button: retry,
                              takesFocus: front) { model.retry() }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .ignoresSafeArea()
        .animation(Theme.motion(SwiftlyMotion.standard), value: rows.isEmpty)
        .musicTVRefocus(place: failed, free: { fronts.inFront && at == nil }) { at = start(self.rows) }
        .followsServerReturn(outage: model.rails.outage, loaded: stands, failed: failed) { model.refresh() }
        // The rows stay when the server does not answer; a short notice says why they are old.
        .onChange(of: outdated) { _, now in
            if now, front { MusicTVPlay.shared.problem = String(localized: "Der Server antwortet nicht.") }
        }
        .onChange(of: at) { _, now in
            guard let now else { return }
            // Between two rows the focus is on nothing for a moment, so the row it left is the remembered one.
            let before = last
            last = now
            // From another row the focus lands on the tile under the heading, as in the Player: tvOS takes one further right.
            // Not among the cards: there the nearest one is under the heading above it.
            guard let before, before.row != now.row, now.row != MusicTVRow.grid, let row = self.rows.first(where: { $0.id == now.row }) else { return }
            let front = row.entries.first { $0.id == fronts.tile[row.id] } ?? row.entries.first
            if let front, front.id != now.tile { at = Mark(row: row.id, tile: front.id) }
        }
        .task(id: last) {
            guard let last else { return }
            if shown != nil { guard (try? await Task.sleep(for: MusicTVSpec.pickDelay)) != nil else { return } }
            shown = entry(last, in: self.rows) ?? shown
        }
        // What the focus rests on can get its picture later: a mix, with the rail of the mixes.
        .onChange(of: model.rails) {
            if let last, let now = entry(last, in: self.rows), now.id == shown?.id { shown = now }
        }
        // Asked again and again after the way back, so it reads the live mark: `front` itself is the value of the pass that asked,
        // and that one still had the page on top.
        .onChange(of: front, initial: true) { _, now in fronts.inFront = now }
        .musicTVReturn(free: { fronts.inFront && at == nil }) { at = start(self.rows) }
        // The first content arrives while the focus can only stand in the bar: it goes to the first tile, once.
        .task(id: First(grid: model.rails.grid.map(\.id), rails: model.rails.rails.count, refreshing: refreshing)) { await gather() }
        .task(id: rows.isEmpty) {
            guard !rows.isEmpty, last == nil, front else { return }
            await TVFocusGuard.firstPass()
            let first = start(rows)
            await swiftlyTakeFocus(free: { at == nil && last == nil }) { at = first }
        }
    }

    private var outdated: Bool { if case .content(_, let outdated) = model.status { outdated } else { false } }

    private var refreshing: Bool { if case .content(let refreshing, _) = model.status { refreshing } else { false } }

    // MARK: The first rows

    private struct First: Equatable {
        let grid: [String]
        let rails: Int
        let refreshing: Bool
    }

    /// **After the launch the rows come once and complete**: with their covers, which otherwise arrived one after the other. When
    /// the system emptied the caches only what was played on this Apple TV is known; the few cards of that wait for the server's
    /// answer too, but not for long.
    private func gather() async {
        guard !whole, !(model.rails.grid.isEmpty && model.rails.rails.isEmpty) else { return }
        if model.rails.rails.isEmpty, model.rails.grid.count < MusicTVSpec.cards, refreshing {
            guard (try? await Task.sleep(for: MusicTVSpec.startWaits)) != nil else { return }
        }
        let scale = UITraitCollection.current.displayScale
        func address(_ entry: MusicTVEntry, _ side: CGFloat) -> URL? { (entry.images ?? entry.mosaic.first)?.tier(pixels: side * scale) }
        let rows = known
        // The large one comes in its own size (`warm` makes small ones); nobody waits for it.
        if let large = rows.first?.entries.first.flatMap({ address($0, MusicTVSpec.heroCover) }) { Task { _ = await ImageCache.shared.load(large) } }
        var covers: [URL] = []
        for row in rows.prefix(2) {
            covers += row.entries.prefix(MusicTVSpec.cards + 1).compactMap { address($0, row.cards ? MusicTVSpec.cardCover : MusicTVSpec.startTile) }
        }
        await ImageCache.shared.warm(covers, limit: MusicTVSpec.startCovers)
        guard !Task.isCancelled else { return }
        whole = true
    }

    // MARK: Rows

    private var rows: [MusicTVRow] { whole ? known : [] }

    private var known: [MusicTVRow] {
        var rails: [MusicTVRow] = []
        for rail in model.rails.rails {
            let entries = rail.tiles.map { tile in
                let entry = MusicTVEntry(tile)
                return entry.isOutside ? entry.lent() : entry   // a new release the library lacks
            }
            guard !entries.isEmpty else { continue }
            rails.append(MusicTVRow(id: "\(rail.kind)", title: Text(verbatim: rail.title), entries: entries,
                                    all: rail.tiles.count > 3 ? Self.all(rail.kind) : nil))   // token-lint: allow as the iPhone's rails
        }
        var rows: [MusicTVRow] = []
        if !model.rails.grid.isEmpty {
            rows.append(MusicTVRow(id: MusicTVRow.grid, title: Text("Weiterhören"), entries: MusicTVEntry.grid(model.rails, most: MusicTVSpec.cards)))
        }
        return rows + rails
    }

    /// Which rails have a longer list: the iPhone's rule (`StartRail`).
    private static func all(_ kind: RailKind) -> MusicRoute? {
        switch kind {
        case .added, .frequent, .playlists, .genres, .mixes, .favouriteAlbums, .unheard: .rail(kind)
        case .genreAlbums(let name): .genre(name: name)
        default: nil
        }
    }

    private func entry(_ mark: Mark, in rows: [MusicTVRow]) -> MusicTVEntry? {
        rows.first { $0.id == mark.row }?.entries.first { $0.id == mark.tile }
    }

    /// Where the focus starts: where it was, as long as that tile is still there, else the very first tile.
    private func start(_ rows: [MusicTVRow]) -> Mark? {
        if let last, entry(last, in: rows) != nil || (last.tile == MusicTVRow.allTile && rows.contains { $0.id == last.row && $0.all != nil }) { return last }
        return rows.first.flatMap { row in row.entries.first.map { Mark(row: row.id, tile: $0.id) } }
    }

    private func list(_ rows: [MusicTVRow]) -> some View {
        let window = Theme.screenHeight - Theme.heroHeight
        return ScrollView(.vertical) {
            VStack(alignment: .leading, spacing: 0) {
                ForEach(rows) { row in
                    // One box: a modifier on the section alone would act on heading and strip each.
                    VStack(alignment: .leading, spacing: 0) {
                        railsSection {
                            SwiftlyRailHeader(title: row.title, titleColor: Theme.font, linkColor: Theme.fontVeryQuiet)
                                .accessibilityAddTraits(.isHeader)
                        } content: {
                            if row.cards { cards(row) } else { tiles(row) }
                        }
                    }
                    .frame(height: row.height, alignment: .topLeading)
                }
            }
            // The last row can stand at the top of the window too.
            .padding(.bottom, max(window - (rows.last?.height ?? 0), 0))
        }
        .scrollTargetBehavior(MusicTVStops(heights: rows.map(\.height)))
        .scrollIndicators(.hidden)
        .defaultFocus($at, start(rows), priority: .userInitiated)
        .frame(height: window)
        .padding(.top, Theme.heroHeight)
        .focusSection()
    }

    private func tiles(_ row: MusicTVRow) -> some View {
        strip(state: Binding(get: { fronts.tile[row.id] }, set: { fronts.tile[row.id] = $0 }), height: MusicTVSpec.railStrip, spacing: MusicTVSpec.startTileGap) {
            ForEach(row.entries) {
                MusicTVTileButton(entry: $0, focus: $at, place: Mark(row: row.id, tile: $0.id), width: MusicTVSpec.startTile)
            }
            if let all = row.all {
                Button { push(all) } label: { MusicTVAllTile(width: MusicTVSpec.startTile) }
                    .buttonStyle(TileStyle())
                    .focused($at, equals: Mark(row: row.id, tile: MusicTVRow.allTile))
            }
        }
    }

    private func cards(_ row: MusicTVRow) -> some View {
        LazyVGrid(columns: Array(repeating: GridItem(.fixed(MusicTVSpec.cardWidth), spacing: MusicTVSpec.cardGap), count: MusicTVSpec.cardColumns),
                  alignment: .leading, spacing: MusicTVSpec.cardRowGap) {
            ForEach(row.entries) { entry in
                let place = Mark(row: row.id, tile: entry.id)
                Button { MusicTVPlay.shared.press(entry, push: push) } label: { MusicTVCard(entry: entry) }
                    .buttonStyle(MusicTVCardStyle())
                    .focused($at, equals: place)
                    .musicTVTileMenu(entry)
                    .musicTVPlayKey(at == place) { MusicTVPlay.shared.play(entry.target, push: push) }
            }
        }
        .padding(.horizontal, Theme.edgePage)
        .padding(.vertical, Theme.railsPadding)   // as the strip of tiles, so both begin at one height under their heading
        .focusSection()
    }
}

/// The tile at the front of each row of Start, by the row's id; deliberately not observed.
@MainActor
private final class MusicTVFronts {
    var tile: [String: String] = [:]
    /// Start is the page in front, right now.
    var inFront = false
}

/// **A card of "Weiterhören"**, the iPhone's: the cover at the left, name and line beside it.
private struct MusicTVCard: View {
    let entry: MusicTVEntry
    @Environment(\.isFocused) private var focused

    var body: some View {
        HStack(spacing: MusicTVSpec.cardWords) {
            MusicTVArt(entry: entry, side: MusicTVSpec.cardCover)
                .clipShape(RoundedRectangle(cornerRadius: entry.isArtist ? MusicTVSpec.cardCover / 2 : SwiftlyTVLook.cardCover, style: .continuous))
            VStack(alignment: .leading, spacing: 0) {
                Text(verbatim: entry.title).font(MusicTVType.cardTitle).foregroundStyle(focused ? Theme.reason : Theme.font)
                if let line = entry.line, !line.isEmpty {
                    Text(verbatim: line).font(MusicTVType.meta).foregroundStyle(focused ? Theme.reason.opacity(MusicTVSpec.tileLineRest) : Theme.fontQuiet)
                }
            }
            .lineLimit(1)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.leading, MusicTVSpec.cardInset)
        .padding(.trailing, MusicTVSpec.cardTrailing)
        .frame(width: MusicTVSpec.cardWidth, height: MusicTVSpec.cardHeight)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: [entry.title, entry.line].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: ", ")))
    }
}

/// The surface of such a card: a quiet white over the page at rest, the focus white with dark words in focus.
struct MusicTVCardStyle: ButtonStyle {  // lint-components: allow tv focus style, package tv mode pending
    func makeBody(configuration: Configuration) -> some View { Face(configuration: configuration) }

    private struct Face: View {
        let configuration: ButtonStyleConfiguration
        @Environment(\.isFocused) private var focused

        var body: some View {
            configuration.label
                .background(focused ? SwiftlyPartsTheme.tvFocusWhite : SwiftlyTokens.Colors.baseWhite.color.opacity(SwiftlyTVLook.cardRest),
                            in: RoundedRectangle(cornerRadius: SwiftlyTVLook.card, style: .continuous))
                .animation(Theme.focusAnimation, value: focused)
        }
    }
}

/// The package's square tile (round for an artist) with Music's picture; also used by "Mehr von".
struct MusicTVTile: View {
    let entry: MusicTVEntry
    var width = MusicTVSpec.tile

    var body: some View {
        // Outside the library: what was asked for, in the same words as on the iPhone; a round picture has no corner for it.
        let status = entry.outsideKey.map { AppCore.shared.session.requests.status(of: $0) }
        SwiftlyTile(mode: entry.isArtist ? .person : .square, size: .tv, title: entry.title, subtitle: entry.line,
                    width: width, look: .musicTile,
                    leadingCorner: entry.isArtist ? nil : status.map { AnyView(MusicTVRequestMark(status: $0)) },
                    accessibilityValue: status.flatMap { RequestMark.word($0) }) {
            MusicTVArt(entry: entry, side: width)
        }
    }
}

/// `RequestMark` at the TV's size: the state's dot and short word, a plus while nothing was asked for.
struct MusicTVRequestMark: View {
    let status: RequestStatus
    /// The core's own words instead of the short one (on the page of the thing).
    var words: String?

    var body: some View {
        let dot = SwiftlyPartsTheme.tvSpaced(SwiftlyTokens.Spacing.xs + 2)
        HStack(spacing: SwiftlyPartsTheme.tvSpaced(SwiftlyTokens.Spacing.xs)) {
            if let word = words ?? RequestMark.word(status) {
                Circle().fill(RequestMark.dot(status)).frame(width: dot, height: dot)
                Text(verbatim: word).partText(SwiftlyPartsTheme.tvType(SwiftlyTokens.TypeScale.captionStrong)).lineLimit(1)
            } else {
                Image(icon: "plus").partFont(SwiftlyPartsTheme.tvType(SwiftlyTokens.TypeScale.captionStrong))
            }
        }
        .modifier(SwiftlyTileBadgePlate(factor: SwiftlyPartsTheme.tvTypeStep))
        .musicParts()
        .padding(SwiftlyPartsTheme.tvSpaced(SwiftlyTokens.Spacing.xs))
    }
}

/// The last tile of a row with a longer list behind it.
struct MusicTVAllTile: View {
    let width: CGFloat

    var body: some View {
        SwiftlyTile(mode: .square, size: .tv, title: String(localized: "Alle"), width: width, look: .musicTile) {
            MusicTVNoCover(side: width, symbol: "chevron.right")
        }
    }
}

// MARK: - The zone at the top

/// **The focused thing, large**: its name and facts at the left, its cover at the right on its own soft colours, which run out
/// into the page like the Player's film picture.
private struct MusicTVHero: View {
    let entry: MusicTVEntry?
    let front: Bool
    @State private var art = MusicTVCover()

    var body: some View {
        ZStack(alignment: .topLeading) {
            MusicTVBackdropTeller(look: .start(tone: tone, wash: art.wash), front: front)
                .frame(width: Theme.screenWidth, height: Theme.screenHeight)
            if let entry {
                Group {
                    picture(entry)
                    words(entry)
                }
                .id(entry.target)
                .transition(.opacity)
            }
        }
        .animation(Theme.motion(SwiftlyMotion.animation(.backdrop)), value: entry?.target)
        .allowsHitTesting(false)
        .accessibilityHidden(true)   // the focused tile already says it
        .task(id: entry?.images ?? entry?.mosaic.first) { await art.load(entry?.images ?? entry?.mosaic.first) }
    }

    private func picture(_ entry: MusicTVEntry) -> some View {
        let art = MusicTVArt(entry: entry, side: MusicTVSpec.heroCover)
        return Group {
            // The shared shadow is made for rounded rectangles; a round picture goes without.
            if entry.isArtist { art.clipShape(Circle()) } else {
                art.clipShape(RoundedRectangle(cornerRadius: SwiftlyTVLook.sleeve, style: .continuous)).softShadow(corner: SwiftlyTVLook.sleeve)
            }
        }
        .padding(.leading, MusicTVSpec.heroCoverLeading)
        .padding(.top, MusicTVSpec.heroCoverTop)
    }

    @ViewBuilder private func words(_ entry: MusicTVEntry) -> some View {
        Text(verbatim: entry.title)
            .font(Theme.titleHero)
            .foregroundStyle(Theme.font)
            .lineLimit(1)
            .frame(width: Theme.detailWidth, height: Theme.titleSlot, alignment: .leading)
            .padding(.leading, Theme.edgePage)
            .padding(.top, Theme.contentTop)
        Text(verbatim: entry.facts)
            .font(MusicTVType.meta)
            .foregroundStyle(Theme.fontQuiet)
            .lineLimit(1)
            .frame(width: Theme.detailWidth, alignment: .leading)
            .padding(.leading, Theme.edgePage)
            .padding(.top, MusicTVSpec.heroMetaTop)
    }

    private var tone: Color {
        if entry?.isFavourites == true { return MusicTVTone.dark(LibraryMetric.heartColors[1], value: MusicTVSpec.toneValue) }
        return MusicTVTone.color(entry?.tintKey, value: MusicTVSpec.toneValue)
    }
}

/// Before the first answer: the shape of the zone and the first row, nothing to focus.
private struct MusicTVStartPlaceholder: View {
    var body: some View {
        MusicTVLate {
            ZStack(alignment: .topLeading) {
                MusicTVWaitBar(MusicTVSpec.startTitleBar).padding(.top, MusicTVSpec.startTitleTop)
                MusicTVWaitBar(MusicTVSpec.startMetaBar).padding(.top, MusicTVSpec.startMetaTop)
                SwiftlySkeleton(corner: SwiftlyTVLook.sleeve)
                    .frame(width: MusicTVSpec.heroCover, height: MusicTVSpec.heroCover)
                    .padding(.leading, MusicTVSpec.heroCoverLeading - Theme.edgePage)
                    .padding(.top, MusicTVSpec.heroCoverTop)
                MusicTVWaitBar(MusicTVSpec.startHeadingBar).padding(.top, MusicTVSpec.startHeadingTop)
                VStack(spacing: MusicTVSpec.cardRowGap) {
                    ForEach(0 ..< MusicTVSpec.cards / MusicTVSpec.cardColumns, id: \.self) { _ in
                        HStack(spacing: MusicTVSpec.cardGap) {
                            ForEach(0 ..< MusicTVSpec.cardColumns, id: \.self) { _ in
                                SwiftlySkeleton(corner: SwiftlyTVLook.card).frame(width: MusicTVSpec.cardWidth, height: MusicTVSpec.cardHeight)
                            }
                        }
                    }
                }
                .fixedSize()
                .padding(.top, MusicTVSpec.firstPictureTop)
                MusicTVWaitBar(MusicTVSpec.startHeadingBar).padding(.top, MusicTVSpec.startHeadingTop + MusicTVSpec.cardsBlock)
            }
            .padding(.leading, Theme.edgePage)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("Lädt"))
    }
}
