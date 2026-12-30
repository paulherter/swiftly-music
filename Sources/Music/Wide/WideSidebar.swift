import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

/// What stands over the library. The search has its field at the top of every page.
enum WidePlace: Hashable, CaseIterable {
    case start

    var title: Text { Text("Start") }

    @MainActor
    func glyph(selected: Bool) -> Image {
        Region.start.tabAsset(selected: selected).map { Image($0) } ?? Image(icon: Region.start.symbol, size: SwiftlyPartsTheme.iconGlyph)
    }

    var identifier: String { "sidebar-start" }
}

/// **The sidebar's own library**: a second model beside the one of the library page. Capsule and order live in the model, so
/// neither ever changes the other's.
@MainActor
@Observable
final class WideLibrary {
    private(set) var model: LibraryModel?
    @ObservationIgnored private var account: String?

    /// Loads for `account` and follows the model until the task ends.
    func run(account: String?) async {
        let session = AppCore.shared.session
        guard account != nil, let player = session.player else { model = nil; return }
        if model == nil || self.account != account {
            let language = Locale.current.language.languageCode?.identifier ?? "en"
            let made = LibraryModel(vm: session.core.libraryVm(locale: language, player: player.vm))
            made.setOnline(session.online)
            await made.start()
            #if DEBUG
            // Proof run (`-MusicProofSidebar albums|artists|songs|playlists`): that capsule of the sidebar.
            if let name = UserDefaults.standard.string(forKey: "MusicProofSidebar") {
                made.choose(["albums": .albums, "artists": .artists, "songs": .songs][name] ?? .playlists)
            }
            #endif
            guard !Task.isCancelled else { return }
            self.account = account
            model = made
        }
        await model?.observe()
    }
}

/// **The sidebar**: the Player's own part (`SwiftlyTabBar(.sidebar)`) with Start, below it the library itself.
struct WideSidebar: View {
    let selected: WidePlace?
    /// The page that stands, if it is one a row of the library opens.
    let shown: MusicRoute?
    /// The page of the whole library stands.
    let overview: Bool
    let now: NowPlayingSource?
    let library: WideLibrary
    /// The system's room at the top (status bar, title bar): the first row stands at one height from the edge.
    let safeTop: CGFloat
    /// What the player covers of the list.
    let bottom: CGFloat
    let choose: (WidePlace) -> Void
    let openLibrary: () -> Void
    let open: (MusicRoute) -> Void

    static let firstRow: CGFloat = WideMetric.desktop ? 48 : 64   // token-lint: allow template: first row under the top edge

    var body: some View {
        SwiftlyTabBar(.sidebar,
                      sections: [SwiftlyTabSection(items: WidePlace.allCases.map { place in
                          SwiftlyTabItem(id: place, title: place.title, glyph: place.glyph(selected: place == selected), identifier: place.identifier)
                      })],
                      selected: selected,
                      look: SwiftlyTabLook(accent: Theme.accent, idle: Theme.fontQuiet, ground: Theme.reason, line: Theme.line),
                      topInset: max(Self.firstRow - safeTop, 0), width: WideMetric.sidebar,
                      below: AnyView(below)) { choose($0) }
            .ignoresSafeArea(.keyboard)
    }

    @ViewBuilder private var below: some View {
        if let model = library.model {
            WideSidebarLibrary(now: now, shown: shown, overview: overview, model: model, bottom: bottom, openAll: openLibrary)
                // The menus of the rows open their pages as the rows do.
                .musicWays(push: { open($0) })
                .environment(\.wide, true)
                .background(WideLibraryFollow(model: model))
                .layoutPriority(1)
        }
    }
}

/// The session tells only its own library model about the network and "Nur Heruntergeladenes"; this one hears it here.
private struct WideLibraryFollow: View {
    let model: LibraryModel
    private let session = AppCore.shared.session

    var body: some View {
        Color.clear
            .onChange(of: session.online) { _, online in model.setOnline(online) }
            .onChange(of: session.settings.part.downloadedOnly) { model.downloadedOnlyChanged() }
            .accessibilityHidden(true)
    }
}

/// **"Bibliothek" as on the phone**: the order in its heading, the capsules, then one list. Lieblingssongs and Geladen lead it,
/// playlists, albums and artists follow in the order chosen. Reads what plays in a body of its own.
private struct WideSidebarLibrary: View {
    let now: NowPlayingSource?
    let shown: MusicRoute?
    let overview: Bool
    let model: LibraryModel
    let bottom: CGFloat
    let openAll: () -> Void
    @Environment(\.musicPush) private var open
    @State private var sortPlace = WideMenuPlace()

    /// The chosen row is as wide as the chosen place above it.
    private static let side = SwiftlyTokens.Spacing.md
    private static let tool: CGFloat = 18        // token-lint: allow glyph beside a heading
    /// The core's name for Lieblingssongs as the source of a queue.
    private static let favourites = "favourites"

    var body: some View {
        let view = WorstCase.library(model.view)
        // The whole library is empty, not just one capsule: neither capsules nor empty Lieblingssongs.
        let nothing = view.selected == nil && Self.isBare(view.screen)
        VStack(alignment: .leading, spacing: 0) {
            heading(view)
            if !nothing { filters(view) }
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    if let note = view.note { words(note) }
                    ForEach(view.pinned.filter { !nothing || $0.kind != .favourites }, id: \.kind) { pinnedRow($0) }
                    content(view)
                }
                .padding(.horizontal, Self.side)
                .padding(.bottom, SwiftlyTokens.Spacing.xl + bottom)
            }
            .scrollIndicators(.hidden)
            // The rows run out above the player that lies over the sidebar's foot.
            .mask {
                VStack(spacing: 0) {
                    Color.black   // token-lint: allow soft edge mask
                    LinearGradient(colors: [.black, .clear], startPoint: .top, endPoint: .bottom)   // token-lint: allow soft edge mask
                        .frame(height: bottom > 0 ? SwiftlyTokens.Spacing.xl : 0)
                    Color.clear.frame(height: max(bottom - SwiftlyTokens.Spacing.sm, 0))
                }
            }
            .modifier(WideScrollCalm())
            // Another list or order starts at its top.
            .id("\(String(describing: view.selected)) \(view.sort)")
        }
    }

    // MARK: Head

    private func heading(_ view: LibraryView) -> some View {
        HStack(spacing: 0) {
            Button(action: openAll) {
                Text("Bibliothek")
                    .growing(Theme.listTitleStep)
                    .foregroundStyle(overview ? Theme.font : Theme.fontQuiet)
                    .lineLimit(1)
                    .padding(.horizontal, SwiftlyTokens.Spacing.sm)
                    .frame(maxWidth: .infinity, minHeight: SwiftlyTokens.Size.controlHeight, alignment: .leading)
                    .contentShape(Rectangle())
            }
            .buttonStyle(SwiftlyTabRowStyle(hover: WideMetric.desktop))
            .accessibilityAddTraits(overview ? [.isHeader, .isSelected] : .isHeader)
            .accessibilityIdentifier("sidebar-library")
            let choices = view.sortChoices
            if choices.count > 1, !Self.isBare(view.screen) {
                tool("arrow.up.arrow.down", label: Text(verbatim: String(localized: "Sortieren") + ": " + view.sortLabel)) {
                    WideMenus.choices(choices.map { .init(label: $0.label, selected: $0.selected) }, at: sortPlace.frame) { model.setSort(choices[$0].sort) }
                }
                .wideMenuPlace(sortPlace)
            }
            if !view.deviceOnly {
                tool("plus", label: Text("Neue Playlist")) {
                    WideNameState.shared.ask(title: String(localized: "Neue Playlist"), button: String(localized: "Anlegen")) {
                        AppCore.shared.session.playlistEditModel().create(name: $0)
                    }
                }
            }
        }
        .padding(.horizontal, Self.side)
        .padding(.top, SwiftlyTokens.Spacing.md)
    }

    /// The songs are a page, not a list of covers.
    private func filters(_ view: LibraryView) -> some View {
        WideCapsules(capsules: view.capsules.filter { $0.capsule != .songs }, margin: Self.side + SwiftlyTokens.Spacing.sm) { model.toggle($0) }
        .frame(height: SwiftlyTokens.Size.controlHeight)
        .padding(.bottom, SwiftlyTokens.Spacing.xs)
    }

    private func tool(_ symbol: String, label: Text, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(icon: symbol, size: Self.tool)
                .font(.app(size: Self.tool))
                .foregroundStyle(Theme.fontQuiet)
                .frame(width: SwiftlyTokens.Size.controlHeight, height: SwiftlyTokens.Size.controlHeight)
                .contentShape(Rectangle())
        }
        .buttonStyle(Theme.PressButton())
        .accessibilityLabel(label)
    }

    // MARK: List

    @ViewBuilder private func content(_ view: LibraryView) -> some View {
        switch view.screen {
        case .loading:
            WideSidebarShapes(round: view.selected == .artists)
        case .loaded(let rows, let end, _):
            let last = Set(rows.suffix(30).map(\.key))   // token-lint: allow paging window, as Bibliothek
            ForEach(rows, id: \.key) { row in
                let stands = row.route != nil && row.route == shown
                let marked = plays(row)
                let reachable = AppCore.shared.session.online || row.downloaded || view.deviceOnly
                // Equal rows are left alone: every page that arrives hands over the whole list again.
                StableRow(row: row, extra: AnyHashable([stands, marked, reachable])) { row in
                    libraryRow(row, stands: stands, marked: marked, reachable: reachable)
                }
                .equatable()
                .onAppear { if end.wantsMore, last.contains(row.key) { model.loadMore() } }
            }
            MusicListEnd(end: end, retry: model.retryMore, more: model.loadMore, look: MusicPartsA.statusLook)
        case .empty(let title):
            words(title)
        case .offline(let title, let retry):
            words(OfflineWords.title(title))
            again(retry)
        case .failed(_, let retry):
            words(String(localized: "Server ist abgetaucht"))
            again(retry)
        }
    }

    private func pinnedRow(_ pinned: PinnedView) -> some View {
        let heart = pinned.kind == .favourites
        let route: MusicRoute = heart ? .favourites : .downloaded
        return WideLibraryRow(title: pinned.title, line: pinned.line, spoken: nil, marked: heart && playing(.playlist, Self.favourites), stands: shown == route,
                              reachable: true, action: { open(route) }) {
            if heart { HeartCover(side: WideMetric.playlistCover) } else {
                Theme.area
                    .frame(width: WideMetric.playlistCover, height: WideMetric.playlistCover)
                    .overlay { Image(icon: "arrow.down", size: Self.tool).font(.app(size: Self.tool)).foregroundStyle(Theme.font) }
            }
        }
    }

    @ViewBuilder
    private func libraryRow(_ row: EntityRow, stands: Bool, marked: Bool, reachable: Bool) -> some View {
        let face = WideLibraryRow(title: row.title, line: row.line, spoken: row.spoken, marked: marked, stands: stands, reachable: reachable, round: row.kind == .artist,
                                  action: { tap(row) }) {
            CoverImage(urls: row.images, tintKey: row.tintKey, side: WideMetric.playlistCover, symbol: row.fallbackSymbol)
        }
        if row.kind == .song {
            face.songMenu(model.wideActions(row, push: open), grouped: true)
        } else {
            face.collectionMenu(row.route, shape: .small, place: "sidebar", editName: row.kind == .playlist ? row.title : nil, download: row.download,
                                favourite: row.favourite, artistID: row.kind == .album ? row.artistId : nil)
        }
    }

    private func tap(_ row: EntityRow) {
        if let route = row.route { open(route); return }
        model.playSong(id: row.id)
        AppCore.shared.session.recentChanged()
    }

    // MARK: What plays

    /// The row the music comes from; a song: the one that plays.
    private func plays(_ row: EntityRow) -> Bool {
        switch row.kind {
        case .song: now?.id == row.id
        case .album: playing(.album, row.id)
        case .artist: playing(.artist, row.id)
        case .playlist: playing(.playlist, row.id)
        }
    }

    private func playing(_ kind: CollectionKind, _ id: String) -> Bool {
        guard let source = now?.context?.reference else { return false }
        return source.kind == kind && source.id == id
    }

    // MARK: Words

    private func words(_ text: String) -> some View {
        Text(verbatim: text)
            .growing(Theme.captionDefaultStep)
            .foregroundStyle(Theme.fontQuiet)
            .fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, SwiftlyTokens.Spacing.sm)
            .padding(.vertical, SwiftlyTokens.Spacing.sm)
    }

    private func again(_ title: String) -> some View {
        Button(action: model.retry) {
            Text(verbatim: title)
                .growing(Theme.listTitleStep)
                .foregroundStyle(Theme.font)
                .padding(.horizontal, SwiftlyTokens.Spacing.sm)
                .frame(minHeight: SwiftlyTokens.Size.controlHeight)
                .contentShape(Rectangle())
        }
        .buttonStyle(Theme.PressButton())
    }

    private static func isBare(_ screen: LibraryScreen) -> Bool {
        if case .empty = screen { true } else { false }
    }
}

/// **The library's filters in the width they get.** With long words they scroll,
/// and a mouse cannot swipe: where more of them stand past an edge, an arrow there leads to them.
struct WideCapsules: View {
    let capsules: [CapsuleChip]
    let margin: CGFloat
    let tap: (LibraryCapsule) -> Void
    @State private var past = Past(before: false, after: false)

    private struct Past: Equatable { let before: Bool; let after: Bool }
    /// The capsules run out softly under the arrow.
    private static let runOut: CGFloat = 44   // token-lint: allow soft edge of the capsules, as wide as the arrow's field
    private static let arrow: CGFloat = 14    // token-lint: allow arrow at the edge of the capsules

    var body: some View {
        ScrollViewReader { proxy in
            ChipRow(items: capsules.map { ($0.capsule, $0.label, $0.selected) }, tap: tap, margin: margin)
                .onScrollGeometryChange(for: Past.self) { scroll in
                    Past(before: scroll.contentOffset.x > 1, after: scroll.contentOffset.x + scroll.containerSize.width < scroll.contentSize.width - 1)
                } action: { _, now in past = now }
                .mask {
                    HStack(spacing: 0) {
                        edge(past.before, from: .trailing)
                        Color.black   // token-lint: allow soft edge mask
                        edge(past.after, from: .leading)
                    }
                    .padding(.vertical, -SwiftlyTokens.Spacing.sm)
                }
                .overlay(alignment: .leading) { if past.before { arrow("chevron.left") { go(proxy, to: capsules.first, .leading) } } }
                .overlay(alignment: .trailing) { if past.after { arrow("chevron.right") { go(proxy, to: capsules.last, .trailing) } } }
        }
    }

    @ViewBuilder private func edge(_ on: Bool, from side: UnitPoint) -> some View {
        if on {
            LinearGradient(stops: [.init(color: .black, location: 0), .init(color: .clear, location: 0.6)],   // token-lint: allow soft edge mask
                           startPoint: side, endPoint: side == .leading ? .trailing : .leading)
                .frame(width: Self.runOut)
        }
    }

    private func arrow(_ symbol: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(icon: symbol, size: Self.arrow)
                .font(.app(size: Self.arrow))
                .foregroundStyle(Theme.font)
                .frame(width: Self.runOut / 2, height: SwiftlyTokens.Size.controlHeight)
                .contentShape(Rectangle())
        }
        .buttonStyle(Theme.PressButton())
        .accessibilityHidden(true)   // VoiceOver and the keyboard walk through the capsules themselves
    }

    private func go(_ proxy: ScrollViewProxy, to chip: CapsuleChip?, _ anchor: UnitPoint) {
        guard let chip else { return }
        withAnimation(Theme.motionReduced ? nil : SwiftlyMotion.standard) { proxy.scrollTo(chip.capsule, anchor: anchor) }
    }
}

/// Rows in the shape of the list while it loads.
private struct WideSidebarShapes: View {
    let round: Bool

    var body: some View {
        let side = WideMetric.playlistCover
        VStack(spacing: 0) {
            ForEach(0 ..< 6, id: \.self) { _ in   // token-lint: allow count
                HStack(spacing: SwiftlyTokens.Spacing.md) {
                    SwiftlySkeleton(corner: round ? side / 2 : SwiftlyTokens.Radius.small, fill: Theme.area).frame(width: side, height: side)
                    SwiftlySkeletonBar(width: 110, height: 12, fill: Theme.area)   // token-lint: allow placeholder title
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, SwiftlyTokens.Spacing.sm)
                .frame(height: WideMetric.libraryRow)
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("Lädt"))
    }
}

/// One row of the library: cover, name and quiet line; the one that plays in the accent with the running mark.
private struct WideLibraryRow<Cover: View>: View {
    let title: String
    let line: String?
    /// What VoiceOver says; `nil`: title and line.
    let spoken: String?
    let marked: Bool
    /// Its page stands: the row has the surface of a chosen place.
    let stands: Bool
    /// Without a network a row that is not on the device stands dimmed.
    let reachable: Bool
    /// An artist's picture.
    var round = false
    let action: () -> Void
    @ViewBuilder let picture: () -> Cover

    private static var mark: CGFloat { 16 }     // token-lint: allow template: running mark

    var body: some View {
        Button(action: action) {
            HStack(spacing: SwiftlyTokens.Spacing.md) {
                picture()
                    .clipShape(RoundedRectangle(cornerRadius: round ? WideMetric.playlistCover / 2 : SwiftlyTokens.Radius.small, style: .continuous))
                VStack(alignment: .leading, spacing: 0) {
                    Text(verbatim: title)
                        .growing(Theme.listTitleStep)
                        .foregroundStyle(marked ? Theme.accent : Theme.font)
                    if let line {
                        Text(verbatim: line)
                            .growing(Theme.captionDefaultStep)
                            .foregroundStyle(Theme.fontQuiet)
                    }
                }
                .lineLimit(1)
                .padding(.vertical, SwiftlyTokens.Spacing.xs)   // keeps two names apart once large text fills the row
                Spacer(minLength: 0)
                if marked {
                    MusicPlayingBars(size: Self.mark)
                        .foregroundStyle(Theme.accent)
                }
            }
            .padding(.horizontal, SwiftlyTokens.Spacing.sm)
            .frame(minHeight: WideMetric.libraryRow)
            .background(stands ? SwiftlyTokens.Colors.surfaceSelected.color : .clear, in: RoundedRectangle(cornerRadius: SwiftlyCorner.sideRow, style: .continuous))
            .contentShape(Rectangle())
            .opacity(reachable ? 1 : SwiftlyTokens.State.disabledOpacity)
        }
        .buttonStyle(SwiftlyTabRowStyle(hover: WideMetric.desktop))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: spoken ?? [title, line].compactMap { $0 }.joined(separator: ", ")))
        .accessibilityAddTraits(stands ? [.isButton, .isSelected] : .isButton)
        .accessibilityValue(marked ? Text("Läuft gerade") : Text(verbatim: ""))
        .accessibilityAction { action() }
    }
}
