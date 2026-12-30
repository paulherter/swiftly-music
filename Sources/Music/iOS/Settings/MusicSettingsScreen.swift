import JellyfinKit
import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **Einstellungen**, the Player's profile page (`ProfileView.newOrder` on redesign-next) with Music's entries: the
/// compact account card, "Funktionen", "Einstellungen" (one row per topic, each its own subpage), one "Hilfe" row in a
/// group of its own, the version line. Same parts, same order, same spacing as the Player: `CardView`, `SettingGroup`,
/// `SwiftlyRow`, `Footer`, the subpage frame `MusicSubpage` (the Player's `Subpage` list layout).
///
/// The settings look like the Player's settings, as designed there.
///
/// **What is bound.** Accounts come from `MusicSession.accounts`; every switch and quality row is bound to
/// `MusicSession.settings` (the core's `MusicSettingsVm`); nothing is stored on the side.
struct MusicSettingsScreen: View {
    /// Space the mini player takes at the bottom (no tab bar on this page).
    let bottomClearance: CGFloat

    @State private var page: MusicSettingsPage?
    /// "Wechseln" on the account card: the people of this device in the sheet (the Player's "Konto wechseln").
    @State private var accountPick = false

    private let session = AppCore.shared.session
    private var settings: MusicSettingsModel { session.settings }
    private var smart: SmartDownloadsView { session.smartDownloads.view }
    private var active: AccountRow? { session.accounts.rows.first(where: \.active) }

    var body: some View {
        MusicSubpage(title: String(localized: "Profil"), bottomClearance: bottomClearance, root: true) {
            MusicAccountCard(account: active, many: session.accounts.rows.count > 1,
                             open: { page = .konto }, pick: { accountPick = true })
                .padding(.top, SwiftlyTokens.Spacing.sm)
            MusicSupportGroup()
            #if SWIFTLY_SHARE
            MusicConnectedDevicesRow()
            #endif
            SettingGroup {
                SwiftlyRow(.navigation, symbol: "arrow.down.circle", title: Text("Downloads"),
                           value: ByteCountFormatter.string(fromByteCount: Int64(clamping: smart.autoBytes + smart.manualBytes), countStyle: .file),
                           action: { page = .downloads })
            }
            SettingGroup(title: "Funktionen") {
                SwiftlyRow(.toggle, symbol: "arrow.down.circle", title: Text("Smart Downloads"),
                           isOn: Binding(get: { smart.settings.budget != .off }, set: { on in settings.setSmartBudget(on ? Self.firstBudget(smart) : .off) }))
                // Before the requests, as in the Player. It counts for this device only.
                SwiftlyRow(.toggle, symbol: "laptopcomputer", title: Text(verbatim: DeviceListModel.connectName),
                           isOn: Binding(get: { settings.part.swiftlyConnect }, set: settings.setSwiftlyConnect))
                // Only where the server takes requests at all.
                if session.requests.isPossible {
                    SwiftlyRow(.toggle, symbol: "sparkle.magnifyingglass", title: Text("Anfragen (Bereich)"),
                               isOn: Binding(get: { session.requests.wanted }, set: { session.requests.wanted = $0 }))
                }
            }
            SettingGroup(title: "Einstellungen") {
                SwiftlyRow(.navigation, symbol: "play", title: Text("Wiedergabe"),
                           value: MusicQuality.name(settings.part.qualityWifiKbps), action: { page = .wiedergabe })
                SwiftlyRow(.navigation, symbol: "paintpalette", title: Text("Aussehen"), action: { page = .aussehen })
                SwiftlyRow(.navigation, symbol: "server.rack", title: Text("Server"),
                           value: active?.serverName, action: { page = .server })
            }
            SettingGroup {
                SwiftlyRow(.navigation, symbol: "lifepreserver", title: Text("Hilfe"), action: { page = .hilfe })
            }
            MusicVersionFooter()
                #if SWIFTLY_TESTBUILD || SWIFTLY_PROBE || DEBUG
                // Test builds only: a long press on the version line opens "Bewegung messen".
                .contentShape(Rectangle())
                .onLongPressGesture(minimumDuration: 0.6) { page = .bewegung }
                #endif
        }
        .onChange(of: MusicSupport.shared.looksAsked, initial: true) { _, asked in if asked { page = .aussehen } }
        .navigationDestination(item: $page) { page in
            switch page {
            case .konto: MusicKontoPage()
            case .wiedergabe: MusicPlaybackPage(bottomClearance: bottomClearance)
            case .downloads: MusicDownloadsPage()
            case .aussehen: MusicLookPage()
            case .server: MusicServerPage()
            case .hilfe: MusicHelpPage()
            #if SWIFTLY_TESTBUILD || SWIFTLY_PROBE || DEBUG
            case .bewegung: MotionCounterPage(bottomClearance: bottomClearance)
            #endif
            }
        }
        .overlay(alignment: .topTrailing) {
            MusicFullMenu(opened: $accountPick, title: "Konto wechseln", entries: session.accounts.rows.map(MusicAccountChoice.init),
                          label: { $0.row.userName },
                          isSelected: { $0.row.active },
                          select: { choice in if !choice.row.active { session.switchTo(account: choice.row.key) } })
        }
        #if DEBUG
        // Proof run only (`-MusicProofSettings playback|offline|look|smart|eq|server`, `-MusicProofSettingsAct check|share|clear`):
        // headless runs have no touch input, so the subpage the hook names opens by script.
        .task {
            let defaults = UserDefaults.standard
            let proof = defaults.string(forKey: "MusicProofSettings")
            let act = defaults.string(forKey: "MusicProofSettingsAct")
            let target: MusicSettingsPage? = switch (proof, act) {
            case (_, "check"), ("server", _): .server
            case (_, "share"): .hilfe
            case (_, "clear"), ("offline", _), ("smart", _): .downloads
            case ("playback", _), ("eq", _): .wiedergabe
            case ("look", _): .aussehen
            default: nil
            }
            guard let target else { return }
            try? await Task.sleep(for: .seconds(1))
            page = target
        }
        #endif
    }
}

extension MusicSettingsScreen {
    /// What the switch turns on: 10 GB where the core offers it, else its first size.
    static func firstBudget(_ view: SmartDownloadsView) -> SmartBudget {
        let sizes = view.budgetChoices.filter { $0.budget != .off }
        return (sizes.first { $0.label.hasPrefix("10") } ?? sizes.first)?.budget ?? .off
    }
}

/// The subpages of Einstellungen.
enum MusicSettingsPage: Hashable, Identifiable {
    case konto, wiedergabe, downloads, aussehen, server, hilfe
    #if SWIFTLY_TESTBUILD || SWIFTLY_PROBE || DEBUG
    case bewegung
    #endif
    var id: Self { self }
}

/// One person in the "Konto wechseln" sheet.
private struct MusicAccountChoice: Identifiable {
    let row: AccountRow
    var id: String { row.key }
}

/// **The Player's `Subpage` in its list layout**, for Einstellungen and every page under it: the app's back arrow and
/// the title in one line (`fadingUnderSubpageHeader`), the groups scrolling under it, no system bar, the swipe from the
/// edge goes back. Margins as the Player's settings pages (`SettingsView`): the first group pulled up by
/// `firstGroupTrim`, `xl + lg` under the last one. iPad: the read width, leading-aligned like the Player's profile.
struct MusicSubpage<Content: View>: View {
    let title: String
    var bottomClearance: CGFloat = 0
    /// The sheet's first page: the big title at the left, the X at the right, no way back (the Player's profile).
    var root = false
    /// The right column of iPad and Mac: this wide at most, from the column's left edge. `nil`: a page of its own.
    var column: CGFloat?
    /// The first group has no heading: it starts right under the title.
    var flush = false
    @ViewBuilder let content: () -> Content
    @Environment(\.placeClose) private var placeClose
    @Environment(\.dismiss) private var back
    @Environment(\.wide) private var wide
    @Environment(\.horizontalSizeClass) private var sizeClass

    var body: some View {
        ZStack(alignment: .top) {
            Theme.reason.ignoresSafeArea()
            let page = ScrollView {
                VStack(alignment: .leading, spacing: 0) { content() }
                    .padding(.top, root ? 0 : flush ? -SwiftlyTokens.Spacing.groupTop : -Theme.firstGroupTrim)
                    .padding(.bottom, SwiftlyTokens.Spacing.xl + SwiftlyTokens.Spacing.lg + bottomClearance)
                    .modifier(MusicSubpageWidth(column: column, wide: wide || Theme.isWide(sizeClass)))
            }
            .scrollIndicators(.hidden)
            if root {
                page.safeAreaInset(edge: .top, spacing: 0) { rootHeader }
            } else {
                page.fadingUnderSubpageHeader(title: title) { back() }
            }
        }
        .toolbar(.hidden, for: .navigationBar)
        .background { if !root { MusicSwipeBack() } }
    }

    private var rootHeader: some View {
        let margin = Theme.margin(wide: wide || Theme.isWide(sizeClass))
        return SwiftlyPageHeader(.tab, scrolled: 0, away: false, glass: false,
                                 compact: SwiftlyHeaderCompact(Text(verbatim: title)),
                                 leadingInset: margin, trailingInset: Theme.backInset,   // the X stands where the pages behind it have it
                                 top: Theme.placeSheetTop) {
            SwiftlyHeaderTitle(Text(verbatim: title)).foregroundStyle(Theme.font).accessibilityAddTraits(.isHeader)
        } lead: {
            EmptyView()
        } trail: {
            if let placeClose { placeClose.button }
        } below: {
            EmptyView()
        }
        .background(Theme.reason)
    }
}

private struct MusicSubpageWidth: ViewModifier {
    let column: CGFloat?
    let wide: Bool

    func body(content: Content) -> some View {
        if let column {
            content
                .frame(maxWidth: column + 2 * Theme.margin(wide: true), alignment: .leading)
                .frame(maxWidth: .infinity, alignment: .leading)
        } else {
            // Regular width (iPad): the groups stand centred at the read width, as on the other settings pages.
            content.musicReadColumn(wide: wide)
        }
    }
}

extension View {
    /// A pushed page that brings its own header: no system bar, the swipe from the edge goes back.
    func musicOwnHeader() -> some View {
        toolbar(.hidden, for: .navigationBar).background(MusicSwipeBack())
    }
}

/// The Player's compact account card (`AccountPane.compactCard`): picture, name, server and its kind; the card leads to
/// "Konto"; with more than one person "Wechseln" stands beside it.
struct MusicAccountCard: View {
    let account: AccountRow?
    let many: Bool
    let open: () -> Void
    let pick: () -> Void
    /// Under the whole card: its page stands beside the list, or the pointer is over it (iPad and Mac).
    var ground = Color.clear
    @Environment(\.wide) private var wide

    var body: some View {
        CardView {
            HStack(spacing: 0) {
                Button(action: open) {
                    HStack(spacing: SwiftlyTokens.Spacing.rowPadV) {
                        SwiftlyAvatar(name: account?.userName ?? "?", image: account?.imageUrl.flatMap(URL.init(string:)),
                                      size: 56)   // token-lint: allow as the Player's account card (ProfileCharacter 56)
                        VStack(alignment: .leading, spacing: 0) {
                            Text(verbatim: account?.userName ?? String(localized: "Angemeldet"))
                                .growing(17, .semibold)   // token-lint: allow Theme.categoryLarge, growing
                                .tracking(Theme.lockCategory)
                                .foregroundStyle(Theme.font)
                            Text(verbatim: account?.serverName ?? "")
                                .growing(Theme.captionDefaultStep)
                                .foregroundStyle(Theme.fontVeryQuiet)
                                .lineLimit(3)
                                .minimumScaleFactor(0.8)
                                .fixedSize(horizontal: false, vertical: true)
                            Text(verbatim: account.map { $0.serverDescription.isEmpty ? $0.service.brandName : $0.serverDescription } ?? "")
                                .growing(Theme.captionDefaultStep)
                                .foregroundStyle(Theme.fontVeryQuiet)
                                .lineLimit(2)
                                .minimumScaleFactor(0.8)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                        .multilineTextAlignment(.leading)
                        // One account: the card leads to "Konto" like every other row, so it carries the same chevron.
                        if !many {
                            Spacer(minLength: 0)
                            Image(icon: "chevron.right", size: Theme.chevronSize)
                                .font(.app(size: Theme.chevronSize, weight: .semibold))
                                .foregroundStyle(Theme.font)
                                .accessibilityHidden(true)
                        }
                    }
                    .padding(.horizontal, Theme.margin(wide: wide))
                    .padding(.vertical, Theme.rowPadV)
                    .frame(maxWidth: many ? nil : .infinity, minHeight: Theme.rowHeight, alignment: .leading)
                    .contentShape(Rectangle())
                }
                .buttonStyle(Theme.PressRow())
                .accessibilityIdentifier("konto-card")
                if many {
                    Spacer(minLength: 0)
                    // The word alone and as wide as it is, as in the Player: name and server give way.
                    SwiftlyButton("Wechseln", style: SwiftlyButtonStyle(.secondary, size: .compact, stretches: false), action: pick)
                        .fixedSize()
                        .layoutPriority(1)
                        .padding(.horizontal, Theme.margin(wide: wide))
                }
            }
            .background(ground)
        }
    }
}

/// The version line under the last group, as on the Player's profile (`versionFooter`).
struct MusicVersionFooter: View {
    @Environment(\.wide) private var wide

    var body: some View {
        Footer(Text(verbatim: MusicVersion.line))
            .frame(maxWidth: .infinity, alignment: .center)
            .padding(.horizontal, Theme.margin(wide: wide))
            .padding(.top, SwiftlyTokens.Spacing.pageWide)
    }
}

// MARK: Konto

/// "Konto" (the Player's `KontoView`): the people of this device in the shared switcher, add an account, sign out.
private struct MusicKontoPage: View {
    private let session = AppCore.shared.session
    /// The sign-in that stands on top: another person on the server in use, or another server.
    @State private var adding: Adding?
    @State private var signOutSheet = false
    @AppStorage(AskWhoListens.key) private var askAtLaunch = true
    /// Quick Connect for another device; the row stands only where the server offers it.
    @State private var approval = AppCore.shared.session.deviceApprovalModel()
    @State private var approving = false

    private enum Adding: Hashable, Identifiable {
        case person(address: String), server
        var id: Self { self }
    }
    private var active: AccountRow? { session.accounts.rows.first(where: \.active) }

    var body: some View {
        MusicSubpage(title: String(localized: "Konto")) {
            SettingGroup(title: "Konten") {
                SwiftlySwitcher(.list,
                                people: session.accounts.rows.map { row in
                                    SwiftlySwitcherPerson(id: row.key, name: row.userName, under: row.serverName,
                                                          image: row.imageUrl.flatMap(URL.init(string:)), active: row.active)
                                },
                                checkGlyph: Image(icon: "checkmark", size: 16), accent: Theme.accent, line: Theme.line,
                                pick: { key in
                                    guard key != active?.key else { return }
                                    SwiftlyHaptics.select()
                                    session.switchTo(account: key)
                                })
                    .appParts()
                if session.accounts.rows.count > 1 {
                    SwiftlyRow(.toggle, symbol: "person.2", title: Text("Beim Start fragen"), isOn: $askAtLaunch)
                }
            }
            SettingGroup(title: "Hinzufügen") {
                SwiftlyRow(.navigation, symbol: "plus", title: Text("Konto hinzufügen"),
                           action: { adding = .person(address: active?.serverAddress ?? "") })
                SwiftlyRow(.navigation, symbol: "externaldrive.connected.to.line.below", title: Text("Server hinzufügen"), action: { adding = .server })
                if approval.view.offered {
                    SwiftlyRow(.navigation, symbol: "rectangle.and.text.magnifyingglass", title: Text(verbatim: approval.view.title), action: { approving = true })
                }
            }
            SettingGroup(title: "") {
                SwiftlyRow(.navigation, symbol: "rectangle.portrait.and.arrow.right", title: Text("Abmelden")) { signOutSheet = true }
            }
        }
        .navigationDestination(item: $adding) { what in
            switch what {
            case .person(let address): AddAccountScreen(model: session.signIn, address: address)
            case .server: AddAccountScreen(model: session.signIn)
            }
        }
        .navigationDestination(isPresented: $approving) { MusicQuickConnectPage(model: approval) }
        .task { await approval.observe() }
        .task(id: active?.key) { approval.load() }
        .overlay(alignment: .topTrailing) {
            MusicFullMenu(opened: $signOutSheet,
                          title: String(localized: "Von \(active?.userName ?? "") abmelden?"),
                          answers: [MusicMenuAnswer(symbol: "rectangle.portrait.and.arrow.right", title: String(localized: "Abmelden"),
                                                    cautionary: true) { if let key = active?.key { session.signOut(account: key) } }],
                          note: String(localized: "Du kannst dich jederzeit wieder anmelden."))
        }
    }
}

/// "Quick Connect" (the Player's `QuickConnectView`): the six digits another device shows, approved with this account.
private struct MusicQuickConnectPage: View {
    let model: DeviceApprovalModel
    @Environment(\.wide) private var wide

    var body: some View {
        MusicSubpage(title: model.view.title) {
            QuickConnectEntry(model: model).padding(.horizontal, Theme.margin(wide: wide))
        }
    }
}

/// The field for the other device's code, the answer under it and the button. Goes back by itself once it is approved.
struct QuickConnectEntry: View {
    let model: DeviceApprovalModel
    /// The lines stand over the middle of the field (iPad and Mac).
    var centred = false
    @State private var code = ""
    @FocusState private var inField: Bool
    @Environment(\.dismiss) private var back

    var body: some View {
        let view = model.view
        VStack(alignment: centred ? .center : .leading, spacing: 0) {
            Text(verbatim: view.hint)
                .growing(SwiftlyTokens.TypeScale.captionDefault.size)
                .foregroundStyle(Theme.fontQuiet)
                .multilineTextAlignment(centred ? .center : .leading)
                .padding(.top, SwiftlyTokens.Spacing.sm)
                .frame(maxWidth: .infinity, alignment: centred ? .center : .leading)
            TextField("", text: $code, prompt: Text(verbatim: "000000").foregroundColor(Theme.fontVeryQuiet))
                .font(Theme.titleLarge.monospacedDigit())
                .multilineTextAlignment(.center)
                .textContentType(.oneTimeCode)
                .keyboardType(.numberPad)
                .foregroundStyle(Theme.font)
                .focused($inField)
                .accessibilityLabel(Text(verbatim: view.codeLabel))
                .padding(.vertical, SwiftlyTokens.Spacing.lg)
                .frame(maxWidth: .infinity)
                .background(Theme.area, in: RoundedRectangle(cornerRadius: Theme.cornerField, style: .continuous))
                .padding(.top, SwiftlyTokens.Spacing.xl)
            if let line = view.done ?? view.error {
                Text(verbatim: line)
                    .font(Theme.tile)
                    .foregroundStyle(view.done != nil ? Theme.accent : Theme.error)
                    .padding(.top, SwiftlyTokens.Spacing.md)
            }
            Button { model.submit(code: code) } label: { Text(verbatim: view.buttonLabel) }
                .buttonStyle(.primary())
                .disabled(view.step == .sending || view.step == .approved || code.count < 4)
                .padding(.top, SwiftlyTokens.Spacing.xl)
        }
        .onAppear { model.load() }
        .task { await model.observe() }   // the page under it stops watching while it is covered
        .task {
            // After the transition: a keyboard that rises during it pushes the page with a jolt.
            guard (try? await Task.sleep(for: .milliseconds(420))) != nil else { return }
            inField = true
        }
        .onChange(of: view.error) { _, line in
            guard let line else { return }
            SwiftlyHaptics.error()
            AccessibilityNotification.Announcement(line).post()
        }
        .task(id: view.step) {
            guard view.step == .approved else { return }
            SwiftlyHaptics.success()
            if let line = view.done { AccessibilityNotification.Announcement(line).post() }
            guard (try? await Task.sleep(for: .seconds(2))) != nil else { return }
            back()
        }
    }
}

// MARK: Server

/// "Server" (the Player's "Server und Abgleich", `SettingsView.serverCard`): the connected server; tapping the row
/// checks it and the answer replaces the line under it (Moment..., then the result).
private struct MusicServerPage: View {
    private let session = AppCore.shared.session
    @State private var checking = false
    @State private var verification: String?
    @State private var headersOpen = false
    @Environment(\.musicSignInAgain) private var signInAgain
    private var active: AccountRow? { session.accounts.rows.first(where: \.active) }

    var body: some View {
        MusicSubpage(title: String(localized: "Server")) {
            SettingGroup(verbatim: active?.serverName ?? String(localized: "Server")) {
                // The answer stands under the title: beside it an error had no room and the row left it out.
                SwiftlyRow(.action, symbol: "powerplug", title: Text("Verbindung prüfen"), under: Text(verbatim: line),
                           trailingSymbol: "arrow.clockwise", action: { if !checking { runCheck() } })
                if session.signInExpired {
                    SwiftlyRow(.navigation, symbol: "person", title: Text("Neu anmelden"), action: { signInAgain() })
                }
            }
            // Headers of a gateway in front of the server, sent with every request.
            SettingGroup(title: "Erweitert") {
                SwiftlyRow(.navigation, symbol: "key", title: Text("Eigene Header"), action: { headersOpen = true })
            }
        }
        .navigationDestination(isPresented: $headersOpen) { MusicOwnHeadersPage(account: active?.key ?? "") }
        #if DEBUG
        .task {
            guard UserDefaults.standard.string(forKey: "MusicProofSettingsAct") == "check" else { return }
            try? await Task.sleep(for: .seconds(1.5))
            runCheck()
        }
        #endif
    }

    /// "Moment…" while the check runs, then its result; before that the server's kind, so the row keeps its height.
    private var line: String {
        if checking { return String(localized: "Moment…") }
        return verification ?? active.map { $0.serverDescription.isEmpty ? $0.service.brandName : $0.serverDescription } ?? " "
    }

    private func runCheck() {
        checking = true
        Task {
            let result = await session.checkConnection()
            switch result {
            case .ok(let ms, _): verification = "\(Int(ms)) ms"
            case .unauthorized: verification = String(localized: "Nicht angemeldet")
            case .unreachable:
                verification = session.online ? String(localized: "Der Server antwortet nicht.") : String(localized: "Kein Netz")
            case .error: verification = String(localized: "Der Server antwortet nicht.")
            }
            checking = false
        }
    }
}

/// "Eigene Header" (the Player's `OwnHeadersPage`): the headers of the server this account is on.
private struct MusicOwnHeadersPage: View {
    let account: String
    private let session = AppCore.shared.session
    @Environment(\.wide) private var wide
    @State private var rows: [HeaderRow] = []
    @State private var secured: [JellyfinKit.OwnHeader] = []

    var body: some View {
        MusicSubpage(title: String(localized: "Eigene Header")) {
            VStack(alignment: .leading, spacing: 0) {
                AdvancedSection(rows: $rows, expanded: true)
                    .padding(.top, SwiftlyTokens.Spacing.sm)
                if rows.headers != secured {
                    Button("Sichern") {
                        session.setOwnHeaders(rows.headers.map { SwiftlyMusicCore.OwnHeader(name: $0.name, value: $0.value) }, account: account)
                        load()
                    }
                    .buttonStyle(.primary())
                    .padding(.top, SwiftlyTokens.Spacing.xl)
                }
            }
            .padding(.horizontal, Theme.margin(wide: wide))
        }
        .onAppear {
            load()
            rows = HeaderRow.from(secured)
        }
    }

    private func load() {
        secured = session.ownHeaders(account: account).map { JellyfinKit.OwnHeader(name: $0.name, value: $0.value) }
    }
}

// MARK: Wiedergabe

/// "Wiedergabe": quality, levelling, crossfade, equalizer, lyrics and scrobbling.
private struct MusicPlaybackPage: View {
    let bottomClearance: CGFloat
    private let session = AppCore.shared.session
    private var settings: MusicSettingsModel { session.settings }
    /// The quality list that is open (one sheet for all rows, so the card slides up every time).
    @State private var qualityList: QualityList?
    @State private var qualityOpen = false
    @State private var equalizerOpen = false
    @State private var fadeOpen = false

    private enum QualityList { case wifi, cellular }
    private struct FadeEntry: Identifiable {
        let seconds: UInt32
        var id: UInt32 { seconds }
    }

    var body: some View {
        MusicSubpage(title: String(localized: "Wiedergabe")) {
            SettingGroup(title: "Qualität") {
                SwiftlyRow(.navigation, symbol: "wifi", title: Text("Im WLAN"),
                           value: MusicQuality.name(settings.part.qualityWifiKbps), action: { open(.wifi) })
                SwiftlyRow(.navigation, symbol: "cellularbars", title: Text("Mobil"),
                           value: MusicQuality.name(settings.part.qualityCellularKbps), action: { open(.cellular) })
            }
            SettingGroup(title: "Ablauf") {
                // Key `playback.autoplay_similar` (synced, on by default): the core's player asks the server's mix
                // (InstantMix / getSimilarSongs) when the queue runs out.
                SwiftlyRow(.toggle, symbol: "music.note.list", title: Text("Ähnliche Musik weiterspielen"),
                           isOn: bind(\.autoplaySimilar, settings.setAutoplaySimilar))
                SwiftlyRow(.toggle, symbol: "speaker.wave.2", title: Text("Lautstärke angleichen"),
                           isOn: bind(\.loudnessLevelling, settings.setLoudnessLevelling))
                // Keys `playback.crossfade_s`, `playback.eq_preset`, `playback.eq_custom` (this device only): the core tells the player live.
                SwiftlyRow(.navigation, symbol: "arrow.left.arrow.right", title: Text("Überblenden"),
                           value: MusicSettingsWords.fade(Int(settings.part.crossfadeS)), action: { fadeOpen = true })
                SwiftlyRow(.navigation, symbol: "slider.horizontal.3", title: Text("Equalizer"),
                           value: EqualizerScreen.presetName(settings.part.eqPreset), action: { equalizerOpen = true })
            }
            SettingGroup(title: "Songtext") {
                // Key `playback.lyrics_online` (synced): LrcLib answers when the server has no text.
                SwiftlyRow(.toggle, symbol: "globe", title: Text("Songtexte aus dem Netz"),
                           isOn: bind(\.lyricsOnline, settings.setLyricsOnline))
            }
            SettingGroup(title: "Server") {
                SwiftlyRow(.toggle, symbol: "chart.bar", title: Text("Wiedergaben melden"),
                           isOn: bind(\.scrobble, settings.setScrobble))
            }
        }
        .navigationDestination(isPresented: $equalizerOpen) { EqualizerScreen(bottomClearance: bottomClearance) }
        .overlay(alignment: .topTrailing) { qualitySheet }
        .overlay(alignment: .topTrailing) {
            MusicFullMenu(opened: $fadeOpen, title: "Überblenden",
                          entries: settings.crossfadeLevels.map { FadeEntry(seconds: $0) },
                          label: { MusicSettingsWords.fade(Int($0.seconds)) },
                          isSelected: { $0.seconds == settings.part.crossfadeS },
                          select: { settings.setCrossfade($0.seconds) })
        }
        #if DEBUG
        .task {
            guard UserDefaults.standard.string(forKey: "MusicProofSettings") == "eq" else { return }
            try? await Task.sleep(for: .seconds(1))
            equalizerOpen = true
        }
        #endif
    }

    private func bind(_ keyPath: KeyPath<MusicSettingsPart, Bool>, _ set: @escaping @MainActor @Sendable (Bool) -> Void) -> Binding<Bool> {
        Binding(get: { settings.part[keyPath: keyPath] }, set: set)
    }

    private func open(_ list: QualityList) {
        qualityList = list
        qualityOpen = true
    }

    /// One sheet over a common row: the identity stays, only the entries change (see `PlaybackSettingsView.sheet`).
    private var qualitySheet: some View {
        let current = switch qualityList {
        case .cellular: settings.part.qualityCellularKbps
        case .wifi, nil: settings.part.qualityWifiKbps
        }
        let title: LocalizedStringKey = switch qualityList {
        case .cellular: "Mobil"
        case .wifi, nil: "Im WLAN"
        }
        return MusicFullMenu(
            opened: $qualityOpen,
            title: title,
            entries: settings.qualityLevels.map { QualityEntry(kbps: $0) },
            label: { MusicQuality.name($0.kbps) },
            isSelected: { $0.kbps == current },
            select: { entry in
                switch qualityList {
                case .cellular: settings.setQualityCellular(entry.kbps)
                case .wifi, nil: settings.setQualityWifi(entry.kbps)
                }
            })
    }

}

private struct QualityEntry: Identifiable {
    let kbps: UInt32
    var id: UInt32 { kbps }
}

// MARK: Downloads

/// "Downloads": Wi-Fi only, Smart Downloads, the space used and removing everything.
private struct MusicDownloadsPage: View {
    private let session = AppCore.shared.session
    private var settings: MusicSettingsModel { session.settings }
    private var smart: SmartDownloadsView { session.smartDownloads.view }
    @State private var smartOpen = false
    @State private var qualityOpen = false
    /// "Alles Geladene entfernen" asks first.
    @State private var clearAsked = false
    /// Nothing here, nothing to remove.
    private var removable: Bool { session.smartDownloads.canRemoveAll && smart.usedBytes > 0 }

    var body: some View {
        MusicSubpage(title: String(localized: "Downloads")) {
            SettingGroup(title: "Laden") {
                // What loads from now on; files on the device stay as they are.
                SwiftlyRow(.navigation, symbol: "tray.and.arrow.down", title: Text("Qualität"),
                           value: MusicQuality.name(settings.part.qualityDownloadKbps), action: { qualityOpen = true })
                SwiftlyRow(.toggle, symbol: "wifi", title: Text("Nur über WLAN"),
                           isOn: Binding(get: { settings.part.wifiOnlyDownloads }, set: settings.setWifiOnlyDownloads))
                // The core's `SmartDownloadsVm`: budget, kinds and the state; the host loop runs in `MusicSession`.
                SwiftlyRow(.navigation, symbol: "arrow.down.circle", title: Text("Smart Downloads"),
                           value: smart.budgetChoices.first(where: \.selected)?.label, action: { smartOpen = true })
            }
            // Key `library.downloaded_only` (synced, off by default): the library lists only what is on this iPhone.
            SettingGroup(title: "Wiedergabe") {
                SwiftlyRow(.toggle, symbol: "icloud.slash", title: Text("Nur Heruntergeladenes"),
                           isOn: Binding(get: { settings.part.downloadedOnly }, set: { on in
                               settings.setDownloadedOnly(on)
                               session.libraryModel().downloadedOnlyChanged()
                           }))
            }
            // The core's notice ("Nicht genug Speicherplatz.") stands under the group once and goes with the page.
            SettingGroup(title: "Speicher", footer: smart.notice) {
                // Through the one download host: the core decides what goes, the host runs its delete commands.
                SwiftlyRow(.navigation, symbol: "trash", title: Text("Alles Geladene entfernen"),
                           value: ByteCountFormatter.string(fromByteCount: Int64(clamping: smart.usedBytes), countStyle: .file),
                           dimmed: !removable,
                           action: removable ? { clearAsked = true } : nil)
            }
        }
        .overlay(alignment: .topTrailing) {
            MusicFullMenu(opened: $qualityOpen, title: "Qualität",
                          entries: settings.qualityLevels.map { QualityEntry(kbps: $0) },
                          label: { MusicQuality.name($0.kbps) },
                          isSelected: { $0.kbps == settings.part.qualityDownloadKbps },
                          select: { settings.setQualityDownload($0.kbps) })
        }
        .navigationDestination(isPresented: $smartOpen) { SmartDownloadsScreen() }
        .onDisappear { if smart.notice != nil { session.smartDownloads.dismissNotice() } }
        .overlay(alignment: .topTrailing) {
            MusicFullMenu(opened: $clearAsked, title: String(localized: "Alles Geladene entfernen?"),
                          answers: [MusicMenuAnswer(symbol: "trash", title: String(localized: "Entfernen"), cautionary: true) { session.smartDownloads.removeAll() }],
                          note: String(localized: "Alle geladenen Alben und Playlists verschwinden von diesem iPhone. Auf dem Server bleibt alles."))
        }
        #if DEBUG
        .task {
            let defaults = UserDefaults.standard
            let clear = defaults.string(forKey: "MusicProofSettingsAct") == "clear"
            let opensSmart = defaults.string(forKey: "MusicProofSettings") == "smart"
            guard clear || opensSmart else { return }
            try? await Task.sleep(for: .seconds(1.5))
            if clear { clearAsked = true } else { smartOpen = true }
        }
        #endif
    }
}

// MARK: Aussehen

/// "Aussehen": the looks and the colour from the cover.
private struct MusicLookPage: View {
    private var settings: MusicSettingsModel { AppCore.shared.session.settings }
    @Environment(\.wide) private var wide
    @Environment(\.horizontalSizeClass) private var sizeClass

    var body: some View {
        MusicSubpage(title: String(localized: "Aussehen")) {
            MusicLooks(margin: Theme.margin(wide: wide || Theme.isWide(sizeClass)))
                .padding(.top, Theme.firstGroupTrim + SwiftlyTokens.Spacing.sm)
            SettingGroup(title: "Farben") {
                // Key `appearance.cover_tint` (synced): `CoverTintFeeder.tint(for:)` returns nothing when off.
                SwiftlyRow(.toggle, symbol: "square.stack", title: Text("Farbe aus dem Cover"),
                           isOn: Binding(get: { settings.part.coverTint }, set: settings.setCoverTint))
            }
        }
    }
}

// MARK: Hilfe

/// "Hilfe" (the Player's `HilfeView`): "Fehler melden" as its own page, Discord, the licences in a group of their own.
private struct MusicHelpPage: View {
    @Environment(\.openURL) private var open
    @State private var reportOpen = false
    @State private var licensesOpen = false

    var body: some View {
        MusicSubpage(title: String(localized: "Hilfe")) {
            SettingGroup(title: "Problem") {
                SwiftlyRow(.navigation, symbol: "ladybug", title: Text("Fehler melden"), action: { reportOpen = true })
                SwiftlyRow(.navigation, symbol: "bubble.left.and.bubble.right", title: Text("Discord beitreten")) { open(Community.discord) }
            }
            SettingGroup(title: "Swiftly") {
                SwiftlyRow(.navigation, symbol: "text.book.closed", title: Text("Open-Source-Lizenzen"), action: { licensesOpen = true })
            }
        }
        .navigationDestination(isPresented: $reportOpen) { MusicReportPage() }
        .navigationDestination(isPresented: $licensesOpen) { MusicLicensesPage() }
        #if DEBUG
        .task {
            guard UserDefaults.standard.string(forKey: "MusicProofSettingsAct") == "share" else { return }
            try? await Task.sleep(for: .seconds(1))
            reportOpen = true
        }
        #endif
    }
}

/// "Fehler melden" (the Player's `ReportView`): the report on GitHub, or only the log file.
private struct MusicReportPage: View {
    @Environment(\.openURL) private var open
    /// "Protokoll teilen": the file the share sheet shows.
    @State private var logFile: MusicLogFile?

    var body: some View {
        MusicSubpage(title: String(localized: "Fehler melden")) {
            SettingGroup(title: "") {
                SwiftlyRow(.navigation, symbol: "ladybug", title: Text("Auf GitHub melden"), under: Text("Mit deiner App-Version")) {
                    open(MusicVersion.errorReport)
                }
                SwiftlyRow(.navigation, symbol: "doc.text", title: Text("Protokoll teilen"),
                           under: Text("Die letzte Stunde, ohne Zugangsdaten")) { logFile = MusicLogFile.write() }
            }
        }
        .sheet(item: $logFile) { file in MusicShareSheet(file: file.url).presentationDetents([.medium, .large]) }   // glass-ok: the system share sheet (UIActivityViewController) is the one system sheet we keep
        #if DEBUG
        .task {
            guard UserDefaults.standard.string(forKey: "MusicProofSettingsAct") == "share" else { return }
            try? await Task.sleep(for: .seconds(1.5))
            logFile = MusicLogFile.write()
        }
        #endif
    }
}

/// "Open-Source-Lizenzen": the Player's rows and texts, with the parts that are in Music. A row opens the part's page.
private struct MusicLicensesPage: View {
    private let parts = LicenseState.shared?.music ?? []
    @State private var shown: LicenseComponent?

    var body: some View {
        MusicSubpage(title: String(localized: "Open-Source-Lizenzen")) {
            // The frame pulls a settings group up under the title; neither of these is one.
            VStack(alignment: .leading, spacing: 0) {
                if parts.isEmpty {
                    Text("Die Lizenzliste fehlt in dieser Fassung. Du findest sie auf GitHub in THIRD-PARTY-NOTICES.md.")
                        .growing(SwiftlyTokens.TypeScale.labelRowTitle.size)
                        .foregroundStyle(Theme.fontQuiet)
                        .padding(.horizontal, Theme.margin(wide: false))
                } else {
                    CardView {
                        ForEach(parts) { part in
                            LicenseRow(title: part.name, under: part.subline, target: LicenseRoute(id: part.id), last: part.id == parts.last?.id)
                        }
                    }
                }
            }
            .padding(.top, Theme.firstGroupTrim)
        }
        // The settings push by state, not by value: a value link from here finds no page and shows the system's warning sign.
        .environment(\.placePush) { route in shown = (route as? LicenseRoute).flatMap { LicenseState.shared?.component(id: $0.id) } }
        .navigationDestination(item: $shown) { LicenseView(component: $0) }
    }
}

// MARK: Helpers

enum MusicQuality {
    static func name(_ kbps: UInt32) -> String {
        kbps == 0 ? String(localized: "Original") : String(localized: "\(kbps) kbit/s")
    }
}

enum MusicVersion {
    static var line: String {
        // The shared version with the device build's commit (`VersionNumber.outBundle`), as in Swiftly Player's settings.
        "Swiftly Music \(VersionNumber.outBundle)"
    }

    static var errorReport: URL {
        let v = ProcessInfo.processInfo.operatingSystemVersion
        return Community.errorReport(version: line, platform: "iOS \(v.majorVersion).\(v.minorVersion).\(v.patchVersion)")
    }
}

/// "Konto hinzufügen": the sign-in flow as a pushed page; when the account is added the page goes away by itself.
struct AddAccountScreen: View {
    let model: SignInModel
    /// The server in use, typed in already; empty starts at "Welchen Server hast du?".
    var address = ""
    /// iPad and Mac: the server in use is asked at once, with this account's headers, so the page starts at its people.
    var asks: AccountRow?
    @Environment(\.dismiss) private var back

    var body: some View {
        SignInScreen(model: model, preset: address, leave: { back() })
            .background(Theme.reason.ignoresSafeArea())
            .musicOwnHeader()
            .onAppear {
                model.reset()
                // Header values are credentials: they go to the core and nowhere else.
                if let asks { model.submitAddress(asks.serverAddress, headers: AppCore.shared.session.ownHeaders(account: asks.key)) }
            }
            // Left on the way: nothing goes on waiting for a code or a server.
            .onDisappear { if model.view.step != .signedIn { model.reset() } }
            .onChange(of: model.view.step) { _, step in if step == .signedIn { back() } }
    }
}

private extension AccountRow {
    /// The product name of the kind of server, the same in every language.
    static func serverName(_ account: AccountRow?) -> String {
        account?.kind == .subsonic ? "Navidrome" : "Jellyfin"
    }
}
