import SwiftlyDesign
import SwiftlyMusicCore
import SwiftUI

/// "Downloads": what loads and how, what the library shows, the space used and removing everything.
struct WideDownloadSettingsPage: View {
    private let session = AppCore.shared.session
    /// Counts the songs on the device.
    @State private var downloaded = AppCore.shared.session.downloadedModel()
    private var settings: MusicSettingsModel { session.settings }
    private var smart: SmartDownloadsView { session.smartDownloads.view }
    private var size: String { MusicSettingsWords.size(smart.usedBytes) }
    /// Nothing here, nothing to remove.
    private var removable: Bool { session.smartDownloads.canRemoveAll && smart.usedBytes > 0 }

    var body: some View {
        WideSettingsFrame(title: String(localized: "Downloads")) {
            SettingGroup(title: "Laden") {
                WideDeeperRow(page: .qualityDownload, symbol: "tray.and.arrow.down", title: Text("Qualität"), value: MusicQuality.name(settings.part.qualityDownloadKbps))
                SwiftlyRow(.toggle, symbol: "wifi", title: Text("Nur über WLAN"),
                           isOn: Binding(get: { settings.part.wifiOnlyDownloads }, set: settings.setWifiOnlyDownloads))
                WideDeeperRow(page: .smartDownloads, symbol: "arrow.down.circle", title: Text("Smart Downloads"),
                              value: smart.budgetChoices.first(where: \.selected)?.label)
            }
            SettingGroup(title: "Wiedergabe") {
                SwiftlyRow(.toggle, symbol: "icloud.slash", title: Text("Nur Heruntergeladenes"),
                           isOn: Binding(get: { settings.part.downloadedOnly }, set: { on in
                               settings.setDownloadedOnly(on)
                               session.libraryModel().downloadedOnlyChanged()
                           }))
            }
            // The core's notice ("Nicht genug Speicherplatz.") stands under the group once and goes with the page.
            SettingGroup(title: "Speicher", footer: smart.notice) {
                SwiftlyRow(.value, symbol: "internaldrive", title: Text("Geladen"),
                           under: downloaded.view.songs.isEmpty ? nil : Text(verbatim: downloaded.view.songs), value: size)
                SwiftlyRow(.navigation, symbol: "trash", title: Text("Alles Geladene entfernen"), dimmed: !removable,
                           action: removable ? { Self.askRemoveAll(songs: downloaded.view.songs, size: size) } : nil)
            }
        }
        .task { await downloaded.start() }
        .task { await downloaded.observe() }
        // Something finished or went away: count again.
        .onChange(of: smart.usedBytes) { downloaded.load() }
        .onDisappear { if smart.notice != nil { session.smartDownloads.dismissNotice() } }
    }

    static func askRemoveAll(songs: String, size: String) {
        let gone = [songs, size].filter { !$0.isEmpty }.joined(separator: ", ")
        // The core deletes this account's files on this device and nothing on the server (`Intent::RemoveAll`).
        WideSettingsQuestions.shared.confirm = WideSettingsQuestions.Confirm(
            title: String(localized: "Alles Geladene entfernen?"),
            text: String(localized: "\(gone). Auf dem Server bleibt alles."),
            button: String(localized: "Entfernen")) { AppCore.shared.session.smartDownloads.removeAll() }
    }
}

/// "Smart Downloads": how much, which kinds, and how it is going.
struct WideSmartDownloadsPage: View {
    private let session = AppCore.shared.session
    private var view: SmartDownloadsView { session.smartDownloads.view }
    private var on: Bool { view.settings.budget != .off }

    var body: some View {
        WideSettingsFrame(title: view.title, flush: true) {
            SettingGroup {
                WideDeeperRow(page: .smartBudget, symbol: "internaldrive", title: Text("Höchstens"), value: view.budgetChoices.first(where: \.selected)?.label)
            }
            SettingGroup(title: "Automatisch laden") {
                ForEach(view.kindChoices, id: \.kind) { choice in
                    SwiftlyRow(.toggle, symbol: MusicSettingsWords.symbol(choice.kind), title: Text(verbatim: choice.label),
                               isOn: Binding(get: { on && choice.on }, set: { session.settings.setSmartKind(choice.kind, on: $0) }))
                        .disabled(!on)
                }
            }
            if on { SmartDownloadsStatus(model: session.smartDownloads) }
        }
        .onAppear { session.smartDownloads.foreground() }
    }
}

/// "Höchstens".
struct WideSmartBudgetPage: View {
    private let session = AppCore.shared.session
    private var choices: [SmartBudgetChoice] { session.smartDownloads.view.budgetChoices }

    var body: some View {
        WideChoicePage(title: String(localized: "Höchstens"), choices: choices.map(\.budget),
                       label: { budget in choices.first { $0.budget == budget }?.label ?? "" },
                       isSelected: { budget in choices.first { $0.budget == budget }?.selected ?? false },
                       select: { session.settings.setSmartBudget($0) })
    }
}
