import JellyfinKit
import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

private typealias Window = SwiftlyWindowMetric

// The pages of the Mac's settings window: the same points, names and models as the iPhone's and the iPad's pages; a choice opens in
// its row, a number is a slider, an action is a button, and what has a page of its own on a phone stands here directly.

// MARK: Konto

struct WindowAccountPage: View {
    private let session = AppCore.shared.session
    @AppStorage(AskWhoListens.key) private var askAtLaunch = true
    /// Quick Connect for another device; its button stands only where the server offers it.
    @State private var approval = AppCore.shared.session.deviceApprovalModel()
    @Environment(\.windowOpen) private var open
    private var rows: [AccountRow] { session.accounts.rows }
    private var active: AccountRow? { rows.first(where: \.active) }

    var body: some View {
        WindowPage {
            SettingGroup(title: "Konten") {
                WideAccountSwitcher()
            }
            SettingGroup(title: "Hinzufügen") {
                SwiftlyRowButtons {
                    add("Konto hinzufügen", .addAccount)
                    add("Server hinzufügen", .addServer)
                    if approval.view.offered {
                        SwiftlyRowButton(Text(verbatim: approval.view.title), look: AppRow.look) { open(.quickConnect) }
                    }
                }
            }
            // Only with somebody to choose from.
            if rows.count > 1 {
                SettingGroup {
                    SwiftlyRow(.toggle, title: Text("Beim Start fragen, wer hört"), isOn: $askAtLaunch)
                }
            }
            SwiftlyRowButton(Text("Abmelden"), look: AppRow.look) { WideSettingsQuestions.shared.askSignOut() }
                .padding(.horizontal, Window.page)
                .padding(.top, Window.groupTop)
            MusicSupportGroup(window: true)
            #if SWIFTLY_SHARE
            if SupportModel.shared.connectsDevices {
                SettingGroup {
                    SwiftlyRow(.action, title: Text(verbatim: ShareWords.devices), action: { open(.devices) }).inWindow(.button(Text("Anzeigen")))
                }
            }
            #endif
        }
        .task { await approval.observe() }
        .task(id: active?.key) { approval.load() }
    }

    private func add(_ title: LocalizedStringKey, _ page: WideSettingsDeeper) -> some View {
        SwiftlyRowButton(Text(title), icon: Image(icon: "plus", size: Window.buttonGlyph), look: AppRow.look) { open(page) }
    }
}

// MARK: Wiedergabe

struct WindowPlaybackPage: View {
    private var settings: MusicSettingsModel { AppCore.shared.session.settings }

    var body: some View {
        let part = settings.part
        WindowPage {
            SettingGroup(title: "Klang") {
                WindowQualityRow(kbps: part.qualityWifiKbps) { settings.setQualityWifi($0) }
                SwiftlyRow(.toggle, title: Text("Lautstärke angleichen"), isOn: Binding(get: { part.loudnessLevelling }, set: settings.setLoudnessLevelling))
                SwiftlyRow(.action, title: Text("Überblenden"))
                    .inWindow(.slider(SwiftlyRowSteps(value: Double(part.crossfadeS), in: 0 ... Double(settings.crossfadeLevels.max() ?? 12),
                                                      label: { $0 == 0 ? String(localized: "Aus") : String(localized: "\(Int($0)) s") },
                                                      set: { settings.setCrossfade(UInt32($0)) })))
                SwiftlyRow(.action, title: Text("Equalizer"))
                    .inWindow(.menu(settings.eqPresets.map { preset in
                        SwiftlyRowChoice(id: "\(preset)", text: MusicSettingsWords.preset(preset), selected: part.eqPreset == preset) { settings.setEqPreset(preset) }
                    }))
                WideEqualizerBands(track: 126)   // token-lint: allow template: height of the bands in the window
                    .padding(.horizontal, SwiftlyTokens.Spacing.page)
                    .padding(.vertical, SwiftlyTokens.Spacing.md)
                    .opacity(part.eqPreset == .off ? 0.45 : 1)   // token-lint: allow template: bands of an equalizer that is off
            }
            SettingGroup(title: "Ablauf") {
                SwiftlyRow(.toggle, title: Text("Ähnliche Musik weiterspielen"), isOn: Binding(get: { part.autoplaySimilar }, set: settings.setAutoplaySimilar))
                SwiftlyRow(.toggle, title: Text("Songtexte aus dem Netz"), isOn: Binding(get: { part.lyricsOnline }, set: settings.setLyricsOnline))
                SwiftlyRow(.toggle, title: Text("Wiedergaben melden"), isOn: Binding(get: { part.scrobble }, set: settings.setScrobble))
                SwiftlyRow(.toggle, title: Text(verbatim: DeviceListModel.connectName), isOn: Binding(get: { part.swiftlyConnect }, set: settings.setSwiftlyConnect))
            }
        }
    }
}

private struct WindowQualityRow: View {
    let kbps: UInt32
    let set: (UInt32) -> Void

    var body: some View {
        SwiftlyRow(.action, title: Text("Qualität"))
            .inWindow(.menu(AppCore.shared.session.settings.qualityLevels.map { level in
                SwiftlyRowChoice(id: String(level), text: MusicQuality.name(level), selected: level == kbps) { set(level) }
            }))
    }
}

// MARK: Geladen

struct WindowDownloadPage: View {
    private let session = AppCore.shared.session
    @State private var downloaded = AppCore.shared.session.downloadedModel()
    @State private var free: Int64?
    private var settings: MusicSettingsModel { session.settings }
    private var smart: SmartDownloadsView { session.smartDownloads.view }
    private var on: Bool { smart.settings.budget != .off }

    var body: some View {
        WindowPage {
            // The core's notice ("Nicht genug Speicherplatz.") stands under the group once and goes with the page.
            SettingGroup(title: "Speicher", footer: smart.notice) {
                space
                let budgets = smart.budgetChoices.filter { $0.budget != .off }
                SwiftlyRow(.action, title: Text("Höchstens"))
                    .inWindow(.slider(SwiftlyRowSteps(budgets.map { choice in
                        SwiftlyRowChoice(id: choice.label, text: choice.label, selected: choice.selected) { settings.setSmartBudget(choice.budget) }
                    })))
                    .disabled(!on)
            }
            SettingGroup(title: "Laden") {
                WindowQualityRow(kbps: settings.part.qualityDownloadKbps) { settings.setQualityDownload($0) }
                SwiftlyRow(.toggle, title: Text("Nur Heruntergeladenes"), isOn: Binding(get: { settings.part.downloadedOnly }, set: { on in
                    settings.setDownloadedOnly(on)
                    session.libraryModel().downloadedOnlyChanged()
                }))
            }
            SettingGroup(title: "Automatisch laden") {
                SwiftlyRow(.toggle, title: Text(verbatim: smart.title),
                           isOn: Binding(get: { on }, set: { settings.setSmartBudget($0 ? MusicSettingsScreen.firstBudget(smart) : .off) }))
                ForEach(smart.kindChoices, id: \.kind) { choice in
                    SwiftlyRow(.toggle, title: Text(verbatim: choice.label),
                               isOn: Binding(get: { on && choice.on }, set: { settings.setSmartKind(choice.kind, on: $0) }))
                        .disabled(!on)
                }
            }
            if on { SmartDownloadsStatus(model: session.smartDownloads) }
        }
        .onAppear { session.smartDownloads.foreground() }
        .task { await downloaded.start() }
        .task { await downloaded.observe() }
        .task(id: smart.usedBytes) {
            downloaded.load()
            free = try? URL.documentsDirectory.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey]).volumeAvailableCapacityForImportantUsage
        }
        .onDisappear { if smart.notice != nil { session.smartDownloads.dismissNotice() } }
    }

    /// How much lies here, how much room is left, and the way to be rid of it.
    private var space: some View {
        let used = Double(smart.usedBytes), whole = used + Double(free ?? 0)
        return VStack(alignment: .leading, spacing: SwiftlyTokens.Spacing.md) {
            Capsule().fill(Window.sliderRest.color)
                .frame(height: 8)   // token-lint: allow template: bar of the space used
                .overlay(alignment: .leading) {
                    GeometryReader { box in
                        // Something is there: it shows, however little.
                        Capsule().fill(Theme.accent).frame(width: used > 0 && whole > 0 ? max(box.size.width * used / whole, box.size.height) : 0)
                    }
                }
                .accessibilityHidden(true)
            HStack(spacing: SwiftlyTokens.Spacing.lg) {
                Text("\(MusicSettingsWords.size(smart.usedBytes)) geladen").foregroundStyle(Theme.font)
                if let free { Text("\(MusicSettingsWords.size(UInt64(max(free, 0)))) frei").foregroundStyle(Theme.fontQuiet) }
                Spacer(minLength: 0)
                SwiftlyRowButton(Text("Alles entfernen"), look: AppRow.look, action: askRemoveAll)
                    .disabled(!session.smartDownloads.canRemoveAll || smart.usedBytes == 0)
            }
            .windowText(Window.rowValue)
            .monospacedDigit()
        }
        .padding(Window.rowInset)
    }

    private func askRemoveAll() {
        WideDownloadSettingsPage.askRemoveAll(songs: downloaded.view.songs, size: MusicSettingsWords.size(smart.usedBytes))
    }
}

// MARK: Aussehen

struct WindowLookPage: View {
    private var settings: MusicSettingsModel { AppCore.shared.session.settings }

    var body: some View {
        WindowPage {
            MusicLooks(margin: Window.page, grid: true)
                .padding(.top, Window.groupTop)
            SettingGroup(title: "Darstellung") {
                SwiftlyRow(.toggle, title: Text("Farbe aus dem Cover"), isOn: Binding(get: { settings.part.coverTint }, set: settings.setCoverTint))
            }
        }
    }
}

// MARK: Server

struct WindowServerPage: View {
    private let session = AppCore.shared.session
    @Environment(\.musicSignInAgain) private var signInAgain
    @State private var answer: ConnectionCheck?
    /// Counts up for every check.
    @State private var check = 0
    private var active: AccountRow? { session.accounts.rows.first(where: \.active) }

    var body: some View {
        WindowPage {
            SettingGroup(verbatim: active?.serverName ?? "") {
                SwiftlyRow(.action, title: Text(verbatim: active?.service.brandName ?? ""), action: { answer = nil; check += 1 })
                    .inWindow(.button(Text("Prüfen (Knopf)"), value: state))
                SwiftlyRow(.action, title: Text("Neu anmelden"), action: { signInAgain() })
                    .inWindow(.button(Text("Anmelden")))
                if session.requests.isPossible {
                    SwiftlyRow(.toggle, title: Text("Anfragen (Bereich)"), isOn: Binding(get: { session.requests.wanted }, set: { session.requests.wanted = $0 }))
                }
            }
            SettingGroup(title: "Eigene Header") { WindowHeaders(account: active?.key ?? "").id(active?.key) }
        }
        .task(id: "\(active?.key ?? "") \(check)") {
            answer = nil
            let result = await session.checkConnection()
            if !Task.isCancelled { answer = result }
        }
    }

    private var state: Text {
        switch answer {
        case nil: Text(verbatim: "…")
        case .ok(let ms, _): Text("Verbunden · \(Int(ms)) ms")
        case .unauthorized: Text("Nicht angemeldet")
        case .unreachable, .error: Text("Nicht erreichbar")
        }
    }
}

/// The names of the headers, every value as dots only; plus and minus under them. A second click on a row replaces its value.
private struct WindowHeaders: View {
    let account: String
    @State private var headers: [SwiftlyMusicCore.OwnHeader] = []
    @State private var chosen: String?
    private static let row: CGFloat = 32   // token-lint: allow template: row of the table

    var body: some View {
        VStack(spacing: 0) {
            line(Text("Name"), Text("Wert"), quiet: true)
            divider
            ForEach(headers, id: \.name) { header in
                Button {
                    if chosen == header.name { ask(header) } else { chosen = header.name }
                } label: {
                    line(Text(verbatim: header.name), Text(verbatim: WideHeadersPage.dots), quiet: false)
                        .background(Window.fill.color.opacity(chosen == header.name ? 1 : 0))
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(Text(verbatim: header.name))
                .accessibilityAddTraits(chosen == header.name ? .isSelected : [])
            }
            if !headers.isEmpty { divider }
            HStack(spacing: 2) {   // token-lint: allow template: the table's two buttons
                tool("plus", Text("Header hinzufügen")) { ask(nil) }
                tool("minus", Text("Header entfernen")) {
                    if let header = headers.first(where: { $0.name == chosen }) { WideOwnHeaders.remove(header, account: account); load() }
                }
                .disabled(chosen == nil)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, SwiftlyTokens.Spacing.sm)
            .frame(height: Self.row)
        }
        .onAppear(perform: load)
    }

    private func line(_ name: Text, _ value: Text, quiet: Bool) -> some View {
        HStack(spacing: SwiftlyTokens.Spacing.md) {
            name.frame(maxWidth: .infinity, alignment: .leading)
            value.frame(maxWidth: .infinity, alignment: .leading)
        }
        .windowText(quiet ? Window.rowUnder : Window.rowValue)
        .lineLimit(1)
        .foregroundStyle(quiet ? Theme.fontQuiet : Theme.font)
        .padding(.horizontal, Window.rowInset)
        .frame(height: Self.row)
    }

    private var divider: some View { Window.line.color.frame(height: SwiftlyTokens.Size.edgeHairline).accessibilityHidden(true) }

    private func tool(_ symbol: String, _ label: Text, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(icon: symbol, size: Window.roundGlyph).font(.app(size: Window.roundGlyph)).foregroundStyle(Theme.fontQuiet)
                .frame(width: Window.button, height: Window.button).contentShape(Rectangle())
        }
        .buttonStyle(Theme.PressButton())
        .accessibilityLabel(label)
    }

    private func load() {
        headers = AppCore.shared.session.ownHeaders(account: account)
        if !headers.contains(where: { $0.name == chosen }) { chosen = nil }
    }

    private func ask(_ header: SwiftlyMusicCore.OwnHeader?) { WideOwnHeaders.ask(header, account: account, changed: load) }
}

// MARK: Hilfe

struct WindowHelpPage: View {
    @Environment(\.openURL) private var openURL
    @Environment(\.windowOpen) private var open
    @State private var logFile: MusicLogFile?

    var body: some View {
        WindowPage {
            SettingGroup(title: "Problem") {
                action("Fehler melden", "Melden") { openURL(MusicVersion.errorReport) }
                action("Protokoll der letzten Stunde", "Teilen") { logFile = MusicLogFile.write() }
                action("Discord", "Beitreten") { openURL(Community.discord) }
            }
            SettingGroup(title: "Swiftly") {
                SwiftlyRow(.value, title: Text("Version"), value: VersionNumber.outBundle)
                action("Was ist neu", "Anzeigen") { open(.news) }
                if let rating = WideHelpPage.rating { action("Swiftly bewerten", "Bewerten") { openURL(rating) } }
                action("Open-Source-Lizenzen", "Anzeigen") { open(.licenses) }
            }
        }
        .sheet(item: $logFile) { file in MusicShareSheet(file: file.url).presentationDetents([.medium, .large]) }   // glass-ok: the system share sheet (UIActivityViewController) is the one system sheet we keep
    }

    private func action(_ title: LocalizedStringKey, _ verb: LocalizedStringKey, run: @escaping () -> Void) -> some View {
        SwiftlyRow(.action, title: Text(title), action: run).inWindow(.button(Text(verb)))
    }
}
