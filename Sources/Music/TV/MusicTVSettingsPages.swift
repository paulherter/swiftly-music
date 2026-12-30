import JellyfinKit
import SwiftUI
import SwiftlyDesign
import SwiftlyMusicCore

/// **Where the help page leads.** The addresses are the shared ones (`Community`); what Swiftly Music points to is named here and
/// nowhere else.
enum MusicTVContact {
    static var version: String { "Swiftly Music \(VersionNumber.outBundle)" }

    /// "Fehler melden": change this one to send the reports elsewhere, together with the short form to type.
    static var report: URL {
        let v = ProcessInfo.processInfo.operatingSystemVersion
        return Community.errorReport(version: "Music \(VersionNumber.outBundle)",
                                     platform: "tvOS \(v.majorVersion).\(v.minorVersion).\(v.patchVersion)")
    }
    static let reportShort = Community.errorShort
    /// Music's page in the App Store. It has none yet, and `Community.appStoreRating` is the Player's: the row waits for it.
    static let rating: URL? = nil
}

/// The values of the rows.
enum MusicTVSettingsWords {
    static func quality(_ kbps: UInt32) -> String {
        kbps == 0 ? String(localized: "Original") : String(localized: "\(String(kbps)) kbit/s")
    }

    static func fade(_ seconds: UInt32) -> String {
        seconds == 0 ? String(localized: "Aus") : String(localized: "\(Int(seconds)) Sekunden")
    }

    static func connection(_ check: ConnectionCheck) -> String {
        switch check {
        case .ok(let ms, _): "\(ms) ms"
        case .unauthorized: String(localized: "Nicht angemeldet")
        case .unreachable, .error: String(localized: "Nicht erreichbar")
        }
    }
}

/// The round picture at the start of an account's row.
struct MusicTVSettingsFace: View {
    let account: AccountRow
    var body: some View { SwiftlyAvatar(name: account.userName, image: account.picture, size: TVSpec.accountStripCircle) }
}

// MARK: - Konto

struct MusicTVAccountPage: View {
    let desk: MusicTVSettingsDesk
    let approval: DeviceApprovalModel
    @AppStorage(AskWhoListens.key) private var asks = true

    var body: some View {
        let rows = desk.session.accounts.rows
        SettingGroup(title: "Konten") {
            ForEach(rows, id: \.key) { row in
                SwiftlyRow(.action, mark: MusicTVSettingsFace(account: row), title: Text(verbatim: row.userName),
                           under: Text(verbatim: row.settingsLine),
                           trailingIcon: row.active ? Image(icon: "checkmark", size: MusicTVSettingsSpec.check) : nil,
                           size: AppRow.size, look: AppRow.look) {
                    if !row.active { desk.session.switchTo(account: row.key) }
                }
                .accessibilityAddTraits(row.active ? .isSelected : [])
                .settingsSpot(.account(row.key), desk)
            }
        }
        SettingGroup(title: "Hinzufügen") {
            SwiftlyRow(.navigation, symbol: "plus", title: Text("Konto hinzufügen")) {
                desk.open(.addAccount(address: desk.active?.serverAddress ?? ""))
            }
            .settingsSpot(.addAccount, desk)
            SwiftlyRow(.navigation, symbol: "server.rack", title: Text("Server hinzufügen")) { desk.open(.addServer) }
                .settingsSpot(.addServer, desk)
            // The core says whether this server approves other devices at all; Navidrome never does.
            if approval.view.offered {
                SwiftlyRow(.navigation, symbol: "rectangle.and.text.magnifyingglass", title: Text(verbatim: approval.view.title)) { desk.open(.approve) }
                    .settingsSpot(.approve, desk)
            }
        }
        if rows.count > 1 {
            SettingGroup {
                SwiftlyRow(.toggle, symbol: "person.2", title: Text("Beim Start fragen, wer hört"), isOn: $asks)
                    .settingsSpot(.askAtLaunch, desk)
            }
        }
        SettingGroup {
            SwiftlyRow(.action, symbol: "rectangle.portrait.and.arrow.right", title: Text("Abmelden")) {
                if let active = desk.active { desk.show(.signOut(active)) }
            }
            .settingsSpot(.signOut, desk)
        }
    }
}

// MARK: - Wiedergabe

struct MusicTVPlaybackPage: View {
    let desk: MusicTVSettingsDesk

    private var settings: MusicSettingsModel { desk.session.settings }

    var body: some View {
        let part = settings.part
        SettingGroup(title: "Klang") {
            SwiftlyRow(.choice, symbol: "wifi", title: Text("Qualität"), value: MusicTVSettingsWords.quality(part.qualityWifiKbps)) {
                let levels = settings.qualityLevels
                choose(.quality, levels, settings.part.qualityWifiKbps, MusicTVSettingsWords.quality) { settings.setQualityWifi($0) }
            }
            .settingsSpot(.quality, desk)
        }
        SettingGroup(title: "Ablauf") {
            SwiftlyRow(.toggle, symbol: "music.note.list", title: Text("Ähnliche Musik weiterspielen"),
                       isOn: Binding(get: { settings.part.autoplaySimilar }, set: settings.setAutoplaySimilar))
                .settingsSpot(.similar, desk)
            SwiftlyRow(.toggle, symbol: "speaker.wave.2", title: Text("Lautstärke angleichen"),
                       isOn: Binding(get: { settings.part.loudnessLevelling }, set: settings.setLoudnessLevelling))
                .settingsSpot(.loudness, desk)
            SwiftlyRow(.choice, symbol: "arrow.left.and.right", title: Text("Überblenden"), value: MusicTVSettingsWords.fade(part.crossfadeS)) {
                choose(.crossfade, fades, settings.part.crossfadeS, MusicTVSettingsWords.fade) { settings.setCrossfade($0) }
            }
            .settingsSpot(.crossfade, desk)
            SwiftlyRow(.choice, symbol: "slider.horizontal.3", title: Text("Equalizer"), value: MusicSettingsWords.preset(part.eqPreset)) {
                choose(.equalizer, presets, settings.part.eqPreset, MusicSettingsWords.preset) { settings.setEqPreset($0) }
            }
            .settingsSpot(.equalizer, desk)
        }
        SettingGroup(title: "Songtext") {
            SwiftlyRow(.toggle, symbol: "globe", title: Text("Songtexte aus dem Netz"),
                       isOn: Binding(get: { settings.part.lyricsOnline }, set: settings.setLyricsOnline))
                .settingsSpot(.lyricsOnline, desk)
        }
        SettingGroup(title: "Server") {
            SwiftlyRow(.toggle, symbol: "chart.bar", title: Text("Wiedergaben melden"),
                       isOn: Binding(get: { settings.part.scrobble }, set: settings.setScrobble))
                .settingsSpot(.scrobble, desk)
        }
    }

    /// Every two seconds; an odd value set on another device stays in the list as long as it counts.
    private var fades: [UInt32] {
        settings.crossfadeLevels.filter { $0.isMultiple(of: 2) || $0 == settings.part.crossfadeS }
    }

    /// The bands are not set on Apple TV: "Eigene" stands here only for who made them elsewhere.
    private var presets: [EqPreset] {
        let own = settings.part.eqPreset == .custom || settings.part.eqCustom.contains { $0 != 0 }
        return settings.eqPresets.filter { $0 != .custom || own }
    }

    private func choose<Value: Equatable>(_ spot: MusicTVSettingsSpot, _ values: [Value], _ now: Value, _ name: (Value) -> String,
                                          set: @escaping (Value) -> Void) {
        desk.show(.choice(MusicTVChoice(spot: spot, names: values.map(name), chosen: values.firstIndex(of: now)) { set(values[$0]) }))
    }
}

// MARK: - Aussehen

struct MusicTVLookPage: View {
    let desk: MusicTVSettingsDesk
    private var settings: MusicSettingsModel { desk.session.settings }
    private var store: LookStore { .shared }

    var body: some View {
        SettingGroup(title: "Farben") {
            SwiftlyRow(.navigation, symbol: "paintpalette", title: Text("Look"), value: store.saved.look.name) { desk.open(.looks) }
                .settingsSpot(.look, desk)
            SwiftlyRow(.toggle, symbol: "square.stack", title: Text("Farbe aus dem Cover"),
                       isOn: Binding(get: { settings.part.coverTint }, set: settings.setCoverTint))
                .settingsSpot(.coverTint, desk)
        }
    }
}

// MARK: - Server

struct MusicTVServerPage: View {
    let desk: MusicTVSettingsDesk
    /// Counts the presses; each starts one check.
    @State private var asked = 0
    @State private var checking = false
    @State private var result: String?

    var body: some View {
        let active = desk.active
        SettingGroup(title: "Server") {
            SwiftlyRow(.value, symbol: "server.rack", title: Text(verbatim: active?.serverName ?? ""), value: active?.serverKind)
            // The ring takes the value's place; the row and with it the focus stay.
            SwiftlyRow(.action, symbol: "powerplug", title: Text("Verbindung prüfen"), value: checking ? nil : result,
                       action: { if !checking { asked += 1 } }) {
                if checking { MusicTVRowRing() }
            }
            .settingsSpot(.check, desk)
            SwiftlyRow(.navigation, symbol: "key", title: Text("Neu anmelden")) {
                if let active = desk.active { desk.open(.signInAgain(active)) }
            }
            .settingsSpot(.signInAgain, desk)
        }
        .task(id: asked) {
            guard asked > 0 else { return }
            checking = true
            let answer = MusicTVSettingsWords.connection(await desk.session.checkConnection())
            guard !Task.isCancelled else { return }
            result = answer
            checking = false
            AccessibilityNotification.Announcement(answer).post()
        }
        .onChange(of: active?.key) { result = nil }
        SettingGroup(title: "Erweitert") {
            SwiftlyRow(.navigation, symbol: "key", title: Text("Eigene Header"), value: headers(active)) {
                if let active = desk.active { desk.open(.headers(account: active.key)) }
            }
            .settingsSpot(.headers, desk)
        }
    }

    /// How many, never which: the values are credentials.
    private func headers(_ account: AccountRow?) -> String {
        let count = account.map { desk.session.ownHeaders(account: $0.key).count } ?? 0
        return count == 0 ? String(localized: "Keine") : "\(count)"
    }
}

/// The ring at the end of a row, dark on the white of the focus.
private struct MusicTVRowRing: View {
    @Environment(\.isFocused) private var focused
    var body: some View {
        SwiftlySpinner(color: focused ? Theme.reason : Theme.fontQuiet, diameter: MusicTVSettingsSpec.ring)
            .accessibilityHidden(true)
    }
}

// MARK: - Hilfe

struct MusicTVHelpPage: View {
    let desk: MusicTVSettingsDesk

    var body: some View {
        SettingGroup(title: "Problem") {
            SwiftlyRow(.navigation, symbol: "ladybug", title: Text("Fehler melden")) { desk.open(.report) }.settingsSpot(.report, desk)
            SwiftlyRow(.navigation, symbol: "square.and.arrow.up", title: Text("Protokoll teilen")) { desk.open(.log) }.settingsSpot(.log, desk)
            SwiftlyRow(.navigation, symbol: "bubble.left.and.bubble.right", title: Text("Discord beitreten")) { desk.open(.discord) }.settingsSpot(.discord, desk)
        }
        SettingGroup(title: "Swiftly") {
            if MusicTVContact.rating != nil {
                SwiftlyRow(.navigation, symbol: "star", title: Text("Swiftly bewerten")) { desk.open(.rate) }.settingsSpot(.rate, desk)
            }
            SwiftlyRow(.navigation, symbol: "text.book.closed", title: Text("Open-Source-Lizenzen")) { desk.open(.licenses) }.settingsSpot(.licenses, desk)
        }
    }
}
