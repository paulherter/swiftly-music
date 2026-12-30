import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// The root of Swiftly Music: the Player's bottom bar (`SwiftlyTabBar`, `Region`) over three places, the mini
/// player above it and the big player as a cover over everything. Bar and mini player stay on every pushed page.
///
/// Feel (ui-gefuehl): switching places is a frequent action, so the content changes at once and
/// the bar gives the press feedback (`Theme.PressButton`). The place pulls in a notch through
/// `areaContent()`, the same short ease the Player uses. No launch curtain, no wordmark: the
/// app opens straight into the first place.
struct MusicRoot: View {
    /// The session decides what stands here: no account means the sign-in screen, an account means the places.
    private let session = AppCore.shared.session
    @Environment(\.scenePhase) private var scenePhase
    @State private var selection: Region = .start
    /// The places seen at least once: a place is mounted on its first visit, not at launch, and then stays mounted
    /// (its scroll position and page stack stay); until then it costs no layout, no observing, no timers.
    @State private var visited: Set<Region> = [.start]
    @State private var sheet = SheetState()
    /// The big player grows out of the mini player and goes back into it.
    @Namespace private var playerZoom
    /// What the player model plays (`nil` while the queue is empty).
    private let player = AppCore.shared.nowPlaying
    /// DEBUG previews only (launch arguments `-SheetScript` / `-DebugSongs`): the stand-in source of A3/A4.
    @State private var preview: NowPlayingSource? = MusicRoot.makePreview()
    /// The Start place's stack: an album or a rail's full list on top of Start.
    @State private var startPath: [MusicRoute] = []
    /// The stacks of Bibliothek and Suche: albums (and, next step, playlists and artists) open on top of them.
    @State private var libraryPath: [MusicRoute] = []
    @State private var searchPath: [MusicRoute] = []
    /// Counts second taps on the open tab at its root; the root pages scroll to the top on it (`toTop`).
    @State private var tabAgain = 0
    /// The open choice list (sort order) and whether its sheet stands; the request stays while the sheet slides out.
    @State private var request: SelectionRequest?
    @State private var requestOpen = false
    @State private var searchFocusTick = 0
    /// Suche's term and focus: the page shows the results, the root draws the field above the bar's blur.
    @State private var searchInput = MusicSearchInput()
    /// A text field or text view is editing (hardware keyboard): Space and friends then belong to it.
    @State private var textEditing = false
    /// iPad: the bar, the mini player and the Wiedergabe stand in a centred column (the Player's iPad rule: regular width and a roomy device).
    @Environment(\.horizontalSizeClass) private var widthClass
    /// The mini player grows with it, and the pages leave that much room.
    @Environment(\.dynamicTypeSize) private var typeSize
    private var wide: Bool { Theme.isWide(widthClass) }
    /// The Mac's settings are a window inside the app's own, not a sheet over it.
    private var windowed: Bool {
        #if SWIFTLY_MUSIC_WIDE
        WideMetric.desktop
        #else
        false
        #endif
    }

    #if DEBUG || SWIFTLY_PROBE
    /// `-SheetStandIn 1` (measurement runs): the stand-in source is the only source, so two runs of one build show the same
    /// pixels (the restored queue's real source would take over ~0.4 s after launch and bring its cover ~3 s later).
    private static let standInOnly = UserDefaults.standard.bool(forKey: "SheetStandIn")
    private var now: NowPlayingSource? { Self.standInOnly ? preview : (player.source ?? preview) }
    #else
    private var now: NowPlayingSource? { player.source ?? preview }
    #endif

    /// Einstellungen, the place sheet over the app; `nil` while closed.
    @State private var settings: RootPlace?
    /// The sign-in over the app, after "Neu anmelden".
    @State private var signingInAgain: RootPlace?

    private static func makePreview() -> NowPlayingSource? {
        #if DEBUG || SWIFTLY_PROBE
        let defaults = UserDefaults.standard
        guard defaults.string(forKey: "SheetScript") != nil || defaults.string(forKey: "DebugSongs") != nil else { return nil }
        // Record the launch passes too (the first open is judged against what the launch layout still does).
        FrameMeter.shared.install()
        SheetProbe.mark("launch root-init")
        return DebugNowPlaying.make()
        #else
        nil
        #endif
    }

    /// The places show once an account is signed in; a DEBUG preview source (`-SheetScript`) shows them without one.
    private var showsPlaces: Bool {
        #if DEBUG || SWIFTLY_PROBE
        session.isSignedIn || preview != nil
        #else
        session.isSignedIn
        #endif
    }

    /// The signed-in account the places belong to (`nil` without one).
    private var activeAccountKey: String? { session.accounts.rows.first(where: \.active)?.key }

    /// Another account (or a new sign-in) must not keep the old account's pushed pages: all three stacks are cleared.
    /// An open Einstellungen sheet stays (that is where the account list lives); a fresh sign-in lands on Start.
    private func accountChanged(from old: String?, to new: String?) {
        AlbumOpen.accountChanged()   // a pending single or queue entry belongs to the old account
        startPath = []
        libraryPath = []
        searchPath = []
        if settings == nil || old == nil || new == nil {
            settings = nil
            selection = .start
        }
    }

    var body: some View {
        Group {
            if showsPlaces {
                #if SWIFTLY_MUSIC_WIDE
                if wide { widePlaces } else { places }
                #else
                places
                #endif
            } else {
                StoredAccountsGate(session: session) { SignInScreen(model: session.signIn) }
                    .preferredColorScheme(.dark)
            }
        }
        .musicMenuSheetLook()
        .swiftlyPlayerPresentationRoot()
        .swiftlyFullRateOnTouch()
        .modifier(WhoListensAtLaunch())
        .onChange(of: activeAccountKey) { old, new in accountChanged(from: old, to: new) }
        .modifier(ForgetsStartAtSignOut(accounts: session.accounts.rows))
        .modifier(MusicSupportHost(active: settings == nil || windowed))
        .task { await MusicSupport.shared.run { sheet.stage } }
        .onChange(of: MusicSupport.shared.looksAsked) { _, asked in if asked, settings == nil { settings = RootPlace() } }
        .onReceive(NotificationCenter.default.publisher(for: .musicSettingsAsked)) { _ in if settings == nil, showsPlaces { settings = RootPlace() } }
        .onChange(of: MusicSupport.shared.homeAsked) {
            settings = nil
            startPath = []
            selection = .start
        }
        // The covers that failed without a network load again (`PictureTask`).
        .onChange(of: session.online) { _, online in if online { ServerReturn.shared.happened() } }
        // Any navigation ends a single that is still loading: it must not push or play seconds later.
        .onChange(of: startPath) { AlbumOpen.cancelAll() }
        .onChange(of: libraryPath) { AlbumOpen.cancelAll() }
        .onChange(of: searchPath) { AlbumOpen.cancelAll() }
        #if DEBUG || SWIFTLY_PROBE
        .task {
            MusicHitchLog.startIfRequested()
            await ListScript.runIfRequested { selection = $0 }
        }
        #endif
        #if DEBUG
        .task { await MusicProofWindow.run() }
        .task { await MusicProofWatch.run() }
        .task {
            await MusicProof.run(select: { selection = $0 }) { if $0 == .settings { settings = RootPlace() } else { startPath.append($0) } }
        }
        #endif
    }

    /// Hardware keyboard (iPad): invisible buttons that carry the shortcuts, no animation. They call the same methods the
    /// on-screen buttons call.
    private var keyboardShortcuts: some View {
        ZStack {
            if let now {
                playbackKeys(now)
            }
            Button("Suchen") { selection = .search; searchFocusTick += 1 }
                .keyboardShortcut("f", modifiers: .command)
            #if !targetEnvironment(macCatalyst)   // The Mac's app menu owns it (`MusicMacDelegate`).
            Button("Einstellungen") { settings = RootPlace() }
                .keyboardShortcut(",", modifiers: .command)
            #endif
            Button("Zurück") { goBack() }
                .keyboardShortcut("[", modifiers: .command)
        }
        .onReceive(NotificationCenter.default.publisher(for: UITextField.textDidBeginEditingNotification)) { _ in textEditing = true }
        .onReceive(NotificationCenter.default.publisher(for: UITextField.textDidEndEditingNotification)) { _ in textEditing = false }
        .onReceive(NotificationCenter.default.publisher(for: UITextView.textDidBeginEditingNotification)) { _ in textEditing = true }
        .onReceive(NotificationCenter.default.publisher(for: UITextView.textDidEndEditingNotification)) { _ in textEditing = false }
        .frame(width: 0, height: 0)
        .opacity(0)
        .accessibilityHidden(true)
    }

    /// The same keys once more inside the player's cover: the root's do not reach through it.
    private var coverKeys: some View {
        ZStack { if let now { playbackKeys(now) } }
            .frame(width: 0, height: 0)
            .opacity(0)
            .accessibilityHidden(true)
    }

    /// The keys that steer the music, here and in the player's cover.
    @ViewBuilder private func playbackKeys(_ now: NowPlayingSource) -> some View {
        Button("Wiedergabe oder Pause") { now.togglePlay() }
            .keyboardShortcut(.space, modifiers: [])
            .disabled(textEditing)
        Button("Nächster Titel") { now.next() }
            .keyboardShortcut(.rightArrow, modifiers: .command)
            .disabled(textEditing)
        Button("Vorheriger Titel") { now.previous() }
            .keyboardShortcut(.leftArrow, modifiers: .command)
            .disabled(textEditing)
    }

    /// **The second tap on the open tab** (Apple's rule, `SwiftlyTabRetap`, as the Player): pages pushed go back to the
    /// root, and at the root the page scrolls to the top.
    private func retap(_ place: Region) {
        guard let path = path(of: place) else { return }
        switch SwiftlyTabRetap.action(stackDepth: path.wrappedValue.count) {
        case .popToRoot: path.wrappedValue = []
        case .scrollToTop: tabAgain += 1
        }
    }

    /// The stack of one place; `nil` for a place without pages.
    private func path(of place: Region) -> Binding<[MusicRoute]>? {
        switch place {
        case .start: $startPath
        case .library: $libraryPath
        case .search: $searchPath
        default: nil
        }
    }

    /// The Wiedergabe stands outside every place's stack: its pushes (title → album, artist → artist) go onto the
    /// shown place, so the page is there when the sheet has closed.
    private var pushOnShownPlace: @MainActor @Sendable (MusicRoute) -> Void {
        { [self] route in
            #if DEBUG
            SwipeLog.add("push \(route) from player onto \(selection)")
            #endif
            if route == .settings { settings = RootPlace(); return }
            #if SWIFTLY_MUSIC_WIDE
            if WideMetric.desktop { settings = nil }
            #endif
            // The page that stands on top already is not laid over itself.
            guard let path = path(of: selection), path.wrappedValue.last != route else { return }
            #if SWIFTLY_MUSIC_WIDE
            WideAhead.shared.open(route) { if path.wrappedValue.last != route { path.wrappedValue.append(route) } }
            #else
            path.wrappedValue.append(route)
            #endif
        }
    }

    /// The search page with a term typed in, without the keyboard: the hits are what one wants to see.
    private var searchFor: @MainActor @Sendable (String) -> Void {
        { [self] term in
            let search = session.searchModel()
            search.toggle(nil)   // a capsule of the search before would hide the album
            search.setText(term)   // the page may never have stood yet, then nobody hears the field change
            searchInput.text = term
            searchPath = []
            selection = .search
        }
    }

    /// Pops the page on top of the shown place's stack (nothing at a tab root).
    private func goBack() {
        if let path = path(of: selection) { pop(path) }
    }

    /// The pages' own back control: pops the top page, nothing at an empty stack (a second Back during the pop's
    /// animation reached `removeLast()` on an empty array and crashed).
    private func pop(_ path: Binding<[MusicRoute]>) {
        if !path.wrappedValue.isEmpty { path.wrappedValue.removeLast() }
    }

    #if SWIFTLY_MUSIC_WIDE
    /// The Mac's settings are a page of the window. A music page asked for from there takes their place.
    private var windowSettings: AnyView? {
        guard WideMetric.desktop, settings != nil else { return nil }
        return AnyView(WideSettingsWindow { settings = nil }
            .overlay { MusicFullMenuHost() }
            .environment(\.musicPush, pushOnShownPlace)
            .environment(\.musicSignInAgain) { signingInAgain = RootPlace() })
    }

    /// **iPad and Mac**: the wide window (`Sources/Music/Wide`) on this root's state, keys and sheets.
    private var widePlaces: some View {
        WideShell(now: now, sheet: sheet, selection: $selection, startPath: $startPath, libraryPath: $libraryPath, searchPath: $searchPath,
                  tabAgain: $tabAgain, input: searchInput, openSettings: { settings = RootPlace() }, settings: windowSettings,
                  select: { request = $0; requestOpen = true }, keys: AnyView(coverKeys), clock: { await player.clock() })
            .environment(\.musicPush, pushOnShownPlace)
            .overlay {
                MusicFullMenu(opened: $requestOpen, title: LocalizedStringKey(request?.title ?? ""), entries: request?.entries ?? [],
                              label: { $0.label }, isSelected: { $0.selected }, select: { request?.select($0.id) })
            }
            // The short notes, the player's sentence among them, stand over the floating player (`WideNotes`).
            .overlay { OffStage(sheet: sheet, menus: true) { MusicSheets(underSettings: settings != nil && !WideMetric.desktop).environment(\.wide, true) } }
            .onChange(of: now == nil) { _, gone in if gone { sheet.send(.sourceGone) } }
            .environment(\.musicSearchFocusTick, searchFocusTick)
            .background { keyboardShortcuts }
            .environment(\.musicSignInAgain) { signingInAgain = RootPlace() }
            .modifier(SettingsSheetHost(place: WideMetric.desktop ? .constant(nil) : $settings, full: true, push: pushOnShownPlace) { signingInAgain = RootPlace() })
            .swiftlySystemCover(item: $signingInAgain) { _ in
                SignInAgain(model: session.signIn) { signingInAgain = nil }
            }
            .environment(\.sectionSelection, $selection)
            .environment(\.tabStillTimes, tabAgain)
            .dynamicTypeSize(...DynamicTypeSize.accessibility1)
            .preferredColorScheme(.dark)
            .onChange(of: scenePhase) { _, phase in
                switch phase {
                case .active:
                    session.start.sceneDidEnterForeground()
                    MusicLookFollow.now()
                    session.sceneChanged(front: true)
                case .background:
                    session.start.sceneDidLeaveForeground()
                    session.sceneChanged(front: false)
                default: break
                }
            }
    }
    #endif

    private var places: some View {
        GeometryReader { proxy in
            let _ = SheetProbe.body("MusicRoot.places")
            let geo = SheetGeometry(size: proxy.size, insets: proxy.safeAreaInsets, wide: wide)
            HStack(spacing: 0) {
                // iPad: the Player's rail (`SwiftlyTabBar(.rail)`) on the leading edge instead of the bottom bar; it stays on
                // pushed pages, like the Player's sidebar. The account circle stays in each page's header.
                if wide {
                    MusicRail(selected: $selection)
                        .ignoresSafeArea(.keyboard)
                }
                ZStack {
                    Theme.reason.ignoresSafeArea()
                    ZStack {
                        ForEach(Region.visibleOnes(downloads: false).filter { visited.contains($0) || $0 == selection }) { place in
                            placeView(place)
                                .environment(\.sectionActive, place == selection)
                                .opacity(place == selection ? 1 : 0)
                                .allowsHitTesting(place == selection)
                                .modifier(PlaceHidden(elsewhere: place != selection))
                        }
                    }
                }
            }
            // The mini player above the tab bar.
            .onChange(of: selection, initial: true) { _, place in
                visited.insert(place)
                AlbumOpen.cancelAll()   // a single still loading must not play or push into the tab the user left
            }
            .overlay(alignment: .bottom) {
                VStack(spacing: 0) {
                    // A wish that arrived: the Player's notice card, above the mini player.
                    ArrivalBanner(push: pushOnShownPlace)
                        .frame(maxWidth: wide ? SheetGeometry.wideMiniWidth : .infinity)
                        .padding(.leading, wide ? SwiftlyTabTheme.railWidth : 0)
                        .padding(.bottom, SwiftlyTokens.Spacing.md)
                        // Suche's field floats over the mini player and is drawn later: the card stands above it.
                        .padding(.bottom, selection == .search && searchPath.isEmpty ? SwiftlyTokens.Size.searchField + SwiftlyTokens.Spacing.floatGap : 0)
                        .animation(Motion.noticeMove, value: searchPath.isEmpty)
                        .zIndex(1)
                    if let now {
                        MiniPlayer(now: now, sheet: sheet)
                            .modifier(QueueCoverWarmer(now: now))
                            .swiftlyPlayerCoverSource(id: MusicPlayerCover.source, in: playerZoom)
                            .frame(maxWidth: wide ? SheetGeometry.wideMiniWidth : .infinity)
                            .padding(.horizontal, SheetGeometry.miniSide)
                            .padding(.bottom, SheetGeometry.miniAboveBar)
                            // iPad: centred over the page, not over the rail.
                            .padding(.leading, wide ? SwiftlyTabTheme.railWidth : 0)
                            .transition(.opacity)
                            // The bar's edge blur hangs about 200 pt up from the screen edge and is drawn after the pill,
                            // so without this it lay over the pill and blurred its title and glyphs.
                            .zIndex(1)
                    }
                    if !wide {
                        // The package bar fills its host's height (its keyboard guard); in this stack it would push the
                        // mini player up under the clock. Its own height only: the stack above already hangs on the bottom edge.
                        BarSlot(selected: $selection, retap: retap)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
                .modifier(BottomAwayWhileEditing())
                .frame(maxHeight: .infinity, alignment: .bottom)
                .ignoresSafeArea(.keyboard, edges: .bottom)
            }
            // Suche's field, after the bar and its edge blur so its words stay sharp; it follows the keyboard, the stack above does not.
            .overlay(alignment: .bottom) {
                let shown = selection == .search && searchPath.isEmpty
                ZStack(alignment: .bottom) {
                    if shown {
                        // Comes and goes with the page on a tab switch (no own fade); a page pushed from Search
                        // takes it away in step with the push zoom's spring.
                        MusicSearchFieldHost(input: searchInput, model: session.searchModel(), bottomClearance: placeClearance, wide: wide)
                            .transition(.identity)
                    }
                }
                .animation(nil, value: selection)
                .animation(Theme.motionReduced ? nil : SwiftlyMotion.sheet, value: searchPath.isEmpty)
            }
            .modifier(MusicPlayerCover(sheet: sheet, now: now, geo: geo, namespace: playerZoom, keys: AnyView(coverKeys)))
            .environment(\.musicPush, pushOnShownPlace)
            // The choice list (sort order) as the full-screen menu. Always attached, never in an `if`.
            .overlay {
                MusicFullMenu(opened: $requestOpen,
                              title: LocalizedStringKey(request?.title ?? ""),
                              entries: request?.entries ?? [],
                              label: { $0.label },
                              isSelected: { $0.selected },
                              select: { request?.select($0.id) })
            }
            // Over every page, the bar and the mini player; the open player carries them itself. The settings sheet brings its own.
            .overlay { OffStage(sheet: sheet, menus: true) { MusicSheets(underSettings: settings != nil) } }
            // Why the song does not play, while the player that says it is not open; after a device notice, never on top of it.
            .overlay {
                if let now {
                    OffStage(sheet: sheet) { AfterConnectNotice(connect: session.connect) { PlayerProblemToast(now: now) } }
                }
            }
            // The source went away (the queue ran empty, a mirrored device stopped): the player has nothing to show and closes.
            .onChange(of: now == nil) { _, gone in if gone { sheet.send(.sourceGone) } }
            .modifier(ClockWhileOnStage(sheet: sheet, active: scenePhase == .active) { await player.clock() })
            .environment(\.musicSearchFocusTick, searchFocusTick)
            .environment(\.musicSearchFor, searchFor)
            .background { keyboardShortcuts }
            .task {
                #if DEBUG || SWIFTLY_PROBE
                SheetProbe.mark("launch places-task")
                await SheetScript.runIfRequested(sheet: sheet, now: now, current: { [self] in now }, select: { selection = $0 })
                #endif
                #if DEBUG
                await LyricsProof.runIfRequested(sheet: sheet, now: { [self] in now })
                await A11yDump.runIfRequested()
                // Proof run only (`-MusicProofConnect mirror-full`): opens the Wiedergabe over the scripted fake device.
                if UserDefaults.standard.string(forKey: "MusicProofConnect") == "mirror-full" {
                    try? await Task.sleep(for: .seconds(9))
                    sheet.send(.open)
                }
                #endif
            }
        }
        .environment(\.musicSignInAgain) { signingInAgain = RootPlace() }
        .modifier(SettingsSheetHost(place: $settings, full: wide, push: pushOnShownPlace) { signingInAgain = RootPlace() })
        .swiftlySystemCover(item: $signingInAgain) { _ in
            SignInAgain(model: session.signIn) { signingInAgain = nil }
        }
        .environment(\.sectionSelection, $selection)
        .environment(\.tabStillTimes, tabAgain)
        // Same cap as the Player's RootView: rows, lists and settings grow up to accessibility1; the fixed
        // heights of bars, tiles and the player do not survive the steps above.
        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
        .preferredColorScheme(.dark)
        .onChange(of: scenePhase) { _, phase in
            switch phase {
            case .active:
                session.start.sceneDidEnterForeground()
                MusicLookFollow.now()
                session.sceneChanged(front: true)
            case .background:
                session.start.sceneDidLeaveForeground()
                session.sceneChanged(front: false)
            default: break
            }
        }
    }

    /// Room under a tab root's content: the bar, the mini player row and the gap.
    private var placeClearance: CGFloat {
        (wide ? 0 : Theme.stripHeight) + (now == nil ? 0 : MiniLook.height(typeSize) + SheetGeometry.miniAboveBar) + Theme.edgeSpacing
    }

    @ViewBuilder
    private func placeView(_ place: Region) -> some View {
        // The covers run under the mini player and the bar; the last rail scrolls clear of them.
        let clearance = placeClearance
        switch place {
        case .start:
            placeStack(.start, path: $startPath, clearance: clearance) {
                StartScreen(model: session.start, bottomClearance: clearance)
            }
        case .library:
            placeStack(.library, path: $libraryPath, clearance: clearance) {
                MusicLibraryScreen(model: session.libraryModel(), bottomClearance: clearance)
            }
        case .search:
            placeStack(.search, path: $searchPath, clearance: clearance) {
                MusicSearchScreen(model: session.searchModel(), bottomClearance: clearance, input: searchInput)
            }
        }
    }

    /// One place's navigation stack: its root, and every page a route can open.
    private func placeStack<Root: View>(_ place: Region, path: Binding<[MusicRoute]>, clearance: CGFloat, @ViewBuilder root: () -> Root) -> some View {
        NavigationStack(path: path) {
            root()
                .background(NavTransitWatch(place: place))
                .areaContent()
                .toolbar(.hidden, for: .navigationBar)
                .navigationDestination(for: MusicRoute.self) { route in
                    Group {
                    switch route {
                    case .album(let id):
                        AlbumScreen(albumId: id, bottomClearance: clearance, back: { pop(path) })
                    case .rail(let kind):
                        RailAllScreen(kind: kind, bottomClearance: clearance, back: { pop(path) })
                    case .playlist(let id):
                        TrackListScreen(source: .playlist(id), bottomClearance: clearance, back: { pop(path) })
                    case .favourites:
                        TrackListScreen(source: .playlist(nil), bottomClearance: clearance, back: { pop(path) })
                    case .mix(let target):
                        TrackListScreen(source: .mix(target), bottomClearance: clearance, back: { pop(path) })
                    case .artist(let id):
                        ArtistScreen(artistId: id, bottomClearance: clearance, back: { pop(path) })
                    case .genre(let name):
                        GenreScreen(genre: name, bottomClearance: clearance, back: { pop(path) })
                    case .settings:
                        EmptyView()   // the place sheet (`SettingsSheetHost`), never on a stack
                    case .outsideAlbum(let key):
                        HolenAlbumScreen(key: key, bottomClearance: clearance, back: { pop(path) })
                    case .outsideArtist(let key):
                        HolenArtistScreen(key: key, bottomClearance: clearance, back: { pop(path) })
                    case .approvals:
                        ApprovalsScreen(bottomClearance: clearance, back: { pop(path) })
                    case .fetching:
                        FetchingScreen(bottomClearance: clearance, back: { pop(path) })
                    case .downloaded:
                        DownloadedScreen(bottomClearance: clearance, back: { pop(path) })
                    case .artistTop(let id, let name):
                        TrackListScreen(source: .artistTop(id: id, name: name), bottomClearance: clearance, back: { pop(path) })
                    case .artistAlbums(let id):
                        RailAllScreen(artistId: id, bottomClearance: clearance, back: { pop(path) })
                    case .audiobooks:
                        AudiobooksScreen(bottomClearance: clearance, back: { pop(path) })
                    case .audiobook(let node):
                        AudiobookScreen(node: node, bottomClearance: clearance, back: { pop(path) })
                    }
                    }
                    .background(NavTransitWatch(place: place))
                    .musicZoomDestination(route)
                }
        }
        // The zoom scope belongs on the stack itself, so every pushed page sees it (package docs, ZoomTransition).
        .swiftlyZoomScope()
        .musicWays(push: { route in
            #if DEBUG
            SwipeLog.add("push \(route) depth \(path.wrappedValue.count)")
            #endif
            if route == .settings { settings = RootPlace(); return }
            SwiftlyFullRate.hold(for: 0.7)
            MotionCounter.span("Seite öffnen", seconds: 0.6)
            NavTransit.shared.open(route, on: path)
        }, select: { request = $0; requestOpen = true })
    }
}

extension Region {
    /// This place as a tab of the shared bar. The glyph arrives in its state: the outline at rest, the filled twin selected.
    fileprivate func tabItem(selected: Bool) -> SwiftlyTabItem<Region> {
        SwiftlyTabItem(id: self, title: Text(name),
                       glyph: tabAsset(selected: selected).map { Image($0) } ?? Image(icon: symbol, size: 24))
    }
}

/// iPad: the Player's rail (the package bar in `.rail` mode) with the three places.
private struct MusicRail: View {
    @Binding var selected: Region

    var body: some View {
        SwiftlyTabBar(.rail, sections: [SwiftlyTabSection(items: Region.visibleOnes(downloads: false).map { $0.tabItem(selected: $0 == selected) })],
                      selected: selected, look: BarSlot.look, topInset: Theme.headerTop) { selected = $0 }
    }
}

/// The tab bar.
private struct BarSlot: View {
    @Binding var selected: Region
    /// A tap on the tab that is already open.
    let retap: (Region) -> Void

    /// The package bar in the look's accent; the ground is the page's own.
    fileprivate static var look: SwiftlyTabLook {
        SwiftlyTabLook(accent: Theme.accent, idle: Theme.fontVeryQuiet, ground: Theme.reason, line: Theme.line)
    }

    var body: some View {
        let _ = SheetProbe.body("BarSlot")
        bar(Region.visibleOnes(downloads: false), current: selected)
    }

    private func bar(_ places: [Region], current: Region?) -> some View {
        SwiftlyTabBar(.bottom, sections: [SwiftlyTabSection(items: places.map { $0.tabItem(selected: $0 == current) })],
                      selected: current, look: Self.look) { if $0 == selected { retap($0) } else { selected = $0 } }
            .launchChromeTabs()
    }
}

// The root's body never reads the sheet's phase: a read there re-ran the whole root (every place, every tile) at each phase
// change. These parts read it in bodies of their own.

/// Shows `content` only while the sheet is off stage (closed). `menus`: it has a copy inside the player and gives way when
/// that one takes over (`SheetState.carriesMenus`).
private struct OffStage<Content: View>: View {
    let sheet: SheetState
    var menus = false
    @ViewBuilder let content: () -> Content

    var body: some View {
        if !(menus ? sheet.carriesMenus : sheet.stage) { content() }
    }
}

/// The core's sentence about a song that does not play, over the pages: without it only the open player said why the mini
/// player stands still. It goes by itself; the next failure shows it again.
private struct PlayerProblemToast: View {
    let now: NowPlayingSource
    @State private var read = false

    var body: some View {
        ZStack {
            if let problem = now.problem, !read {
                SwiftlyToast(text: problem, placement: .top, close: {
                    read = true
                    now.onProblemSeen()
                })
                .accessibilityIdentifier("player-problem")
            }
        }
        .padding(.top, SwiftlyTokens.Spacing.lg)   // clear of a page's way back
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .environment(\.swiftlyToastLook, MusicPartsA.toastLook)
        .animation(SwiftlyMotion.animation(.standard, reduceMotion: Theme.motionReduced), value: now.problem)
        .animation(SwiftlyMotion.animation(.standard, reduceMotion: Theme.motionReduced), value: read)
        .allowsHitTesting(false)
        .onChange(of: now.problem) { read = false }
    }
}

/// The position clock runs only while the sheet (the only place that shows the position) stands and the app is in front.
private struct ClockWhileOnStage: ViewModifier {
    let sheet: SheetState
    let active: Bool
    let clock: @MainActor () async -> Void

    func body(content: Content) -> some View {
        content.task(id: sheet.stage && active) {
            guard sheet.stage, active else { return }
            await clock()
        }
    }
}

/// A place is out of the accessibility tree when it is not the selected one, and nobody sees its placeholders breathe then
/// (while the player stands over the pages `SheetState` holds their clock instead).
private struct PlaceHidden: ViewModifier {
    let elsewhere: Bool

    func body(content: Content) -> some View {
        let _ = SheetProbe.body("PlaceHidden")
        content.accessibilityHidden(elsewhere)
            .transformEnvironment(\.swiftlyLoopsStopped) { $0 = $0 || elsewhere }
    }
}

// MARK: - Sheets of the root

/// Einstellungen or the sign-in as a presented place; a new value each time it opens.
private struct RootPlace: Identifiable {
    let id = UUID()
}

/// **Einstellungen as the Player shows its Profil** (`PlaceSheetHost`): a large sheet from below on the phone, the whole
/// screen on the iPad. Its pages push inside the sheet; the X or a swipe down closes it however deep it is.
private struct SettingsSheetHost: ViewModifier {
    @Binding var place: RootPlace?
    let full: Bool
    let push: @MainActor @Sendable (MusicRoute) -> Void
    let signInAgain: @MainActor () -> Void
    /// "Neu anmelden" was tapped in here: the sign-in opens once the sheet has gone, the root shows only one at a time.
    @State private var signInAsked = false

    func body(content: Content) -> some View {
        content
            .swiftlySystemSheet(item: Binding(get: { full ? nil : place }, set: { place = $0 }), onDismiss: dismissed) { _ in stack }
            .swiftlySystemCover(item: Binding(get: { full ? place : nil }, set: { place = $0 }), onDismiss: dismissed) { _ in stack }
    }

    private func dismissed() {
        guard signInAsked else { return }
        signInAsked = false
        signInAgain()
    }

    /// Wide windows show the list and the chosen page side by side.
    @ViewBuilder private var screen: some View {
        #if SWIFTLY_MUSIC_WIDE
        if full { WideSettings() } else { NavigationStack { MusicSettingsScreen(bottomClearance: 0) } }
        #else
        NavigationStack { MusicSettingsScreen(bottomClearance: 0) }
        #endif
    }

    private var stack: some View {
        screen
            .overlay { MusicFullMenuHost() }
            .modifier(MusicSupportHost(active: true))
            // A music page asked for from here opens on the shown place, so the sheet goes first.
            .environment(\.musicPush) { route in place = nil; push(route) }
            .environment(\.musicSignInAgain) { signInAsked = true; place = nil }
            .environment(\.placeClose, PlaceClose { place = nil })
            .dynamicTypeSize(...DynamicTypeSize.accessibility1)
            .preferredColorScheme(.dark)
            .presentationDetents([.large])
            .presentationBackground(Theme.reason)
            .presentationCornerRadius(Theme.cornerSheet)
    }
}

/// The sign-in over the signed-in app: closes by itself once the account is signed in, and by its way back.
private struct SignInAgain: View {
    let model: SignInModel
    let close: () -> Void
    /// The model may still stand on its last `.signedIn` when this opens; only a sign-in made here closes it.
    @State private var ready = false
    #if SWIFTLY_MUSIC_WIDE
    /// The account that signs in again (it ran out, or "Neu anmelden" in the settings); "Anderes Konto" lets go of it.
    @State private var known = AppCore.shared.session.accounts.rows.first(where: \.active)
    @Environment(\.horizontalSizeClass) private var sizeClass
    #endif

    @ViewBuilder private var page: some View {
        #if SWIFTLY_MUSIC_WIDE
        if let known, SignInWide.on(sizeClass) {
            SignInExpiredPage(run: SignInAgainRun(model: model, account: known), back: close) { model.reset(); self.known = nil }
        } else {
            SignInScreen(model: model, leave: close)
        }
        #else
        SignInScreen(model: model, leave: close)
        #endif
    }

    var body: some View {
        page
            .preferredColorScheme(.dark)
            .onAppear { model.reset(); ready = true }
            // Left on the way: nothing goes on waiting for a code or a server.
            .onDisappear { if model.view.step != .signedIn { model.reset() } }
            .onChange(of: model.view.step) { _, step in if ready, step == .signedIn { close() } }
    }
}

/// A page being edited (a playlist's songs) has the screen to itself: mini player and bar step down until it is done
/// (template „Playlist bearbeiten“).
@MainActor
@Observable
final class MusicEditing {
    static let shared = MusicEditing()
    var active = false
}

private struct BottomAwayWhileEditing: ViewModifier {
    func body(content: Content) -> some View {
        let away = MusicEditing.shared.active
        content
            .offset(y: away && !Theme.motionReduced ? SwiftlyTokens.Spacing.xl : 0)
            .opacity(away ? 0 : 1)
            .allowsHitTesting(!away)
            .accessibilityHidden(away)
            .animation(Theme.reveal, value: away)   // with the edit page swap
    }
}

extension Notification.Name {
    /// The Mac's menu asks for the settings.
    static let musicSettingsAsked = Notification.Name("swiftly.music.settingsAsked")
}
