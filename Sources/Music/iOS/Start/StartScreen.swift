import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore
import os

/// **The Start page on `StartModel`**, built like the Player's: the quick tiles, then the rails in the core's order.
///
/// `StartStatus` decides what stands here, one case one picture: loading (placeholders in the page's shape), content, empty,
/// offline and failed (the shared status page). The model already holds the stored rails at the first frame, so a relaunch
/// draws them before the server answers. Texts come from the core.
struct StartScreen: View {
    private static func isLoaded(_ status: StartStatus) -> Bool {
        if case .content = status { return true }
        return false
    }

    private static func isFailed(_ status: StartStatus) -> Bool {
        switch status {
        case .offline, .failed: true
        default: false
        }
    }

    private static func shown(_ rails: [Rail]) -> [Rail] {
        // New releases outside the library only while asking for music is on.
        let rails = AppCore.shared.session.requests.isOn ? rails : rails.filter { rail in
            !rail.tiles.contains { if case .outside = $0.target { true } else { false } }
        }
        #if DEBUG
        return WorstCase.rails(rails)
        #else
        return rails
        #endif
    }

    let model: StartModel
    @Environment(\.tabStillTimes) private var tabAgain
    @Environment(\.sectionActive) private var sectionActive
    @Environment(\.musicPush) private var push
    /// Space the bar and the mini player take at the bottom; the last rail scrolls clear of it.
    let bottomClearance: CGFloat
    private let session = AppCore.shared.session
    @Environment(\.musicSignInAgain) private var signInAgain
    @Environment(\.horizontalSizeClass) private var sizeClass
    /// The notice "Die Anmeldung ist abgelaufen" was closed; it comes back with the next launch or the next expiry.
    @State private var expiredClosed = false

    private static let log = Logger(subsystem: "de.paulherter.swiftly.music", category: "start")

    var body: some View {
        content
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
            .background(Theme.reason.ignoresSafeArea())
            .onChange(of: StateSignature(status: model.status, rails: model.rails.rails.map(\.tiles.count), grid: model.rails.grid.count), initial: true) { _, now in
                // The launch proof reads these lines (time since process start, what is on screen).
                let up = ProcessInfo.processInfo.systemUptime - Self.launched
                Self.log.notice("start frame t=\(up, format: .fixed(precision: 2), privacy: .public)s status=\(String(describing: model.status), privacy: .public) rails=\(now.rails.count, privacy: .public) tiles=\(now.rails.reduce(0, +), privacy: .public) grid=\(now.grid, privacy: .public)")
                print(String(format: "[music-ui] start frame t=%.2fs status=%@ rails=%d tiles=%d grid=%d", up,
                             String(describing: model.status), now.rails.count, now.rails.reduce(0, +), now.grid))
            }
    }

    private struct StateSignature: Equatable {
        let status: StartStatus
        let rails: [Int]
        let grid: Int
    }

    /// Seconds of system uptime at process start (for the log).
    private static let launched: TimeInterval = {
        var info = kinfo_proc()
        var size = MemoryLayout<kinfo_proc>.size
        var mib: [Int32] = [CTL_KERN, KERN_PROC, KERN_PROC_PID, getpid()]
        guard sysctl(&mib, 4, &info, &size, nil, 0) == 0 else { return ProcessInfo.processInfo.systemUptime }
        let start = Date(timeIntervalSince1970: TimeInterval(info.kp_proc.p_un.__p_starttime.tv_sec)
                         + TimeInterval(info.kp_proc.p_un.__p_starttime.tv_usec) / 1_000_000)
        return ProcessInfo.processInfo.systemUptime - Date().timeIntervalSince(start)
    }()

    @ViewBuilder
    private var content: some View {
        if session.signInExpired && model.rails.rails.isEmpty {
            // Nothing stored to show: the page says it and leads to the sign-in.
            page(error: true) {
                StartMessage(mode: .error, symbol: "person", title: String(localized: "Die Anmeldung ist abgelaufen"),
                             line: hasDownloads ? String(localized: "Melde dich neu an. Was du geladen hast, läuft trotzdem.") : String(localized: "Melde dich neu an."),
                             primary: SwiftlyStatusAction(Text("Neu anmelden"), perform: { signInAgain() }),
                             quiet: hasDownloads ? SwiftlyStatusAction(Text("Geladene Musik")) { push(.downloaded) } : nil)
            }
        } else {
            status
        }
    }

    private var hasDownloads: Bool {
        let smart = session.smartDownloads.view
        return smart.autoBytes + smart.manualBytes > 0
    }

    @ViewBuilder
    private var status: some View {
        switch model.status {
        // One page for loading and loaded, so the tiles fade in over their placeholders and the header stands still.
        case .signedOut, .loading, .content:
            rails
        case .empty(let title, let hint):
            page {
                StartMessage(mode: .empty, symbol: "books.vertical", title: title, line: hint,
                             quiet: SwiftlyStatusAction(Text("Aktualisieren"), perform: { model.refresh() }))
            }
        case .offline(let title, let retryLabel, let downloadedLabel):
            page {
                // Without network the loaded music is the way on.
                // The core says "Kein Netz" also when only the server is away (`OfflineMessage`).
                StartMessage(mode: .offline, symbol: session.online ? "wifi.exclamationmark" : "wifi.slash",
                             title: session.online ? String(localized: "Server ist abgetaucht") : title,
                             line: downloadedLabel == nil ? nil : String(localized: "Was du geladen hast, läuft trotzdem."),
                             primary: SwiftlyStatusAction(Text(verbatim: retryLabel), perform: { model.retry() }),
                             quiet: downloadedLabel.map { SwiftlyStatusAction(Text(verbatim: $0)) { push(.downloaded) } })
            }
        case .failed(let message, let retryLabel):
            page(error: true) {
                StartMessage(mode: .error, symbol: "wifi.exclamationmark", title: String(localized: "Server ist abgetaucht"), line: message,
                             primary: SwiftlyStatusAction(Text(verbatim: retryLabel), perform: { model.retry() }))
            }
        }
    }

    /// The stored page still shows, but the server wants a new sign-in: the Player's notice card says it above the tiles.
    @ViewBuilder private var expiredNotice: some View {
        if session.signInExpired && !expiredClosed {
            SwiftlyNotice(card: String(localized: "Die Anmeldung ist abgelaufen"), caption: "Melde dich neu an.",
                          hasPicture: false, picture: { EmptyView() },
                          actionTitle: "Neu anmelden", action: { signInAgain() },
                          closeGlyph: Image(icon: "xmark", size: 12), closeLabel: "Schließen") { expiredClosed = true }   // token-lint: allow close glyph, as the Player's notice
                .musicParts()
                .padding(.horizontal, Theme.margin(wide: Theme.isWide(sizeClass)))
                .padding(.bottom, SwiftlyTokens.Spacing.lg)
                .transition(Motion.notice)
        }
    }

    /// Nothing to show yet: the placeholders stand.
    private var waits: Bool {
        switch model.status {
        case .signedOut, .loading: model.rails.rails.isEmpty
        default: false
        }
    }

    private var rails: some View {
        ScrollViewReader { proxy in
        ScrollView {
            ZStack(alignment: .top) {
                if waits {
                    StartPlaceholders()
                        .padding(.top, PageHeader.contentGap)
                        .padding(.bottom, bottomClearance)
                        .transition(.opacity)
                } else {
                    tiles.transition(.opacity)
                }
            }
            .animation(Theme.reveal, value: waits)
        }
        #if DEBUG
        // Proof run only (`-MusicProofScroll <rail kind>`): scrolls that rail to the top once the rails are there.
        .task {
            guard let name = UserDefaults.standard.string(forKey: "MusicProofScroll") else { return }
            for _ in 0 ..< 200 {
                try? await Task.sleep(for: .milliseconds(300))
                if let rail = model.rails.rails.first(where: { "\($0.kind)" == name }) {
                    try? await Task.sleep(for: .seconds(2))
                    proxy.scrollTo(rail.kind, anchor: .top)
                    return
                }
            }
        }
        #endif
        .toTop(anotherTime: tabAgain, active: sectionActive)
        .followsServerReturn(outage: model.rails.outage, loaded: Self.isLoaded(model.status), failed: Self.isFailed(model.status)) { model.refresh() }
        .pinnedHeader("Start", glowTints: Self.glowTints(model.rails.grid, rails: model.rails.rails))
        .swiftlyRefreshable { model.refresh() }
        }
    }

    private var tiles: some View {
        LazyVStack(alignment: .leading, spacing: 0) {
            expiredNotice
            OutageNotice(text: model.rails.outage) { model.refresh() }
            StartGrid(items: model.rails.grid)
            MusicSupportHint(wide: false, margin: Theme.margin(wide: Theme.isWide(sizeClass)))
            ForEach(Self.shown(model.rails.rails), id: \.kind) { rail in
                StartRail(rail: rail).id(rail.kind)
            }
        }
        .animation(Motion.noticeEase, value: session.signInExpired && !expiredClosed)
        // The covers of the ground behind "Wer hört?" at the next start.
        .task(id: model.rails.grid.map(\.id)) {
            StartPictures.urls = model.rails.grid.compactMap { $0.image?.px300 ?? $0.image?.px600 }.compactMap(URL.init(string:))
        }
        .padding(.top, PageHeader.contentGap)
        .padding(.bottom, bottomClearance)
    }

    /// The covers Start's top glow takes its colour from: the grid's top row (the first two tiles), else the first cover
    /// of the grid, else the first cover of the rails. Lieblingssongs shows a heart, not a cover, and an album without a
    /// picture has no colour, so neither ever leaves the glow dark while other covers are there.
    static func glowTints(_ grid: [StartGridItem], rails: [Rail] = []) -> [String] {
        func key(_ item: StartGridItem) -> String? { item.kind == .favourites || item.image == nil ? nil : item.tintKey }
        let top = grid.prefix(2).compactMap(key)
        if !top.isEmpty { return top }
        if let first = grid.lazy.compactMap(key).first { return [first] }
        let tile = rails.lazy.flatMap(\.tiles).first { $0.images != nil && $0.tintKey != nil }
        return tile?.tintKey.map { [$0] } ?? []
    }

    /// A state's page: the message stands where every page's status stands (`StatusPlace`).
    private func page<Content: View>(error: Bool = false, @ViewBuilder _ body: () -> Content) -> some View {
        ScrollView {
            body()
                .modifier(StatusPlace())
                .padding(.bottom, bottomClearance)
        }
        .pinnedHeader("Start", error: error)
        .swiftlyRefreshable { model.refresh() }
    }
}

/// The account's circle at the right end of a tab root's title row, the Player's (`ProfileCharacter`, 34 pt): the shared
/// `SwiftlyAvatar` with the picture that is already on the device. It opens Einstellungen.
struct AccountCircle: View {
    private let session = AppCore.shared.session
    @Environment(\.musicPush) private var push
    @Environment(\.sectionActive) private var sectionActive

    var body: some View {
        if let account = session.accounts.rows.first(where: \.active) {
            Button { push(.settings) } label: {
                AccountPicture(name: account.userName, image: account.imageUrl.flatMap(URL.init(string:)))
                    .id(account.key)
                    // "Wer hört?": the picked picture flies to this place and hands over to it.
                    .opacity(LaunchEntrance.shared.profileHeld ? 0 : 1)
                    .transaction(value: LaunchEntrance.shared.profileHeld) { $0.animation = nil }
                    .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { frame in
                        if sectionActive { LaunchEntrance.shared.headerProfile = frame }
                    }
                    .frame(width: SwiftlyTokens.Size.controlHeight, height: SwiftlyTokens.Size.controlHeight)
                    .contentShape(Circle())
            }
            .buttonStyle(Theme.PressButton())
            // The hit area is wider than the circle: the circle's own edge stands on the page margin.
            .padding(.trailing, -(SwiftlyTokens.Size.controlHeight - SwiftlyPending.avatarHeader) / 2)
            .accessibilityLabel(Text("Profil"))
        }
    }
}

/// The picture is asked for in `init`, so a cold start shows it in the first frame, not a pass after the letter.
private struct AccountPicture: View {
    let name: String
    let image: URL?
    @State private var loaded: Image?
    @State private var without = false
    private static let edge = 480   // token-lint: allow pixels of the stored picture, as the Player's `userImageEdge`

    init(name: String, image: URL?) {
        self.name = name
        self.image = image
        _loaded = State(initialValue: image.flatMap { ImageCache.shared.imageOrStored($0, edge: Self.edge) })
    }

    var body: some View {
        SwiftlyAvatar(name: name, picture: loaded, size: SwiftlyPending.avatarHeader, ring: Theme.margin,
                      awaiting: image != nil && loaded == nil && !without)
            .animation(Theme.reveal, value: loaded == nil)
            .pictureTask(image) {
                guard let image else { loaded = nil; return }
                if let present = ImageCache.shared.image(image) { loaded = present; return }
                loaded = await ImageCache.shared.load(image, onDevice: true)
                without = loaded == nil
            }
            .accessibilityHidden(true)
    }
}

/// The empty, offline, failed and expired pictures: the Player's status page with its disc, one white button and one quiet one.
private struct StartMessage: View {
    let mode: SwiftlyStatusMode
    let symbol: String
    let title: String
    let line: String?
    var primary: SwiftlyStatusAction?
    var quiet: SwiftlyStatusAction?

    var body: some View {
        SwiftlyStatusPage(mode, placement: .page, symbol: Image(icon: symbol, size: 28),   // token-lint: allow status glyph, as PageMessage
                          title: Text(verbatim: title), text: line.map { Text(verbatim: $0) },
                          primary: primary, quiet: quiet, look: MusicPartsA.statusLook)
    }
}

/// Loading: the shape of the page that is coming, quiet.
private struct StartPlaceholders: View {
    @Environment(\.horizontalSizeClass) private var sizeClass
    @Environment(\.dynamicTypeSize) private var typeSize
    private var wide: Bool { Theme.isWide(sizeClass) }
    private static let gap = CGFloat(SwiftlyDesignTokens.Touch.musicStartGridGap)

    var body: some View {
        let margin = Theme.margin(wide: wide)
        VStack(alignment: .leading, spacing: 0) {
            // The same columns as the real tiles, so nothing jumps when they arrive.
            if !wide {
                SwiftlySkeletonBar(width: 130, height: 18, fill: Theme.groupsArea)   // token-lint: allow template placeholder title
                    .frame(height: SwiftlyRailTheme.linkRowHeight)
                    .padding(.horizontal, margin)
                    .padding(.bottom, StartMetric.titleToTiles)
            }
            WidthColumns(wide: wide, margin: margin, gap: Self.gap, minTile: SwiftlyTokens.Size.gridTileStartMin,
                         compact: typeSize.isAccessibilitySize ? 1 : 2, regular: 4) { count in
                LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: Self.gap), count: count), spacing: Self.gap) {
                    ForEach(0 ..< 6, id: \.self) { _ in
                        SwiftlySkeleton(corner: SwiftlyCorner.tileSmall, fill: Theme.groupsArea)
                            .frame(height: StartGridTile.height)
                    }
                }
                .padding(.horizontal, margin)
                .padding(.bottom, StartMetric.gapBetweenRails + Self.gap)
            }
            ForEach(0 ..< 2, id: \.self) { _ in rail(margin: margin) }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("Lädt"))
    }

    private func rail(margin: CGFloat) -> some View {
        let side = StartMetric.tileSide(wide: wide)
        return VStack(alignment: .leading, spacing: StartMetric.titleToTiles) {
            SwiftlySkeletonBar(width: 150, height: 18, fill: Theme.groupsArea)   // token-lint: allow template placeholder title
                .frame(height: SwiftlyRailTheme.linkRowHeight)
            HStack(spacing: Theme.tileSpacing) {
                ForEach(0 ..< (wide ? 6 : 3), id: \.self) { _ in
                    SwiftlySkeleton(corner: SwiftlyCorner.tileSmall, fill: Theme.groupsArea).frame(width: side, height: side)
                }
            }
            // The row runs out at the right edge like the real one.
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.leading, margin)
        .padding(.bottom, StartMetric.gapBetweenRails + SwiftlyTokens.Size.controlHeight)   // the captions' room
        .clipped()
    }
}
