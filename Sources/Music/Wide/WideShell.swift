import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

/// **Swiftly Music on iPad and Mac**: the sidebar on the left, the page with search field and profile picture beside it, the
/// floating player at the bottom, and on the Mac the column with song, lyrics and queue at the right edge.
///
/// The root (`MusicRoot`) keeps the state, the sheets and the keys; this view only lays the wide window out. The three places
/// are the phone's, each with its own stack; the sidebar holds the library itself, a row opens its page on the stack that stands.
struct WideShell: View {
    let now: NowPlayingSource?
    @Bindable var sheet: SheetState
    @Binding var selection: Region
    @Binding var startPath: [MusicRoute]
    @Binding var libraryPath: [MusicRoute]
    @Binding var searchPath: [MusicRoute]
    /// Raised to scroll the shown root to its top.
    @Binding var tabAgain: Int
    let input: MusicSearchInput
    let openSettings: @MainActor () -> Void
    /// The settings' window while it stands (Mac): over the whole app.
    let settings: AnyView?
    let select: @MainActor (SelectionRequest) -> Void
    let keys: AnyView
    let clock: @MainActor () async -> Void

    private let session = AppCore.shared.session
    @State private var visited: Set<Region> = [.start]
    /// What the Mac's column shows; it stays from one start to the next.
    @AppStorage("wideColumnPane") private var pane: WidePane = .song
    /// The column lies over the page (a window too narrow for three columns).
    @State private var columnUp = false
    @State private var sidebarOver = false
    @State private var library = WideLibrary()
    /// Where the way back from the search's root leads.
    @State private var beforeSearch: Region = .start
    /// The colour behind the pages.
    @State private var grounds = WideGrounds()
    @Namespace private var playerZoom
    @State private var loudness = WideVolumeHover()
    /// The window's own room at the bottom, without the keyboard; `nil` until the first layout has told it.
    @State private var rest: CGFloat?
    @Environment(\.musicPush) private var push

    private var account: String? { session.accounts.rows.first(where: \.active)?.key }
    private static var move: Animation { Theme.motionReduced ? SwiftlyMotion.reducedFade : SwiftlyMotion.standard }

    var body: some View {
        GeometryReader { proxy in
            let insets = proxy.safeAreaInsets
            // The column is always there; it only waits for the first song.
            let layout = WideLayout(width: proxy.size.width, column: now != nil)
            ZStack(alignment: .topLeading) {
                Theme.reason.ignoresSafeArea()
                HStack(spacing: 0) {
                    if !layout.sidebarFolded {
                        sidebar(insets, layout).transition(Self.edge(.leading))
                    }
                    page(layout, insets: insets)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
                if let now, layout.columnBeside { column(now, layout, insets: insets).transition(.opacity) }
                if let now, layout.columnOver, columnUp {
                    over(alignment: .trailing, close: { showColumn(false) }) { column(now, layout, insets: insets) }
                }
                // Over a column that lies on the page: its button closes it again.
                floating(layout, under: WideMetric.desktop ? 0 : under(insets), rides: !WideMetric.desktop && selection == .search).zIndex(1.5)
                if layout.sidebarFolded, sidebarOver {
                    over(alignment: .leading, close: { showSidebar(false) }) { sidebar(insets, layout) }
                }
                if let settings { settings.transition(WideWindowRise()).zIndex(2.5) }
                WideNameHost(awake: !sheet.stage).zIndex(2)
                if WideMetric.desktop { WideSettingsWindows().zIndex(4) }
                WideMenuHost(awake: !sheet.stage).zIndex(3)
            }
            .animation(SwiftlyMotion.animation(.menu, reduceMotion: Theme.motionReduced, exit: settings == nil), value: settings == nil)
            .onChange(of: layout.sidebarFolded) { _, folded in if !folded { sidebarOver = false } }
            .onChange(of: layout.columnOver) { _, over in if !over { columnUp = false } }
            .modifier(WidePlayerCover(sheet: sheet, now: now, namespace: playerZoom,
                                      window: CGSize(width: proxy.size.width + insets.leading + insets.trailing,
                                                     height: proxy.size.height + insets.top + insets.bottom), keys: keys))
            .modifier(WideClock(sheet: sheet, bar: now != nil && !layout.bar.capsule, clock: clock))
        }
        // Told by the layout, never asked of the window while the view is built: that lays the window out from inside its own first
        // layout, and the shell then never drew a change again (every tap on the iPad after a start with a kept account).
        .background {
            Color.clear
                .onGeometryChange(for: CGFloat.self) { $0.safeAreaInsets.bottom } action: { rest = $0 }
                .ignoresSafeArea(.keyboard, edges: .bottom)
        }
        .onChange(of: WideStandsOn(place: selection, path: path(selection).wrappedValue), initial: true) { _, now in
            grounds.stand(now.place, now.path)
        }
        .onChange(of: selection, initial: true) { old, place in
            visited.insert(place)
            if place == .search, old != .search { beforeSearch = old }
            AlbumOpen.cancelAll()   // a single still loading must not play or push into the place the user left
        }
        .task(id: account) { await library.run(account: account) }
        #if DEBUG
        .task {
            // `-WideScript 1` with `-MusicHitchLog 1`: opens and closes pages, then the column; every way is a window of its own.
            guard UserDefaults.standard.bool(forKey: "WideScript") else { return }
            try? await Task.sleep(for: .seconds(14))   // `-MusicProofStart play2` has a song running by then
            @MainActor func step(_ name: String, _ work: () -> Void) async {
                MusicHitchLog.mark(name); work(); try? await Task.sleep(for: .milliseconds(600))
                MusicHitchLog.mark("still"); try? await Task.sleep(for: .milliseconds(900))
            }
            startPath = []; selection = .start
            try? await Task.sleep(for: .seconds(2))
            let routes = session.start.rails.rails.flatMap(\.tiles).compactMap(\.route).filter(\.zooms)
            for route in routes.prefix(6) {
                await step("open") { push(route) }
                await step("close") { pop($startPath) }
            }
            for shown in [WidePane.lyrics, .queue, .song] { await step("column") { pane = shown } }
            MusicHitchLog.mark("end")
        }
        .task {
            // Proof run (`-MusicProofSheet player|lyrics|queue`): the iPad's big player, on the Mac the column.
            if UserDefaults.standard.string(forKey: "MusicProofRoute") == "downloaded" {
                try? await Task.sleep(for: .seconds(4))
                openPage(.downloaded)
            }
            guard let which = UserDefaults.standard.string(forKey: "MusicProofSheet") else { return }
            try? await Task.sleep(for: .seconds(9))
            let shown: WidePane? = which == "lyrics" ? .lyrics : which == "queue" ? .queue : nil
            if WideMetric.desktop { pane = shown ?? .song; showColumn(true); return }
            sheet.send(.open)
            if let shown { sheet.send(.pane(shown == .lyrics ? .lyrics : .queue)) }
        }
        #endif
    }

    /// Sliding in from an edge; under Reduce Motion it only fades.
    private static func edge(_ edge: Edge) -> AnyTransition { Theme.motionReduced ? .opacity : .move(edge: edge) }

    /// Something that lies over the page: a click beside it or Escape closes it.
    @ViewBuilder
    private func over<Content: View>(alignment: Alignment, close: @escaping () -> Void, @ViewBuilder content: () -> Content) -> some View {
        SwiftlyTokens.Colors.surfaceOverlay.color
            .ignoresSafeArea()
            .contentShape(Rectangle())
            .onTapGesture(perform: close)
            .accessibilityElement()
            .accessibilityLabel(Text("Schließen"))
            .accessibilityAddTraits(.isButton)
            .accessibilityAction { close() }
            .transition(.opacity)
            .zIndex(1)
        content()
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: alignment)
            .swiftlyEscapeLayer(close)
            .transition(Self.edge(alignment == .leading ? .leading : .trailing))
            .zIndex(1)
    }

    // MARK: Sidebar

    private func sidebar(_ insets: EdgeInsets, _ layout: WideLayout) -> some View {
        WideSidebarHost(selection: selection, startPath: startPath, libraryPath: libraryPath, searchPath: searchPath, now: now, library: library,
                        safeTop: insets.top, bottom: now != nil ? Self.barRoom(layout) : 0, choose: choose, openLibrary: openLibrary, open: openPage)
            .frame(width: WideMetric.sidebar)
    }

    private func showSidebar(_ on: Bool) { withAnimation(Self.move) { sidebarOver = on } }

    private func choose(_ place: WidePlace, chosen: Bool) {
        if sidebarOver { showSidebar(false) }
        // Again on the row of the page that stands: it goes to its top.
        if chosen { tabAgain += 1; return }
        startPath = []
        selection = .start
    }

    /// The whole library side by side, with the capsule it was left on; again on it: to its top.
    private func openLibrary() {
        if sidebarOver { showSidebar(false) }
        if selection == .library, libraryPath.isEmpty { tabAgain += 1; return }
        libraryPath = []
        selection = .library
    }

    /// A row of the sidebar takes the place of the pages that stood on the shown root.
    private func openPage(_ route: MusicRoute) {
        if sidebarOver { showSidebar(false) }
        guard path(selection).wrappedValue != [route] else { return }
        let path = path(selection)
        WideAhead.shared.open(route) { path.wrappedValue = [route] }
    }

    // MARK: Column

    /// What the player takes at the window's lower edge, its margin included.
    private static func barRoom(_ layout: WideLayout) -> CGFloat {
        (layout.bar.capsule ? SwiftlyMiniTheme.height : WideMetric.bar) + WideMetric.barBottom
    }

    private func column(_ now: NowPlayingSource, _ layout: WideLayout, insets: EdgeInsets) -> some View {
        WideSideColumn(now: now, pane: $pane, over: layout.columnOver)
            .padding(.top, max(WideMetric.topRoom - insets.top, 0))
            .padding(.bottom, max(Self.barRoom(layout) + WideMetric.margin - insets.bottom, 0))
            .padding(.trailing, WideMetric.margin)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .trailing)
    }

    private func showColumn(_ on: Bool) { withAnimation(Self.move) { columnUp = on } }

    // MARK: Page

    /// What the system keeps free at the bottom: the home bar, or the keyboard, over which the player keeps its whole gap.
    private func under(_ insets: EdgeInsets) -> CGFloat {
        let rest = rest ?? insets.bottom
        return selection == .search && insets.bottom > rest + 1 ? 0 : min(insets.bottom, rest)
    }

    private func page(_ layout: WideLayout, insets: EdgeInsets) -> some View {
        // The search rides on the keyboard with its floating player; every other page stays where it is.
        let rides = selection == .search
        let under = under(insets)
        let clearance = now == nil ? WideMetric.clearance
            : max(Self.barRoom(layout) + WideMetric.clearance - under, 0)
        // The ground runs on behind the column, the page ends before it.
        let beside = layout.columnBeside ? WideMetric.columnRoom : 0
        return ZStack(alignment: .top) {
            WideGroundView(grounds: grounds)
            ZStack(alignment: .top) {
                ForEach([Region.start, .library, .search].filter { visited.contains($0) || $0 == selection }) { place in
                    let elsewhere = place != selection
                    stack(place, insets: insets, clearance: clearance)
                        .environment(\.sectionActive, !elsewhere)
                        .opacity(elsewhere ? 0 : 1)
                        .allowsHitTesting(!elsewhere)
                        .accessibilityHidden(elsewhere)
                        .transformEnvironment(\.swiftlyLoopsStopped) { $0 = $0 || elsewhere }
                }
            }
            .padding(.trailing, beside)
        }
        .overlay(alignment: .bottom) {
            if now != nil { WideFade(edge: .bottom).ignoresSafeArea(rides ? .container : .all, edges: .bottom) }
        }
        .overlay(alignment: .top) { WideTopDarkHost(grounds: grounds) }
        .overlay(alignment: .top) {
            WideTopRow(input: input, sidebar: layout.sidebarFolded ? { showSidebar(true) } : nil, back: back,
                       search: search, submit: { session.searchModel().submit() })
                // The Mac's stands in the strip of the title bar.
                .padding(.top, WideMetric.desktop ? WideMetric.rowTop - insets.top : max(WideMetric.rowTop - insets.top, 0))
        }
    }

    /// The player with what is said over it, over the whole window.
    private func floating(_ layout: WideLayout, under: CGFloat, rides: Bool) -> some View {
        VStack(spacing: SwiftlyTokens.Spacing.lg) {
            if !sheet.stage { WideNotes(now: now) }
            WideArrival(push: push)
            if let now {
                player(now, layout)
                    .transition(Theme.motionReduced ? .opacity : .opacity.combined(with: .move(edge: .bottom)))
            }
        }
        .animation(Self.move, value: now == nil)
        .padding(.bottom, max(WideMetric.barBottom - under, 0))
        .modifier(WideAwayWhileEditing())
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottom)
        .ignoresSafeArea(rides ? [] : .keyboard, edges: .bottom)
    }

    private func player(_ now: NowPlayingSource, _ layout: WideLayout) -> some View {
        WidePlayerSlot(now: now, sheet: sheet, layout: layout, shown: layout.columnBeside || columnUp ? pane : nil, loudness: loudness,
                       open: {
                           if !WideMetric.desktop { sheet.send(.open) } else if let album = now.albumId { push(.album(id: album)) }
                       },
                       toggle: { choose($0, layout) },
                       capsule: { showColumn(!columnUp) }, push: push)
            .modifier(WideCoverSource(space: playerZoom, capsule: layout.bar.capsule))
            .overlay(alignment: .topTrailing) { WideVolumeOver(remote: now.device != nil, rules: layout.bar, hover: loudness) }
    }

    /// Lyrics or queue in the player. The column shows it, and the song again on the second click; where it lies over the page the
    /// second click takes it away. The iPad without a column has both in its big player.
    private func choose(_ wanted: WidePane, _ layout: WideLayout) {
        if layout.columnBeside {
            pane = pane == wanted ? .song : wanted
        } else if layout.columnOver {
            let again = columnUp && pane == wanted
            if !again { pane = wanted }
            showColumn(!again)
        } else {
            sheet.send(.open)
            if sheet.pane != (wanted == .lyrics ? .lyrics : .queue) { sheet.send(.pane(wanted == .lyrics ? .lyrics : .queue)) }
        }
    }

    // MARK: Ways

    private func path(_ place: Region) -> Binding<[MusicRoute]> {
        switch place {
        case .start: $startPath
        case .library: $libraryPath
        case .search: $searchPath
        }
    }

    private func pop(_ path: Binding<[MusicRoute]>) {
        if !path.wrappedValue.isEmpty { path.wrappedValue.removeLast() }
    }

    /// The way back in the top row: the page on top, or out of the search; nothing at another root.
    private var back: (() -> Void)? {
        let path = path(selection)
        if !path.wrappedValue.isEmpty { return { pop(path) } }
        guard selection == .search else { return nil }
        return leaveSearch
    }

    private func leaveSearch() {
        input.text = ""
        input.focused = false
        selection = beforeSearch
    }

    private func search() {
        if sidebarOver { showSidebar(false) }
        searchPath = []
        selection = .search
    }

    // MARK: Pages

    private func stack(_ place: Region, insets: EdgeInsets, clearance: CGFloat) -> some View {
        let path = path(place)
        return NavigationStack(path: path) {
            root(place, clearance: clearance)
                .modifier(WideSnow())
                .modifier(WideTopRoom(safe: insets.top))
                .background(NavTransitWatch(place: place))
                .background(WideSwipeBack { pop(path) })
                .sectionWithPull()
                .wideStands(place, nil, on: grounds)
                .toolbar(.hidden, for: .navigationBar)   // lint-frame: allow the root's bar, as MusicRoot's stacks
                .navigationDestination(for: MusicRoute.self) { route in
                    destination(route, path: path, clearance: clearance)
                        .modifier(WideTopRoom(safe: insets.top))
                        .wideStands(place, route, on: grounds)
                        .background(WideSwipeBack { pop(path) })
                        .background(NavTransitWatch(place: place))
                        .swiftlyZoomDestination(id: route)   // every page, also one without a tile: they all fade alike
                }
        }
        .swiftlyZoomScope()
        .environment(\.swiftlyBackHidden, true)   // the top row has the way back
        .environment(\.wide, true)
        .musicWays(push: { route in
            if route == .settings { openSettings(); return }
            // A page opened out of the search needs the room the keyboard takes.
            input.focused = false
            WideAhead.shared.open(route) {
                SwiftlyFullRate.hold(for: 0.7)
                NavTransit.shared.open(route, on: path)
            }
        }, select: { select($0) })
    }

    @ViewBuilder private func root(_ place: Region, clearance: CGFloat) -> some View {
        switch place {
        case .start: WideStartPage(model: session.start, bottomClearance: clearance)
        case .library: WideLibraryPage(model: session.libraryModel(), bottomClearance: clearance)
        case .search: WideSearchPage(model: session.searchModel(), bottomClearance: clearance, input: input, leave: leaveSearch)
        }
    }

    /// Every page a route can open. Audiobooks are the phone's until their wide form is there.
    @ViewBuilder private func destination(_ route: MusicRoute, path: Binding<[MusicRoute]>, clearance: CGFloat) -> some View {
        let back: () -> Void = { pop(path) }
        switch route {
        case .album(let id): WideAlbumPage(albumId: id, bottomClearance: clearance)
        case .rail(let kind): WideRailPage(source: .rail(kind), bottomClearance: clearance)
        case .playlist(let id): WideTrackListPage(source: .playlist(id), bottomClearance: clearance, back: back)
        case .favourites: WideTrackListPage(source: .playlist(nil), bottomClearance: clearance, back: back)
        case .mix(let target): WideTrackListPage(source: .mix(target), bottomClearance: clearance, back: back)
        case .artist(let id): WideArtistPage(artistId: id, bottomClearance: clearance)
        case .genre(let name): WideGenrePage(genre: name, bottomClearance: clearance)
        case .settings: EmptyView()   // the root's own sheet, never on a stack
        case .outsideAlbum(let key): WideMissingAlbumPage(key: key, bottomClearance: clearance)
        case .outsideArtist(let key): WideMissingArtistPage(key: key, bottomClearance: clearance)
        case .approvals: WideRequestsPage(decides: true, bottomClearance: clearance)
        case .fetching: WideRequestsPage(decides: false, bottomClearance: clearance)
        case .downloaded: WideDownloadedPage(bottomClearance: clearance)
        case .artistTop(let id, let name): WideTrackListPage(source: .artistTop(id: id, name: name), bottomClearance: clearance, back: back)
        case .artistAlbums(let id): WideRailPage(source: .artistAlbums(id: id), bottomClearance: clearance)
        case .audiobooks: AudiobooksScreen(bottomClearance: clearance, back: back)
        case .audiobook(let node): AudiobookScreen(node: node, bottomClearance: clearance, back: back)
        }
    }
}

// Parts that read what changes often, each in a body of its own: the shell would otherwise lay the window out anew each time.

/// Which row of the sidebar is lit: the page that stands, not what plays.
private struct WideSidebarHost: View {
    let selection: Region
    let startPath: [MusicRoute]
    let libraryPath: [MusicRoute]
    let searchPath: [MusicRoute]
    let now: NowPlayingSource?
    let library: WideLibrary
    let safeTop: CGFloat
    /// What the player covers of its list.
    let bottom: CGFloat
    let choose: (WidePlace, _ chosen: Bool) -> Void
    let openLibrary: () -> Void
    let open: (MusicRoute) -> Void

    private var selected: WidePlace? {
        selection == .start && startPath.isEmpty ? .start : nil
    }

    private var path: [MusicRoute] {
        switch selection {
        case .start: startPath
        case .library: libraryPath
        case .search: searchPath
        }
    }

    /// The whole library, side by side.
    private var overview: Bool { selection == .library && libraryPath.isEmpty }

    var body: some View {
        let selected = selected
        WideSidebar(selected: selected, shown: path.last, overview: overview, now: now, library: library, safeTop: safeTop, bottom: bottom,
                    choose: { choose($0, $0 == selected) }, openLibrary: openLibrary, open: open)
    }
}

/// The big player grows out of the bar on the iPad. The Mac has none, and the source would cut off what stands over the bar:
/// the time under the pointer.
private struct WideCoverSource: ViewModifier {
    let space: Namespace.ID
    let capsule: Bool

    func body(content: Content) -> some View {
        if WideMetric.desktop { content } else { content.swiftlyPlayerCoverSource(id: MusicPlayerCover.source, in: space, corner: capsule ? SwiftlyMiniTheme.height / 2 : SwiftlyCorner.area) }
    }
}

/// The floating player in the form its width allows.
private struct WidePlayerSlot: View {
    let now: NowPlayingSource
    let sheet: SheetState
    let layout: WideLayout
    /// The pane whose glyph is lit, as in `WidePlayerBar`.
    let shown: WidePane?
    let loudness: WideVolumeHover
    let open: () -> Void
    let toggle: (WidePane) -> Void
    /// The Mac's capsule: opens the column over the page.
    let capsule: () -> Void
    let push: (MusicRoute) -> Void

    var body: some View {
        Group {
            if !layout.bar.capsule {
                WidePlayerBar(now: now, rules: layout.bar, width: layout.barWidth, shown: shown, live: !sheet.stage, loudness: loudness,
                              open: open, toggle: toggle, push: push)
            } else if WideMetric.desktop {
                let loud = WideVolume(remote: now.device != nil).value == nil ? 0 : SwiftlyMiniTheme.height + SwiftlyTokens.Spacing.sm
                HStack(spacing: SwiftlyTokens.Spacing.sm) {
                    MiniPart(now: now, open: capsule, toggle: { now.togglePlay() }, next: { now.next() }) { MiniCover(now: now) }
                        .frame(width: max(layout.barWidth - loud, 0))
                        .swiftlyPressMenu(shape: .small) { WidePlayerEntries(now: now, heart: true, extras: true, push: push) }
                    WideCapsuleVolume(remote: now.device != nil, height: SwiftlyMiniTheme.height, hover: loudness)
                }
            } else {
                MiniPlayer(now: now, sheet: sheet).frame(width: layout.barWidth)
            }
        }
        .modifier(QueueCoverWarmer(now: now))
    }
}

/// What every page keeps free at its top for the search row.
private struct WideTopRoom: ViewModifier {
    let safe: CGFloat

    func body(content: Content) -> some View {
        content.safeAreaInset(edge: .top, spacing: 0) {
            Color.clear.frame(height: max(WideMetric.topRoom - safe, 0)).allowsHitTesting(false)
        }
    }
}

/// Winter's snow on a place's first page. It comes and goes with the page and falls on under the opening player.
private struct WideSnow: ViewModifier {
    @Environment(\.sectionActive) private var sectionActive

    func body(content: Content) -> some View { content.snowFall(active: sectionActive) }
}

/// The player's clock runs only while somebody sees the position and the app is in front.
private struct WideClock: ViewModifier {
    let sheet: SheetState
    /// The floating player shows the time (its capsule does not).
    let bar: Bool
    let clock: @MainActor () async -> Void
    @Environment(\.scenePhase) private var phase

    func body(content: Content) -> some View {
        let runs = (bar || sheet.stage) && phase == .active
        content.task(id: runs) { if runs { await clock() } }
    }
}

/// A page being edited has the window to itself.
private struct WideAwayWhileEditing: ViewModifier {
    func body(content: Content) -> some View {
        let away = MusicEditing.shared.active
        content
            .opacity(away ? 0 : 1)
            .allowsHitTesting(!away)
            .accessibilityHidden(away)
            .animation(Theme.reveal, value: away)
    }
}

private struct WideStandsOn: Equatable {
    let place: Region
    let path: [MusicRoute]
}
