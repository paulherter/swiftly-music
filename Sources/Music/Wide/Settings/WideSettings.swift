import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

/// The pages of the list on the left.
enum WideSettingsPage: Hashable {
    case konto, downloads, wiedergabe, aussehen, server, hilfe
    #if SWIFTLY_SHARE
    case devices
    #endif
}

/// The pages behind a row of the right column.
enum WideSettingsDeeper: Hashable {
    case addAccount, addServer, quickConnect
    case qualityWifi, qualityCellular, qualityDownload, crossfade, equalizer
    case smartDownloads, smartBudget
    case headers
    case report, news, licenses
    #if SWIFTLY_SHARE
    case devices
    #endif
}

/// Where the settings open next time, and only then.
@MainActor
final class WideSettingsDoor {
    static let shared = WideSettingsDoor()
    var page: WideSettingsPage?
    var deeper: WideSettingsDeeper?

    func take() -> (WideSettingsPage?, WideSettingsDeeper?) {
        defer { page = nil; deeper = nil }
        return (page, deeper)
    }
}

/// **"Profil" on the iPad**: the Player's two columns (`ProfileSplit`), the list on the left and the chosen page on the
/// right. One page fades into the next; a page behind a row is pushed in the right column alone. The rows are bound to the same
/// models as the iPhone's settings (`MusicSettingsScreen`).
struct WideSettings: View {
    @State private var shown = Self.firstShown
    /// Builds the column anew: the chosen row was tapped again.
    @State private var visit = 0
    @State private var start = Self.firstStart

    var body: some View {
        ProfileSplit(shown: AnyHashable(shown), visit: visit, swap: SwiftlyMotion.animation(.toggle, reduceMotion: Theme.motionReduced),
                     drive: { show($0) }) {
            WideSettingsList()
        } column: {
            ProfileColumnStack(start: start) {
                Self.page(shown)
                    .environment(\.padColumnRoot, true)
                    .navigationDestination(for: WideSettingsDeeper.self) { Self.deeper($0).environment(\.padColumnRoot, false) }
                    .navigationDestination(for: LicenseRoute.self) { route in
                        if let component = LicenseState.shared?.component(id: route.id) {
                            LicenseView(component: component).environment(\.padColumnRoot, false)
                        }
                    }
            }
        }
        .background(Theme.reason.ignoresSafeArea())
        .environment(\.wide, true)
        .overlay { WideSettingsWindows() }
        .onDisappear { WideSettingsQuestions.shared.close() }
        .onChange(of: MusicSupport.shared.looksAsked, initial: true) { _, asked in if asked { show(WideSettingsPage.aussehen) } }
    }

    private func show(_ route: any Hashable) {
        guard let next = route as? WideSettingsPage else { return }
        start = NavigationPath()
        // The marked row again: back from a deeper page to the row's own.
        if next == shown { visit += 1 }
        shown = next
    }

    @ViewBuilder static func page(_ shown: WideSettingsPage) -> some View {
        switch shown {
        case .konto: WideAccountPage()
        case .downloads: WideDownloadSettingsPage()
        case .wiedergabe: WidePlaybackPage()
        case .aussehen: WideLookPage()
        case .server: WideServerPage()
        case .hilfe: WideHelpPage()
        #if SWIFTLY_SHARE
        case .devices: ConnectedDevicesView()
        #endif
        }
    }

    @ViewBuilder static func deeper(_ page: WideSettingsDeeper) -> some View {
        switch page {
        case .addAccount: WideAddAccountPage(knownServer: true)
        case .addServer: WideAddAccountPage(knownServer: false)
        case .quickConnect: WideQuickConnectPage()
        case .qualityWifi: WideQualityPage(kind: .wifi)
        case .qualityCellular: WideQualityPage(kind: .cellular)
        case .qualityDownload: WideQualityPage(kind: .download)
        case .crossfade: WideCrossfadePage()
        case .equalizer: WideEqualizerPage()
        case .smartDownloads: WideSmartDownloadsPage()
        case .smartBudget: WideSmartBudgetPage()
        case .headers: WideHeadersPage()
        case .report: WideReportPage()
        case .news: WideNewsPage()
        case .licenses: WideLicensesPage()
        #if SWIFTLY_SHARE
        case .devices: ConnectedDevicesView()
        #endif
        }
    }

    /// "Konto"; the proof hook `-MusicProofSettings playback|eq|offline|smart|look|server|help|licenses|licenses:<id>` starts elsewhere.
    static var firstShown: WideSettingsPage {
        #if DEBUG
        switch UserDefaults.standard.string(forKey: "MusicProofSettings") {
        case "playback", "eq": return .wiedergabe
        case "offline", "smart": return .downloads
        case "look": return .aussehen
        case "server": return .server
        case "help": return .hilfe
        #if SWIFTLY_SHARE
        case "devices": return .devices
        #endif
        case let place? where place.hasPrefix("licenses"): return .hilfe
        default: break
        }
        #endif
        return .konto
    }

    static var firstDeeper: WideSettingsDeeper? {
        #if DEBUG
        if UserDefaults.standard.string(forKey: "MusicProofSettings")?.hasPrefix("licenses") == true { return .licenses }
        #endif
        return nil
    }

    static var firstStart: NavigationPath {
        #if DEBUG
        switch UserDefaults.standard.string(forKey: "MusicProofSettings") {
        // In the Mac's window both stand on their area's page.
        case "eq" where !WideMetric.desktop: return NavigationPath([WideSettingsDeeper.equalizer])
        case "smart" where !WideMetric.desktop: return NavigationPath([WideSettingsDeeper.smartDownloads])
        case let place? where place.hasPrefix("licenses"):
            var path = NavigationPath([WideSettingsDeeper.licenses])
            if let id = place.split(separator: ":").dropFirst().first { path.append(LicenseRoute(id: String(id))) }
            return path
        default: break
        }
        #endif
        return NavigationPath()
    }
}

/// The list on the left: the account, Downloads, the switches, one row per page, the version.
private struct WideSettingsList: View {
    @Environment(\.profileDrive) private var drive
    @Environment(\.profileShown) private var shown
    @State private var cardHovered = false
    private let session = AppCore.shared.session
    private var settings: MusicSettingsModel { session.settings }
    private var smart: SmartDownloadsView { session.smartDownloads.view }
    private var active: AccountRow? { session.accounts.rows.first(where: \.active) }

    private var cardGround: Color {
        if shown == AnyHashable(WideSettingsPage.konto) { return SwiftlyTokens.Colors.surfaceSelected.color }
        return cardHovered ? SwiftlyTokens.Colors.surfaceHover.color : .clear
    }

    var body: some View {
        ZStack(alignment: .top) {
            Theme.reason.ignoresSafeArea()
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    MusicAccountCard(account: active, many: false, open: { drive?(WideSettingsPage.konto) }, pick: {}, ground: cardGround)
                        .modifier(WideHover(on: $cardHovered))
                        .animation(SwiftlyMotion.animation(.toggle, reduceMotion: Theme.motionReduced), value: cardHovered)
                        .padding(.top, SwiftlyTokens.Spacing.sm)
                    MusicSupportGroup()
                    #if SWIFTLY_SHARE
                    if SupportModel.shared.connectsDevices {
                        SettingGroup {
                            ProfileLink(value: WideSettingsPage.devices) {
                                SwiftlyRow(.navigation, symbol: "laptopcomputer", title: Text(verbatim: ShareWords.devices), hovers: true)
                            }
                            .buttonStyle(Theme.PressRow())
                            .accessibilityAddTraits(shown == AnyHashable(WideSettingsPage.devices) ? .isSelected : [])
                        }
                    }
                    #endif
                    SettingGroup {
                        row(.downloads, "arrow.down.circle", "Downloads", MusicSettingsWords.size(smart.usedBytes))
                    }
                    SettingGroup(title: "Funktionen") {
                        SwiftlyRow(.toggle, symbol: "arrow.down.circle", title: Text("Smart Downloads"),
                                   isOn: Binding(get: { smart.settings.budget != .off },
                                                 set: { on in settings.setSmartBudget(on ? MusicSettingsScreen.firstBudget(smart) : .off) }))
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
                        row(.wiedergabe, "play", "Wiedergabe", MusicQuality.name(settings.part.qualityWifiKbps))
                        row(.aussehen, "paintpalette", "Aussehen")
                        row(.server, "server.rack", "Server", active?.serverName)
                    }
                    SettingGroup { row(.hilfe, "lifepreserver", "Hilfe") }
                    MusicVersionFooter()
                }
                .padding(.bottom, SwiftlyTokens.Spacing.xl + SwiftlyTokens.Spacing.lg)
            }
            .scrollIndicators(.hidden)
            .safeAreaInset(edge: .top, spacing: 0) {
                // As high as the right column's title (`FadingUnderSubpageHeader`): a taller row here set "Profil" 3 pt lower.
                SwiftlyHeaderTitle(Text("Profil"))
                    .foregroundStyle(Theme.font)
                    .accessibilityAddTraits(.isHeader)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, Theme.margin(wide: true))
                    .padding(.top, Theme.placeHeaderTop(columns: true))
                    .padding(.bottom, SwiftlyTokens.Spacing.md)
                    .background(Theme.reason)
            }
        }
    }

    private func row(_ page: WideSettingsPage, _ symbol: String, _ title: LocalizedStringKey, _ value: String? = nil) -> some View {
        ProfileLink(value: page) { SwiftlyRow(.navigation, symbol: symbol, title: Text(title), value: value, hovers: true) }
            .buttonStyle(Theme.PressRow())
            .accessibilityAddTraits(shown == AnyHashable(page) ? .isSelected : [])
    }
}

// MARK: Parts of the right column

/// A page of the right column: the iPhone's settings frame, 854 wide at most from the column's left edge.
struct WideSettingsFrame<Content: View>: View {
    let title: String
    var width = WideMetric.settings
    /// The first group has no heading.
    var flush = false
    @ViewBuilder let content: () -> Content
    @Environment(\.padColumnRoot) private var root

    @Environment(\.swiftlyRowSize) private var place

    var body: some View {
        // The Mac's window says the title in its own row.
        if place == .window { WindowPage(content: content) } else { MusicSubpage(title: title, column: width, flush: flush && !root, content: content) }
    }
}

/// A row of the right column that opens a page behind it.
struct WideDeeperRow: View {
    let page: WideSettingsDeeper
    let symbol: String?
    let title: Text
    var under: Text?
    var value: String?

    var body: some View {
        PlacePushLink(value: page) { SwiftlyRow(.navigation, symbol: symbol, title: title, under: under, value: value, hovers: true) }
            .buttonStyle(Theme.PressRow())
    }
}

/// A page that is one choice: every value a row, the chosen one with its check. A tap chooses and stays.
struct WideChoicePage<Choice: Hashable>: View {
    let title: String
    let choices: [Choice]
    let label: (Choice) -> String
    let isSelected: (Choice) -> Bool
    let select: (Choice) -> Void

    var body: some View {
        WideSettingsFrame(title: title, flush: true) {
            SettingGroup {
                ForEach(choices, id: \.self) { choice in
                    let chosen = isSelected(choice)
                    SwiftlyRow(.action, title: Text(verbatim: label(choice)), action: {
                        guard !chosen else { return }
                        SwiftlyHaptics.select()
                        select(choice)
                    }, custom: {
                        if chosen {
                            Image(icon: "checkmark", size: Theme.rowSymbolSize)
                                .font(.app(size: Theme.rowSymbolSize))
                                .foregroundStyle(Theme.accent)
                                .accessibilityHidden(true)
                        }
                    })
                    .accessibilityAddTraits(chosen ? .isSelected : [])
                }
            }
        }
    }
}
