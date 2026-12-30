import JellyfinKit
import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// The areas of the left column; each has its page on the right.
enum MusicTVSettingsArea: Hashable {
    case account, playback, look, server, help
}

/// **Every row of the right column by its own name.** Never one value for several rows: when a row goes away with the focus on
/// it, the focus must find exactly the neighbour it is sent to.
enum MusicTVSettingsSpot: Hashable {
    case account(String), addAccount, addServer, approve, askAtLaunch, signOut
    case quality, similar, loudness, crossfade, equalizer, lyricsOnline, scrobble
    case look, coverTint
    case check, signInAgain, headers
    case report, log, discord, rate, licenses

    var area: MusicTVSettingsArea {
        switch self {
        case .account, .addAccount, .addServer, .approve, .askAtLaunch, .signOut: .account
        case .quality, .similar, .loudness, .crossfade, .equalizer, .lyricsOnline, .scrobble: .playback
        case .look, .coverTint: .look
        case .check, .signInAgain, .headers: .server
        case .report, .log, .discord, .rate, .licenses: .help
        }
    }
}

/// The full pages that open from a row.
enum MusicTVSettingsCover: Identifiable, Hashable {
    case addAccount(address: String), addServer, signInAgain(AccountRow), approve, headers(account: String)
    case looks, support, report, log, discord, rate, licenses
    #if SWIFTLY_SHARE
    case devices
    #endif
    var id: Self { self }
}

/// What lies over the page while the page stays visible.
enum MusicTVSettingsPanel: Identifiable {
    case choice(MusicTVChoice), signOut(AccountRow)

    var spot: MusicTVSettingsSpot {
        switch self {
        case .choice(let choice): choice.spot
        case .signOut: .signOut
        }
    }
    var id: MusicTVSettingsSpot { spot }
}

/// Where the rows stand on the screen, so a list unfolds over its row. Not observed: scrolling must not redraw the page.
@MainActor
final class MusicTVRowPlaces {
    var tops: [MusicTVSettingsSpot: CGFloat] = [:]
}

/// What a page of the right column gets from the frame around it.
@MainActor
struct MusicTVSettingsDesk {
    let session: MusicSession
    let focus: FocusState<MusicTVSettingsSpot?>.Binding
    /// The row whose list or question is open.
    let held: MusicTVSettingsSpot?
    let places: MusicTVRowPlaces
    let open: (MusicTVSettingsCover) -> Void
    let show: (MusicTVSettingsPanel) -> Void

    var active: AccountRow? { session.accounts.rows.first(where: \.active) }
}

extension View {
    /// A row of the right column: its name for the focus, and its place for the list it opens.
    func settingsSpot(_ spot: MusicTVSettingsSpot, _ desk: MusicTVSettingsDesk) -> some View {
        focused(desk.focus, equals: spot)
            .environment(\.swiftlyRowHeld, desk.held == spot)
            .onGeometryChange(for: CGFloat.self) { $0.frame(in: .global).minY } action: { desk.places.tops[spot] = $0 }
    }
}

extension AccountRow {
    /// "Zuhause · Swiftly Engine 1.0"
    var settingsLine: String { "\(serverName) · \(serverKind)" }
    /// The server's product and version, else its brand.
    var serverKind: String { serverDescription.isEmpty ? service.brandName : serverDescription }
}

/// **"Profil" on Apple TV**: the areas at the left, the rows of the focused one at the right, as in the Player's settings.
///
/// Moving through the areas shows their page after a short rest, dimmed; Right or OK goes in, to the first row. Menu goes back to
/// the area, and from there out. Lists unfold over their row, questions stand over the page.
struct MusicTVSettings: View {
    let session: MusicSession
    let playing: PlayerNowPlaying
    /// Closes the page; what it is given runs once the page is gone.
    let close: ((() -> Void)?) -> Void
    /// Shows Start.
    let home: () -> Void

    private enum Left: Hashable { case area(MusicTVSettingsArea), support, devices, connect, requests }

    @State private var section = MusicTVSettingsArea.account
    /// The area the focus rests on although its page is not there yet.
    @State private var pending: MusicTVSettingsArea?
    /// The right column is the one in use. Kept while a cover or a list has the focus, so nothing changes its brightness then.
    @State private var entered = false
    @State private var lastRight: MusicTVSettingsSpot?
    @State private var lastLeft: Left = .area(.account)
    /// The row of the left column a cover was opened from: when the cover goes, the system may take the first row before `returnFocus`.
    @State private var opener: Left?
    @State private var cover: MusicTVSettingsCover?
    @State private var panel: MusicTVSettingsPanel?
    @State private var held: MusicTVSettingsSpot?
    /// Runs when the question is gone.
    @State private var answer: (() -> Void)?
    @State private var places = MusicTVRowPlaces()
    @State private var approval: DeviceApprovalModel
    /// Decided when the settings open, so the row cannot vanish under the focus when a season's look is given back.
    @FocusState private var left: Left?
    @FocusState private var right: MusicTVSettingsSpot?
    @Environment(\.dismiss) private var dismiss

    init(session: MusicSession, playing: PlayerNowPlaying, close: @escaping ((() -> Void)?) -> Void, home: @escaping () -> Void) {
        self.session = session
        self.playing = playing
        self.close = close
        self.home = home
        _approval = State(initialValue: session.deviceApprovalModel())
    }

    private var settings: MusicSettingsModel { session.settings }
    private var active: AccountRow? { session.accounts.rows.first(where: \.active) }
    private var usable: Bool { session.isSignedIn && !session.signInExpired }

    var body: some View {
        columns
            .task { await approval.observe() }
            .task(id: active?.key) { approval.load() }
            .task(id: left) {
                guard case .area(let area) = left, area != section else { return }
                guard (try? await Task.sleep(for: MusicTVSettingsSpec.rest)) != nil else { return }
                section = area
                pending = nil
            }
            .onChange(of: left) { _, now in
                guard let now else { return }
                lastLeft = now
                entered = false
                if case .area(let area) = now, area != section { pending = area } else { pending = nil }
            }
            .onChange(of: right) { _, now in
                guard let now else { return }
                lastRight = now
                entered = true
                if panel == nil { held = nil }
                // Right was pressed before the page had changed: the focus goes into the page of the area it came from.
                if let pending { enter(pending) }
            }
            .onChange(of: spots(section)) { old, new in keepFocus(old, new) }
            .onChange(of: session.requests.isPossible) { _, possible in
                if !possible, !entered, lastLeft == .requests, cover == nil, panel == nil { left = .connect }
            }
            #if SWIFTLY_SHARE
            .onChange(of: SupportModel.shared.connectsDevices) { _, connects in
                if !connects, !entered, lastLeft == .devices, cover == nil, panel == nil { left = .support }
            }
            #endif
            // The account ran out or is gone: the sign-in takes the place of everything under this page.
            .onChange(of: usable) { _, usable in if !usable { dismiss() } }
            .onChange(of: cover == nil) { _, gone in if !gone { opener = entered ? nil : lastLeft } }
            .fullScreenCover(item: $cover, onDismiss: returnFromCover) { cover in
                full(cover)
                    .background(Theme.reason.ignoresSafeArea())
                    .onPlayPauseCommand { playing.source?.togglePlay() }
            }
            .background { panelHost }
    }

    /// On a view of its own: one view presents one cover.
    private var panelHost: some View {
        Color.clear.fullScreenCover(item: $panel, onDismiss: {
            answer?()
            answer = nil
            returnFocus()
        }) { panel in
            over(panel)
                .presentationBackground(.clear)   // glass-ok: our own panel over the page
                .onPlayPauseCommand { playing.source?.togglePlay() }
        }
    }

    private var columns: some View {
        HStack(alignment: .top, spacing: TVSpec.columnGap) {
            areas
                // Full height: the focus only finds a neighbour that stands beside it, however long the page at the right is.
                .frame(width: TVSpec.sectionColumnWidth, alignment: .topLeading)
                .frame(maxHeight: .infinity, alignment: .topLeading)
                .opacity(entered ? TVSpec.settingsColumnRestingOpacity : 1)
                .focusSection()
                .defaultFocus($left, .area(section), priority: .userInitiated)
            ScrollView {
                VStack(alignment: .leading, spacing: TVSpec.groupGap) { page }
            }
            .id(section)
            .scrollIndicators(.hidden)
            .scrollClipDisabled()
            .environment(\.swiftlyRowsActive, entered)
            .opacity(entered ? 1 : TVSpec.settingsColumnRestingOpacity)
            .focusSection()
            .defaultFocus($right, spots(section).first, priority: .userInitiated)
            .onExitCommand { left = .area(section) }
        }
        .animation(Theme.motion(SwiftlyMotion.select), value: entered)
        .padding(.horizontal, Theme.edgePage)
        .padding(.vertical, Theme.edgeTop)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .ignoresSafeArea(edges: [.horizontal, .top])
        .background(alignment: .top) { LookGlowLayer() }
        .background(Theme.reason.ignoresSafeArea())
        .defaultFocus($left, .area(section))
        .onExitCommand { close(nil) }
        .onPlayPauseCommand { playing.source?.togglePlay() }
        .tvFocusGuard("music-settings", key: section)
    }

    // MARK: Left

    private var areas: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                Text("Profil")
                    .font(Theme.subpageTitle)
                    .foregroundStyle(Theme.font)
                    .accessibilityAddTraits(.isHeader)
                    .padding(.bottom, MusicTVSettingsSpec.titleGap)
                VStack(alignment: .leading, spacing: TVSpec.groupGap) {
                    SettingGroup {
                        if let active {
                            area(.account, SwiftlyRow(.navigation, mark: MusicTVSettingsFace(account: active), title: Text(verbatim: active.userName),
                                                      under: Text(verbatim: active.settingsLine), size: AppRow.size, look: AppRow.look) { enter(.account) })
                        }
                    }
                    if SupportModel.sells {
                        SettingGroup {
                            MusicTVSupportRow { cover = SupportModel.shared.isSupporter ? .looks : .support }.focused($left, equals: .support)
                        }
                    }
                    #if SWIFTLY_SHARE
                    // Only for someone who bought a plan: family sharing connects nothing.
                    if SupportModel.shared.connectsDevices {
                        SettingGroup {
                            SwiftlyRow(.navigation, symbol: "laptopcomputer", title: Text(verbatim: ShareWords.devices)) { cover = .devices }
                                .focused($left, equals: .devices)
                        }
                    }
                    #endif
                    SettingGroup(title: "Funktionen") {
                        SwiftlyRow(.toggle, symbol: "laptopcomputer", title: Text(verbatim: DeviceListModel.connectName),
                                   isOn: Binding(get: { settings.part.swiftlyConnect }, set: settings.setSwiftlyConnect))
                            .focused($left, equals: .connect)
                        // Only where the server takes requests at all.
                        if session.requests.isPossible {
                            SwiftlyRow(.toggle, symbol: "sparkle.magnifyingglass", title: Text("Anfragen (Bereich)"),
                                       isOn: Binding(get: { session.requests.wanted }, set: { session.requests.wanted = $0 }))
                                .focused($left, equals: .requests)
                        }
                    }
                    SettingGroup(title: "Einstellungen") {
                        area(.playback, SwiftlyRow(.navigation, symbol: "play", title: Text("Wiedergabe"),
                                                   value: MusicTVSettingsWords.quality(settings.part.qualityWifiKbps)) { enter(.playback) })
                        area(.look, SwiftlyRow(.navigation, symbol: "paintpalette", title: Text("Aussehen")) { enter(.look) })
                        area(.server, SwiftlyRow(.navigation, symbol: "server.rack", title: Text("Server"), value: active?.serverName) { enter(.server) })
                    }
                    SettingGroup {
                        area(.help, SwiftlyRow(.navigation, symbol: "lifepreserver", title: Text("Hilfe")) { enter(.help) })
                    }
                }
                Text(verbatim: MusicTVContact.version)
                    .font(Theme.small)
                    .foregroundStyle(Theme.fontVeryQuiet)
                    .frame(maxWidth: .infinity)
                    .padding(.top, SwiftlyTokens.TV.Spacing.lg)
            }
        }
        .scrollIndicators(.hidden)
        .scrollClipDisabled()
    }

    /// The area that carries the open surface: only while the focus is in the page at the right. In this column the focus says it
    /// itself, and a second, grey row beside it read as one that had not been left yet.
    private var marked: MusicTVSettingsArea? { left == nil ? pending ?? section : nil }

    private func area(_ area: MusicTVSettingsArea, _ row: SwiftlyRow<EmptyView>) -> some View {
        // The surface of the open area, in the shape of the row's focus surface.
        row.background {
            if marked == area {
                RoundedRectangle(cornerRadius: SwiftlyTVLook.row, style: .continuous)
                    .fill(SwiftlyTokens.Colors.baseWhite.color.opacity(SwiftlyTVLook.coverGlass))
            }
        }
            .focused($left, equals: .area(area))
    }

    // MARK: Right

    @ViewBuilder private var page: some View {
        let desk = MusicTVSettingsDesk(session: session, focus: $right, held: held, places: places,
                                       open: { cover = $0 }, show: show)
        switch section {
        case .account: MusicTVAccountPage(desk: desk, approval: approval)
        case .playback: MusicTVPlaybackPage(desk: desk)
        case .look: MusicTVLookPage(desk: desk)
        case .server: MusicTVServerPage(desk: desk)
        case .help: MusicTVHelpPage(desk: desk)
        }
    }

    /// The rows of a page that can hold the focus, from top to bottom.
    private func spots(_ area: MusicTVSettingsArea) -> [MusicTVSettingsSpot] {
        switch area {
        case .account:
            var spots = session.accounts.rows.map { MusicTVSettingsSpot.account($0.key) }
            spots += [.addAccount, .addServer]
            if approval.view.offered { spots.append(.approve) }
            if session.accounts.rows.count > 1 { spots.append(.askAtLaunch) }
            return spots + [.signOut]
        case .playback:
            return [.quality, .similar, .loudness, .crossfade, .equalizer, .lyricsOnline, .scrobble]
        case .look: return [.look, .coverTint]
        case .server: return [.check, .signInAgain, .headers]
        case .help: return [.report, .log, .discord] + (MusicTVContact.rating == nil ? [] : [.rate]) + [.licenses]
        }
    }

    // MARK: Focus

    /// Into the page of an area, on its first row. The page may only just have changed, so the focus is asked for until it is there.
    private func enter(_ area: MusicTVSettingsArea) {
        section = area
        pending = nil
        Task { @MainActor in
            await swiftlyTakeFocus(free: { right?.area != area && section == area && cover == nil && panel == nil }) { right = spots(area).first }
        }
    }

    /// A row went away with the focus on it: the row that took its place gets it, not the system's choice.
    private func keepFocus(_ old: [MusicTVSettingsSpot], _ new: [MusicTVSettingsSpot]) {
        guard entered, let last = lastRight, last.area == section, let index = old.firstIndex(of: last), !new.contains(last), !new.isEmpty else { return }
        let next = new[min(index, new.count - 1)]
        lastRight = next
        guard cover == nil, panel == nil else { return }
        Task { @MainActor in
            await swiftlyTakeFocus(free: { entered && lastRight == next && right != next && cover == nil && panel == nil }) { right = next }
        }
    }

    private func goHome() { close(home) }

    /// Back from a cover. The column's default (`section`) counts as free here: nobody chose it, the system did.
    private func returnFromCover() {
        guard let row = opener, row != .area(section) else { return returnFocus() }
        opener = nil
        Task { @MainActor in
            await swiftlyTakeFocus(free: { right == nil && (left == nil || left == .area(section)) && cover == nil && panel == nil }) { left = row }
        }
    }

    /// Back from a cover, a list or a question: to the row that opened it.
    private func returnFocus() {
        guard entered else {
            let row = lastLeft
            Task { @MainActor in
                await swiftlyTakeFocus(free: { right == nil && left == nil && cover == nil && panel == nil }) { left = row }
            }
            return
        }
        let row = lastRight
        Task { @MainActor in
            await swiftlyTakeFocus(free: { right == nil && left == nil && cover == nil && panel == nil }) { right = row }
            if panel == nil { held = nil }
        }
    }

    // MARK: Covers

    @ViewBuilder private func full(_ cover: MusicTVSettingsCover) -> some View {
        let shut = { self.cover = nil }
        switch cover {
        case .looks: MusicTVLooks(home: goHome, close: shut)
        case .support: MusicTVSupportPage(home: goHome, close: shut)
        #if SWIFTLY_SHARE
        case .devices: TVConnectedDevicesView(close: shut)
        #endif
        case .addAccount(let address): MusicTVAddAccount(model: session.signIn, preset: address, close: shut)
        case .addServer: MusicTVAddAccount(model: session.signIn, close: shut)
        case .signInAgain(let account): MusicTVSignInRenew(model: session.signIn, account: account, close: shut)
        case .approve: MusicTVApprovePage(model: approval, close: shut)
        case .headers(let account): MusicTVHeadersPage(session: session, account: account, close: shut)
        case .report:
            CodeHost(title: "Fehler melden", text: nil, address: MusicTVContact.report, short: MusicTVContact.reportShort, close: shut)
        case .discord:
            CodeHost(title: "Discord beitreten", text: nil, address: Community.discord, short: Community.discordShort, close: shut)
        case .rate: if let rating = MusicTVContact.rating { CodeHost(title: "Swiftly bewerten", text: nil, address: rating, close: shut) }
        case .log: TVLogLinkHost(close: shut)
        case .licenses: TVLicensesView(close: shut)
        }
    }

    @ViewBuilder private func over(_ panel: MusicTVSettingsPanel) -> some View {
        switch panel {
        case .choice(let choice):
            MusicTVChoiceList(choice: choice, rowTop: places.tops[choice.spot] ?? 0) { present(nil) }
        case .signOut(let account):
            MusicTVQuestion(title: Text("Von „\(account.serverName)“ abmelden?"), line: Text("Die Warteschlange geht dabei verloren."),
                            yes: Text("Abmelden")) { sure in
                answer = sure ? { signOut(account) } : nil
                present(nil)
            }
        }
    }

    private func show(_ next: MusicTVSettingsPanel) {
        held = next.spot
        present(next)
    }

    /// The panel fades by itself; the system's slide would move the dimmed page with it.
    private func present(_ next: MusicTVSettingsPanel?) {
        var still = Transaction()
        still.disablesAnimations = true
        withTransaction(still) { panel = next }
    }

    /// Without another usable account the sign-in takes over, so the settings go first and never stand over a page that is gone.
    private func signOut(_ account: AccountRow) {
        if session.accounts.rows.contains(where: { $0.key != account.key && !$0.expired }) {
            session.signOut(account: account.key)
        } else {
            close { [session] in session.signOut(account: account.key) }
        }
    }
}
